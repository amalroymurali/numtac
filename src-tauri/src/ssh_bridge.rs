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

    let output = Command::new("ssh")
        .arg(&parameters.host)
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
