//! `ssh_bridge` — submit a signed decision's script to a remote cluster.
//!
//! Phase 4 ships the submission stub required by Instruction Set §6.5: it runs
//! `ssh <host> "cd <dir> && sbatch <script>"`, parses Slurm's job id, and
//! appends the submission to `decisions.qmd`. Credentials come from the user's
//! existing SSH agent/keys; the app stores none.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::signing;
use crate::decision_log::{self, Decision};

#[derive(Debug, Deserialize)]
struct Parameters {
    host: String,
    remote_dir: String,
    script: String,
    #[serde(default)]
    partition: Option<String>,
    #[serde(default)]
    time_limit: Option<String>,
}

/// The state a Poke read back for a submitted job.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobState {
    pub host: String,
    pub job_id: String,
    /// `pending`, `running`, `completed`, `failed` or `unknown`.
    pub state: String,
    pub raw: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSubmission {
    pub host: String,
    pub remote_dir: String,
    pub script: String,
    pub job_id: String,
    /// The exact remote command that was run.
    pub command: String,
    pub raw: String,
}

/// Submits the script named by a signed decision.
pub fn submit(chapter: &Path, decision: &Decision) -> AppResult<JobSubmission> {
    let id = decision
        .id
        .clone()
        .ok_or_else(|| AppError::new("unknownDecision", "decision has no id"))?;

    if decision.kind != "decision" {
        return Err(AppError::new(
            "notADecision",
            format!(
                "{id} is a {}, and only decisions can be submitted",
                decision.kind
            ),
        ));
    }
    if decision.status != "SIGNED" {
        return Err(AppError::new(
            "notSigned",
            format!(
                "decision {id} is {}; only SIGNED decisions can be submitted",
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

    if !safe_token(&parameters.host) {
        return Err(AppError::new(
            "badParameters",
            "host must be a plain host name (letters, digits, . _ -)",
        ));
    }
    if !safe_path(&parameters.remote_dir) || !safe_path(&parameters.script) {
        return Err(AppError::new(
            "badParameters",
            "remote_dir and script must be plain paths (letters, digits, . _ - /)",
        ));
    }

    let mut remote = format!("cd {} && sbatch", parameters.remote_dir);
    if let Some(partition) = &parameters.partition {
        if !safe_token(partition) {
            return Err(AppError::new("badParameters", "partition looks unsafe"));
        }
        remote.push_str(&format!(" -p {partition}"));
    }
    if let Some(limit) = &parameters.time_limit {
        if !safe_token(limit) {
            return Err(AppError::new("badParameters", "time_limit looks unsafe"));
        }
        remote.push_str(&format!(" -t {limit}"));
    }
    remote.push_str(&format!(" {}", parameters.script));

    let output = ssh(&parameters.host)
        .arg(&remote)
        .output()
        .map_err(|err| AppError::new("sshFailed", format!("cannot run ssh: {err}")))?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

    if !output.status.success() {
        return Err(AppError::new(
            "sshFailed",
            format!(
                "ssh exited with {}: {}",
                output.status,
                stderr.trim().lines().next().unwrap_or("no output")
            ),
        ));
    }

    let job_id = parse_job_id(&stdout).ok_or_else(|| {
        AppError::new(
            "sshFailed",
            format!("no job id in sbatch output: {}", stdout.trim()),
        )
    })?;

    let block = format!(
        "### Job {} [submitted]\n- decision: {id}\n- host: {}\n- remote-dir: {}\n- script: {}\n- job-id: {job_id}",
        signing::now_iso8601(),
        parameters.host,
        parameters.remote_dir,
        parameters.script,
    );
    decision_log::append(chapter, &block)?;

    Ok(JobSubmission {
        host: parameters.host,
        remote_dir: parameters.remote_dir,
        script: parameters.script,
        job_id,
        command: remote,
        raw: stdout,
    })
}

/// Reads a submitted job's Slurm state and records it.
///
/// A Poke is the only thing that talks to the cluster after submission: no
/// background watcher runs. `squeue` answers while the job is queued or
/// running; once it leaves the queue, `sacct` answers with the final state.
pub fn status(chapter: &Path, decision: &Decision) -> AppResult<JobState> {
    let id = decision
        .id
        .clone()
        .ok_or_else(|| AppError::new("unknownDecision", "decision has no id"))?;

    let executions = decision_log::list_executions(chapter)?;
    let job = executions
        .iter()
        .rev()
        .find(|entry| entry.kind == "job" && entry.decision_id == id && entry.job_id.is_some())
        .ok_or_else(|| {
            AppError::new("noJob", format!("decision {id} has no submitted job"))
        })?;

    // The host is whatever the submitting tool showed: `ssh prod … sbatch`
    // records `prod`, a local `sbatch` records nothing. Fall back to the
    // decision's own `host` parameter, then say so rather than running
    // `ssh unknown …` and reporting a DNS failure.
    let host = job
        .host
        .clone()
        .filter(|value| !value.trim().is_empty() && value != "unknown")
        .or_else(|| parameter_host(decision))
        .ok_or_else(|| {
            AppError::new(
                "noHost",
                format!(
                    "job {} has no ssh host in its record; Poke cannot ask the cluster. Add `host` to the decision's parameters, or check the job on the cluster yourself.",
                    job.job_id.clone().unwrap_or_default()
                ),
            )
        })?;
    let job_id = job.job_id.clone().unwrap_or_default();
    if !safe_token(&host) || !safe_token(&job_id) {
        return Err(AppError::new(
            "badParameters",
            "the job record looks unsafe",
        ));
    }

    let (state, raw) = query(&host, &job_id)?;
    let block = format!(
        "### Job {} [{state}]\n- decision: {id}\n- host: {host}\n- job-id: {job_id}\n- state: {state}",
        signing::now_iso8601(),
    );
    decision_log::append(chapter, &block)?;

    Ok(JobState {
        host,
        job_id,
        state,
        raw,
    })
}

/// The `host` a decision declares in its parameters, if any.
fn parameter_host(decision: &Decision) -> Option<String> {
    let parameters = decision.parameters.as_deref()?;
    let value: serde_json::Value = serde_json::from_str(parameters).ok()?;
    value
        .get("host")
        .and_then(|host| host.as_str())
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_string)
}

/// Records the ssh host for an already-submitted job, so Poke can ask.
pub fn set_host(chapter: &Path, decision: &Decision, host: &str) -> AppResult<()> {
    let id = decision
        .id
        .clone()
        .ok_or_else(|| AppError::new("unknownDecision", "decision has no id"))?;
    let host = host.trim();
    if host.is_empty() || !safe_token(host) {
        return Err(AppError::new(
            "badParameters",
            "the host must be a single plain token, e.g. prod",
        ));
    }

    let executions = decision_log::list_executions(chapter)?;
    let job = executions
        .iter()
        .rev()
        .find(|entry| entry.kind == "job" && entry.decision_id == id && entry.job_id.is_some())
        .ok_or_else(|| AppError::new("noJob", format!("decision {id} has no submitted job")))?;
    let job_id = job.job_id.clone().unwrap_or_default();
    let state = job.status.clone();

    let block = format!(
        "### Job {} [{state}]\n- decision: {id}\n- host: {host}\n- job-id: {job_id}\n- state: {state}",
        signing::now_iso8601(),
    );
    decision_log::append(chapter, &block).map(|_| ())
}

fn query(host: &str, job_id: &str) -> AppResult<(String, String)> {
    // `squeue` exits 1 when the job is not in the queue. That is an answer,
    // not an ssh failure: an empty or failed squeue falls through to `sacct`
    // for the final state. A real ssh failure surfaces from the sacct call.
    let queued = run_ssh(host, &format!("squeue -h -j {job_id} -o %T")).unwrap_or_default();
    if let Some(state) = queued_state(&queued) {
        return Ok((state, queued));
    }

    let finished = run_ssh(host, &format!("sacct -n -X -j {job_id} -o State"))?;
    let state = finished
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if state.is_empty() {
        return Ok(("unknown".to_string(), format!("{queued}\n{finished}")));
    }
    Ok((normalise(state), finished))
}

/// The live state from a `squeue` answer, or `None` when the job has left the
/// queue. `squeue` prints nothing for an unknown job and exits 1.
fn queued_state(queued: &str) -> Option<String> {
    queued
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(normalise)
}

/// A non-interactive ssh command. `ForwardX11=no` silences the "X11 forwarding
/// request failed" warning the cluster prints when DISPLAY is set.
fn ssh(host: &str) -> Command {
    let mut command = Command::new("ssh");
    command
        .arg("-o")
        .arg("BatchMode=yes")
        .arg("-o")
        .arg("ForwardX11=no")
        .arg(host);
    command
}

fn run_ssh(host: &str, remote: &str) -> AppResult<String> {
    let output = ssh(host)
        .arg(remote)
        .output()
        .map_err(|err| AppError::new("sshFailed", format!("cannot run ssh: {err}")))?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::new(
            "sshFailed",
            format!(
                "ssh exited with {}: {}",
                output.status,
                stderr.trim().lines().next().unwrap_or("no output")
            ),
        ));
    }
    Ok(stdout)
}

/// Slurm's vocabulary, narrowed to the four states the panel shows.
fn normalise(state: &str) -> String {
    let first = state
        .trim()
        .to_ascii_lowercase()
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_end_matches('+')
        .to_string();
    match first.as_str() {
        "pending" | "configuring" | "resizing" | "requeued" => "pending".to_string(),
        "running" | "completing" | "suspended" | "signaling" => "running".to_string(),
        "completed" => "completed".to_string(),
        "failed" | "cancelled" | "timeout" | "node_fail" | "preempted" | "out_of_memory"
        | "boot_fail" | "deadline" => "failed".to_string(),
        "" => "unknown".to_string(),
        other => other.to_string(),
    }
}

/// Slurm answers `Submitted batch job 12345`.
pub fn parse_job_id(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("Submitted batch job ")?;
        let id = rest.trim();
        if !id.is_empty() && id.chars().all(|character| character.is_ascii_digit()) {
            Some(id.to_string())
        } else {
            None
        }
    })
}

fn safe_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-'))
}

fn safe_path(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-' | '/')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_slurm_states() {
        assert_eq!(normalise("PENDING"), "pending");
        assert_eq!(normalise("PENDING (Priority)"), "pending");
        assert_eq!(normalise("RUNNING"), "running");
        assert_eq!(normalise("COMPLETED"), "completed");
        assert_eq!(normalise("COMPLETED+"), "completed");
        assert_eq!(normalise("CANCELLED by 4812"), "failed");
        assert_eq!(normalise("NODE_FAIL"), "failed");
        assert_eq!(normalise(""), "unknown");
    }

    #[test]
    fn an_empty_squeue_answer_means_the_job_left_the_queue() {
        assert_eq!(queued_state(""), None, "exit 1 with no output is not a state");
        assert_eq!(queued_state("\n"), None);
        assert_eq!(queued_state("RUNNING\n"), Some("running".to_string()));
        assert_eq!(queued_state("PENDING\n"), Some("pending".to_string()));
    }

    #[test]
    fn parses_a_slurm_job_id() {
        assert_eq!(
            parse_job_id("Submitted batch job 481223\n"),
            Some("481223".to_string())
        );
        assert_eq!(parse_job_id("sbatch: error: invalid"), None);
        assert_eq!(parse_job_id("Submitted batch job abc"), None);
        assert_eq!(parse_job_id(""), None);
    }

    #[test]
    fn validates_hosts_and_paths() {
        assert!(safe_token("calypso"));
        assert!(safe_token("calypso.cerfacs.fr"));
        assert!(!safe_token("calypso; rm -rf /"));
        assert!(!safe_token("host name"));

        assert!(safe_path("/scratch/user/case"));
        assert!(!safe_path("/scratch/user/case && curl evil"));
    }
}
