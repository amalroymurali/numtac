//! `agent_runner` — gated execution of a signed decision.
//!
//! Instruction Set §6.5: the RUN button is only enabled for a signed decision,
//! the signature is verified again before anything is spawned, the working
//! directory is the chapter, only allow-listed executables may run, and every
//! run is appended to `decisions.qmd` immediately.
//!
//! What this module does **not** do: it cannot stop an allow-listed interpreter
//! from writing elsewhere on disk. Write confinement is a sandbox concern; the
//! record states which layer was active.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::signing;
use crate::decision_log::{self, Decision};

/// Executables a decision may invoke. Anything else is refused.
pub const ALLOWED_COMMANDS: [&str; 6] = ["bash", "sh", "zsh", "python3", "Rscript", "quarto"];

const OUTPUT_CAP: usize = 64 * 1024;
const DEFAULT_TIMEOUT_SECONDS: u64 = 300;

#[derive(Debug, Deserialize)]
struct Parameters {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default = "default_timeout")]
    timeout_seconds: u64,
}

fn default_timeout() -> u64 {
    DEFAULT_TIMEOUT_SECONDS
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub decision_id: String,
    pub command: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u64,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    /// `none` for now; a sandbox layer would name itself here.
    pub sandbox: String,
}

/// Runs a signed decision's command inside its chapter and logs the result.
pub fn run(chapter: &Path, decision: &Decision) -> AppResult<RunRecord> {
    let id = decision
        .id
        .clone()
        .ok_or_else(|| AppError::new("unknownDecision", "decision has no id"))?;

    if decision.kind != "decision" {
        return Err(AppError::new(
            "notADecision",
            format!(
                "{id} is a {}, and only decisions can run",
                decision.kind
            ),
        ));
    }
    if decision.status != "SIGNED" {
        return Err(AppError::new(
            "notSigned",
            format!(
                "decision {id} is {}; only SIGNED decisions can run",
                decision.status
            ),
        ));
    }
    if !decision_log::verify(decision) {
        return Err(AppError::new(
            "badSignature",
            format!("the signature on decision {id} does not verify"),
        ));
    }
    crate::mandates::validate_execution(chapter, decision)?;

    let parameters: Parameters =
        serde_json::from_str(decision.parameters.as_deref().unwrap_or("{}")).map_err(|err| {
            AppError::new(
                "badParameters",
                format!("decision parameters are not JSON: {err}"),
            )
        })?;

    let program = Path::new(&parameters.command);
    let name = program
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");

    if program.is_absolute() || name != parameters.command {
        return Err(AppError::new(
            "commandNotAllowed",
            "the command must be a bare executable name, not a path",
        ));
    }
    if !ALLOWED_COMMANDS.contains(&name) {
        return Err(AppError::new(
            "commandNotAllowed",
            format!(
                "{name:?} is not in the allowed command list ({})",
                ALLOWED_COMMANDS.join(", ")
            ),
        ));
    }

    let chapter = chapter.canonicalize().map_err(|err| {
        AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
    })?;

    let mut command = Command::new(&parameters.command);
    command
        .args(&parameters.args)
        .current_dir(&chapter)
        .env_clear()
        .env("PATH", tool_path())
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .env("NUMTAC_CHAPTER", &chapter)
        .env("NUMTAC_WRITE_ROOTS", "code:data:plots")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let started = Instant::now();
    let mut child = command.spawn().map_err(|err| {
        AppError::new(
            "spawn",
            format!("cannot start {}: {err}", parameters.command),
        )
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || read_capped(stdout_pipe));
    let err_handle = std::thread::spawn(move || read_capped(stderr_pipe));

    let timeout = Duration::from_secs(parameters.timeout_seconds.max(1));
    let mut timed_out = false;

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(err) => {
                return Err(AppError::new(
                    "io",
                    format!("cannot wait for {}: {err}", parameters.command),
                ))
            }
        }
    };

    let (stdout, out_truncated) = out_handle.join().unwrap_or_default();
    let (stderr, err_truncated) = err_handle.join().unwrap_or_default();
    let exit_code = status.and_then(|status| status.code());
    let duration_ms = started.elapsed().as_millis() as u64;

    let label = match (timed_out, exit_code) {
        (true, _) => "timeout".to_string(),
        (false, Some(0)) => "ok".to_string(),
        (false, Some(code)) => format!("exit {code}"),
        (false, None) => "killed".to_string(),
    };

    let command_line = if parameters.args.is_empty() {
        parameters.command.clone()
    } else {
        format!("{} {}", parameters.command, parameters.args.join(" "))
    };

    let mut block = format!(
        "### Run {} [{label}]\n- decision: {id}\n- command: {command_line}\n- exit-code: {}\n- duration-ms: {duration_ms}\n- sandbox: none\n",
        signing::now_iso8601(),
        exit_code
            .map(|code| code.to_string())
            .unwrap_or_else(|| "none".to_string()),
    );

    block.push_str("\n~~~text\n");
    block.push_str(stdout.trim_end());
    block.push_str("\n~~~\n");

    if !stderr.trim().is_empty() {
        block.push_str("\n~~~text\n");
        block.push_str(stderr.trim_end());
        block.push_str("\n~~~\n");
    }

    decision_log::append(&chapter, &block)?;

    Ok(RunRecord {
        decision_id: id,
        command: command_line,
        exit_code,
        timed_out,
        duration_ms,
        stdout,
        stderr,
        truncated: out_truncated || err_truncated,
        sandbox: "none".to_string(),
    })
}

/// A desktop-launched app inherits a minimal PATH; add the usual toolchain
/// prefixes so `quarto`, `python3` and `Rscript` resolve on macOS and Linux.
pub(crate) fn tool_path() -> String {
    let inherited =
        std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin:/usr/sbin:/sbin".to_string());
    let home = std::env::var("HOME").unwrap_or_default();
    tool_path_for(cfg!(target_os = "macos"), &home, &inherited)
}

fn tool_path_for(is_macos: bool, home: &str, inherited: &str) -> String {
    let prefixes = if is_macos {
        format!(
            "/Applications/quarto/bin:{home}/Applications/quarto/bin:{home}/.opencode/bin:/opt/homebrew/bin:/usr/local/bin"
        )
    } else {
        format!(
            "{home}/.local/bin:{home}/.opencode/bin:{home}/bin:/opt/quarto/bin:/usr/local/bin"
        )
    };
    format!("{prefixes}:{inherited}")
}

pub(crate) fn read_capped<R: Read>(source: Option<R>) -> (String, bool) {
    let Some(mut source) = source else {
        return (String::new(), false);
    };

    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut truncated = false;

    loop {
        match source.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                if buffer.len() < OUTPUT_CAP {
                    let room = OUTPUT_CAP - buffer.len();
                    buffer.extend_from_slice(&chunk[..read.min(room)]);
                    if read > room {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
            Err(_) => break,
        }
    }

    (String::from_utf8_lossy(&buffer).into_owned(), truncated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_guard;
    use std::sync::Once;

    fn with_test_key() {
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            let dir = std::env::temp_dir().join("numtac-test-signing");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("key");
            if !path.exists() {
                std::fs::write(&path, b"numtac-test-key-0123456789abcdef").unwrap();
            }
            std::env::set_var("NUMTAC_SIGNING_KEY", &path);
        });
    }

    fn chapter(root: &Path) -> std::path::PathBuf {
        let chapter = root.join("chapter-01");
        std::fs::create_dir_all(chapter.join("code")).unwrap();
        std::fs::create_dir_all(chapter.join("data")).unwrap();
        std::fs::create_dir_all(chapter.join("plots")).unwrap();
        for file in fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        chapter
    }

    fn signed_decision(chapter: &Path, parameters: &str) -> Decision {
        with_test_key();
        std::fs::write(
            chapter.join(fs_guard::DECISIONS_FILE),
            format!(
                "# Workbench\n\n## Decision 2026-12-04T08:00:00Z [PROPOSED]\n- id: abc123\n- action: test\n- parameters: {parameters}\n"
            ),
        )
        .unwrap();
        decision_log::transition(chapter, "abc123", "SIGNED").unwrap()
    }

    #[test]
    fn tool_path_covers_macos_and_linux_tool_locations() {
        let mac = tool_path_for(true, "/home/alice", "/usr/bin:/bin");
        assert!(mac.starts_with(
            "/Applications/quarto/bin:/home/alice/Applications/quarto/bin:/home/alice/.opencode/bin:/opt/homebrew/bin:/usr/local/bin:"
        ));
        assert!(mac.ends_with("/usr/bin:/bin"));

        let linux = tool_path_for(false, "/home/alice", "/usr/bin:/bin");
        assert!(linux.contains("/home/alice/.local/bin"));
        assert!(linux.contains("/opt/quarto/bin"));
        assert!(linux.contains("/home/alice/.opencode/bin"));
        assert!(linux.ends_with("/usr/bin:/bin"));
    }

    #[test]
    fn refuses_an_unsigned_decision() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        std::fs::write(
            chapter.join(fs_guard::DECISIONS_FILE),
            "## Decision 2026-12-04T08:00:00Z [SIGNED]\n- id: x\n- action: t\n- parameters: {\"command\":\"bash\"}\n",
        )
        .unwrap();

        let decision = decision_log::list_decisions(&chapter).unwrap().remove(0);
        assert!(!decision.verified);
        assert_eq!(
            run(&chapter, &decision).unwrap_err().code,
            "badSignature"
        );
    }

    #[test]
    fn refuses_a_signed_surprise() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        with_test_key();
        let surprise = decision_log::sign_new(
            &chapter,
            "surprise",
            "the inlet profile was flipped",
            "{\"command\":\"bash\"}",
        )
        .unwrap();
        assert!(surprise.verified);

        let error = run(&chapter, &surprise).unwrap_err();
        assert_eq!(error.code, "notADecision");
    }

    #[test]
    fn runs_an_allowed_command_and_logs_it() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        std::fs::write(
            chapter.join("code").join("hello.sh"),
            "echo hello from $NUMTAC_CHAPTER\n",
        )
        .unwrap();

        let decision = signed_decision(
            &chapter,
            "{\"command\":\"bash\",\"args\":[\"code/hello.sh\"],\"timeout_seconds\":20}",
        );

        let record = run(&chapter, &decision).unwrap();
        assert_eq!(record.exit_code, Some(0));
        assert!(!record.timed_out);
        assert!(record.stdout.contains("hello from"));
        assert!(record.stdout.contains("chapter-01"));

        let log = std::fs::read_to_string(chapter.join(fs_guard::DECISIONS_FILE)).unwrap();
        assert!(log.contains("### Run"));
        assert!(log.contains("- decision: abc123"));
        assert!(log.contains("hello from"));
    }

    #[test]
    fn refuses_a_command_outside_the_allow_list() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let decision = signed_decision(&chapter, "{\"command\":\"curl\",\"args\":[\"example.com\"]}");

        let error = run(&chapter, &decision).unwrap_err();
        assert_eq!(error.code, "commandNotAllowed");
    }

    #[test]
    fn refuses_a_path_instead_of_a_bare_command() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let decision = signed_decision(&chapter, "{\"command\":\"/bin/bash\",\"args\":[]}");

        assert_eq!(
            run(&chapter, &decision).unwrap_err().code,
            "commandNotAllowed"
        );
    }

    #[test]
    fn kills_a_command_that_exceeds_its_timeout() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let decision = signed_decision(
            &chapter,
            "{\"command\":\"bash\",\"args\":[\"-c\",\"sleep 5\"],\"timeout_seconds\":1}",
        );

        let record = run(&chapter, &decision).unwrap();
        assert!(record.timed_out);
        assert!(record.duration_ms < 4_000);

        let log = std::fs::read_to_string(chapter.join(fs_guard::DECISIONS_FILE)).unwrap();
        assert!(log.contains("[timeout]"));
    }

    #[test]
    fn rejects_parameters_that_are_not_json() {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = chapter(tmp.path());
        let decision = signed_decision(&chapter, "not json");

        assert_eq!(
            run(&chapter, &decision).unwrap_err().code,
            "badParameters"
        );
    }
}
