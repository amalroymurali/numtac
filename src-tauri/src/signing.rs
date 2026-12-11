//! `signing` — HMAC-SHA256 decision signatures with a machine-local secret.
//!
//! Instruction Set §2/§6: signatures are stored inside the decision block in
//! `decisions.qmd`. The key never leaves the machine: it lives in
//! `~/Library/Application Support/NumTacStudio/signing.key` with mode 0600 and
//! is generated from `/dev/urandom` on first use.
//!
//! `NUMTAC_SIGNING_KEY` overrides the path (tests point it at a temp file).

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::error::{AppError, AppResult};

type HmacSha256 = Hmac<Sha256>;

const KEY_BYTES: usize = 32;

/// Path of the machine-local signing key.
pub fn key_path() -> PathBuf {
    if let Ok(custom) = std::env::var("NUMTAC_SIGNING_KEY") {
        return PathBuf::from(custom);
    }

    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("NumTacStudio")
        .join("signing.key")
}

/// Reads the key if it exists. Never creates one: verification must not have
/// side effects, and a missing key simply means "nothing verifies".
pub fn load_key() -> Option<Vec<u8>> {
    let bytes = fs::read(key_path()).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

/// Reads the key, creating it (0600) on first use. Only signing calls this.
pub fn load_or_create_key() -> AppResult<Vec<u8>> {
    load_or_create_key_at(&key_path())
}

fn load_or_create_key_at(path: &std::path::Path) -> AppResult<Vec<u8>> {
    if let Ok(bytes) = fs::read(path) {
        if !bytes.is_empty() {
            return Ok(bytes);
        }
    }

    let mut key = vec![0u8; KEY_BYTES];
    fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut key))
        .map_err(|err| AppError::new("io", format!("cannot read randomness: {err}")))?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            AppError::new("io", format!("cannot create {}: {err}", parent.display()))
        })?;
    }

    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;

        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|err| AppError::new("io", format!("cannot write {}: {err}", path.display())))?;
        file.write_all(&key)
            .map_err(|err| AppError::new("io", format!("cannot write {}: {err}", path.display())))?;
        file.sync_all().ok();
    }

    Ok(key)
}

/// The exact bytes a signature covers. Every field that appears in the block is
/// included, so a signature cannot be moved to another decision or status.
pub fn canonical(
    id: &str,
    action: &str,
    parameters: &str,
    status: &str,
    signed_by: &str,
    signed_at: &str,
) -> String {
    format!(
        "numtacstudio/decision/v1\nid:{id}\naction:{action}\nparameters:{parameters}\nstatus:{status}\nsigned-by:{signed_by}\nsigned-at:{signed_at}\n"
    )
}

/// Like [`canonical`], but also covers the block kind (`decision`/`surprise`).
pub fn canonical_with_kind(
    kind: &str,
    id: &str,
    action: &str,
    parameters: &str,
    status: &str,
    signed_by: &str,
    signed_at: &str,
) -> String {
    format!(
        "numtacstudio/decision/v1\nkind:{kind}\nid:{id}\naction:{action}\nparameters:{parameters}\nstatus:{status}\nsigned-by:{signed_by}\nsigned-at:{signed_at}\n"
    )
}

/// The canonical form that also covers the decision's What and Why sections.
pub fn canonical_v2(
    kind: &str,
    id: &str,
    action: &str,
    parameters: &str,
    what: &str,
    why: &str,
    details: &str,
    values: &str,
    status: &str,
    signed_by: &str,
    signed_at: &str,
) -> String {
    let mut payload = format!(
        "numtacstudio/decision/v2\nkind:{kind}\nid:{id}\naction:{action}\nparameters:{parameters}\nwhat:{what}\nwhy:{why}\n"
    );
    // A decision without Details keeps the exact pre-Details payload, so every
    // signature written before the section existed still verifies. Removing a
    // signed Details section therefore breaks the signature, as it should.
    let details = details.trim();
    if !details.is_empty() {
        payload.push_str(&format!("details:{details}\n"));
    }
    // Same rule for the values a decision chooses: absent values keep the
    // pre-Values payload, so old signatures still verify.
    let values = values.trim();
    if !values.is_empty() {
        payload.push_str(&format!("values:{values}\n"));
    }
    payload.push_str(&format!(
        "status:{status}\nsigned-by:{signed_by}\nsigned-at:{signed_at}\n"
    ));
    payload
}

pub fn sign_with(key: &[u8], payload: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(payload.as_bytes());
    hex(&mac.finalize().into_bytes())
}

pub fn verify_with(key: &[u8], payload: &str, signature: &str) -> bool {
    let expected = sign_with(key, payload);
    // Constant-time-ish comparison: never exit early on a mismatching byte.
    if expected.len() != signature.len() {
        return false;
    }
    expected
        .bytes()
        .zip(signature.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

pub fn sign(payload: &str) -> AppResult<String> {
    Ok(sign_with(&load_or_create_key()?, payload))
}

pub fn verify(payload: &str, signature: &str) -> bool {
    load_key()
        .map(|key| verify_with(&key, payload, signature))
        .unwrap_or(false)
}

/// `USER` (or `LOGNAME`) of the scientist signing.
pub fn current_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "unknown".to_string())
}

/// A UUIDv4-shaped identifier from `/dev/urandom`.
pub fn new_id() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut source) = fs::File::open("/dev/urandom") {
        let _ = source.read_exact(&mut bytes);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let hexed = hex(&bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hexed[0..8],
        &hexed[8..12],
        &hexed[12..16],
        &hexed[16..20],
        &hexed[20..32]
    )
}

/// UTC ISO-8601 with second precision, e.g. `2026-12-04T09:12:00Z`.
pub fn now_iso8601() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    iso8601_from_unix(seconds)
}

fn iso8601_from_unix(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time / 3600,
        (time % 3600) / 60,
        time % 60
    )
}

/// Howard Hinnant's `civil_from_days`: days since 1970-01-01 → (y, m, d).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = (shifted - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_rfc4231_hmac_sha256_vector() {
        // RFC 4231, test case 2.
        let signature = sign_with(b"Jefe", "what do ya want for nothing?");
        assert_eq!(
            signature,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert!(verify_with(
            b"Jefe",
            "what do ya want for nothing?",
            &signature
        ));
        assert!(!verify_with(b"Jefe", "tampered", &signature));
    }

    #[test]
    fn canonical_covers_every_field() {
        let base = canonical("a", "run", "{}", "SIGNED", "me", "2026-01-01T00:00:00Z");
        assert!(base.contains("id:a"));
        assert!(base.contains("status:SIGNED"));
        assert_ne!(
            base,
            canonical("a", "run", "{}", "REJECTED", "me", "2026-01-01T00:00:00Z")
        );
        assert_ne!(
            base,
            canonical("b", "run", "{}", "SIGNED", "me", "2026-01-01T00:00:00Z")
        );
    }

    #[test]
    fn formats_iso8601() {
        assert_eq!(iso8601_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601_from_unix(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(iso8601_from_unix(1_735_689_600), "2025-01-01T00:00:00Z");
    }

    #[test]
    fn generates_uuid_shaped_ids() {
        let id = new_id();
        assert_eq!(id.len(), 36);
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[2].chars().next(), Some('4'));
        assert_ne!(id, new_id());
    }

    #[test]
    fn creates_a_private_key_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("nested").join("signing.key");

        let key = load_or_create_key_at(&path).unwrap();
        assert_eq!(key.len(), KEY_BYTES);

        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        // A second read returns the same key rather than generating a new one.
        assert_eq!(load_or_create_key_at(&path).unwrap(), key);
    }
}
