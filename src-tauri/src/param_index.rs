//! `param_index` — the cached, agent-inferred parameter index.
//!
//! The scientist maintains only the decisions table. The quantities a decision
//! set, and what those quantities depend on, are inferred by an index agent and
//! cached here, outside the chapter. The decisions log stays the only source of
//! truth: the cache is rebuildable and is keyed by a hash of each block's text,
//! so a re-index only asks about blocks that are new or whose text changed.
//!
//! A block that carries its own `### Values` section wins over the cache and is
//! never sent to the agent.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::decision_log::{self, Decision, InferredBlock};
use crate::error::{AppError, AppResult};

const CACHE_VERSION: u32 = 1;

/// The cached inference for one decision block.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedBlock {
    /// Hash of the block text the inference was made from.
    pub hash: String,
    #[serde(default)]
    pub values: Vec<decision_log::ValuePair>,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

/// Every cached inference for a chapter.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct IndexCache {
    #[serde(default)]
    pub version: u32,
    /// One entry per decision id.
    #[serde(default)]
    pub blocks: BTreeMap<String, CachedBlock>,
}

/// How much of a chapter's table the index covers.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStatus {
    /// Blocks in the table.
    pub total: usize,
    /// Blocks that record their own `### Values`.
    pub explicit: usize,
    /// Blocks with a current cached inference.
    pub indexed: usize,
    /// Blocks that need the agent: new or changed, and no explicit values.
    pub pending: usize,
    /// Cached entries whose block is no longer in the log.
    pub stale: usize,
}

/// Where the cache lives. `NUMTAC_INDEX_DIR` overrides it for tests.
pub fn cache_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("NUMTAC_INDEX_DIR") {
        return PathBuf::from(custom);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("NumTacStudio")
        .join("param-index")
}

/// One cache file per chapter, named by the chapter's canonical path.
pub fn cache_path(chapter: &Path) -> PathBuf {
    let resolved = chapter.canonicalize().unwrap_or_else(|_| chapter.to_path_buf());
    let mut hasher = Sha256::new();
    hasher.update(resolved.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    let name: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    cache_dir().join(format!("{name}.json"))
}

/// Hash of the part of a block the inference depends on: its kind, action and
/// prose. The status, signature and timestamp are left out, so a proposal that
/// is later signed reuses its inference instead of paying for it twice.
pub fn block_hash(block: &Decision) -> String {
    let mut hasher = Sha256::new();
    for part in [
        block.kind.as_str(),
        block.action.as_deref().unwrap_or(""),
        block.what.as_deref().unwrap_or(""),
        block.why.as_deref().unwrap_or(""),
        block.details.as_deref().unwrap_or(""),
    ] {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    for pair in &block.values {
        hasher.update(pair.name.as_bytes());
        hasher.update([0u8]);
        hasher.update(pair.value.as_bytes());
        hasher.update([0u8]);
    }
    let digest = hasher.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Reads the cache, treating a missing or corrupt file as empty.
pub fn load(chapter: &Path) -> IndexCache {
    let Ok(text) = fs::read_to_string(cache_path(chapter)) else {
        return IndexCache::default();
    };
    let Ok(cache) = serde_json::from_str::<IndexCache>(&text) else {
        return IndexCache::default();
    };
    if cache.version != CACHE_VERSION {
        return IndexCache::default();
    }
    cache
}

/// Writes the cache atomically enough for a rebuildable file.
pub fn save(chapter: &Path, cache: &IndexCache) -> AppResult<()> {
    let path = cache_path(chapter);
    let Some(parent) = path.parent() else {
        return Err(AppError::new("io", "the index cache has no parent directory"));
    };
    fs::create_dir_all(parent).map_err(|err| {
        AppError::new(
            "io",
            format!("cannot create {}: {err}", parent.display()),
        )
    })?;
    let text = serde_json::to_string_pretty(cache)
        .map_err(|err| AppError::new("io", format!("cannot encode the index cache: {err}")))?;
    fs::write(&path, text)
        .map_err(|err| AppError::new("io", format!("cannot write {}: {err}", path.display())))
}

/// Blocks the agent still has to read: no explicit values, and no current cache
/// entry for their text.
pub fn pending(blocks: &[Decision], cache: &IndexCache) -> Vec<Decision> {
    blocks
        .iter()
        .filter(|block| block.values.is_empty())
        .filter(|block| block.id.is_some())
        .filter(|block| {
            let Some(id) = block.id.as_deref() else {
                return false;
            };
            cache
                .blocks
                .get(id)
                .map(|entry| entry.hash != block_hash(block))
                .unwrap_or(true)
        })
        .cloned()
        .collect()
}

/// The cached inference for the blocks that still match their text.
pub fn merge(blocks: &[Decision], cache: &IndexCache) -> BTreeMap<String, InferredBlock> {
    let mut merged = BTreeMap::new();
    for block in blocks {
        if !block.values.is_empty() {
            continue;
        }
        let Some(id) = block.id.as_deref() else {
            continue;
        };
        let Some(entry) = cache.blocks.get(id) else {
            continue;
        };
        if entry.hash != block_hash(block) {
            continue;
        }
        merged.insert(
            id.to_string(),
            InferredBlock {
                values: entry.values.clone(),
                depends_on: entry.depends_on.clone(),
            },
        );
    }
    merged
}

/// Summarises coverage without running anything.
pub fn status(blocks: &[Decision], cache: &IndexCache) -> IndexStatus {
    let total = blocks.iter().filter(|block| block.id.is_some()).count();
    let explicit = blocks
        .iter()
        .filter(|block| block.id.is_some() && !block.values.is_empty())
        .count();
    let pending = pending(blocks, cache).len();
    let live: std::collections::BTreeSet<&str> = blocks
        .iter()
        .filter_map(|block| block.id.as_deref())
        .collect();
    let stale = cache
        .blocks
        .keys()
        .filter(|id| !live.contains(id.as_str()))
        .count();
    IndexStatus {
        total,
        explicit,
        indexed: total.saturating_sub(explicit).saturating_sub(pending),
        pending,
        stale,
    }
}

/// Records an agent's inference and returns the new coverage.
pub fn store(
    chapter: &Path,
    blocks: &[Decision],
    inferred: &BTreeMap<String, InferredBlock>,
) -> AppResult<IndexStatus> {
    let mut cache = load(chapter);
    cache.version = CACHE_VERSION;
    let hashes: BTreeMap<&str, String> = blocks
        .iter()
        .filter_map(|block| Some((block.id.as_deref()?, block_hash(block))))
        .collect();
    for (id, block) in inferred {
        let Some(hash) = hashes.get(id.as_str()) else {
            continue;
        };
        cache.blocks.insert(
            id.clone(),
            CachedBlock {
                hash: hash.clone(),
                values: block.values.clone(),
                depends_on: block.depends_on.clone(),
            },
        );
    }
    // Drop entries whose block left the log, so the cache cannot grow forever.
    let live: std::collections::BTreeSet<&str> = hashes.keys().copied().collect();
    cache.blocks.retain(|id, _| live.contains(id.as_str()));
    save(chapter, &cache)?;
    Ok(status(blocks, &cache))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision_log::parse_decisions;

    fn chapter() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let chapter = tmp.path().join("chapter-01");
        fs::create_dir_all(&chapter).unwrap();
        (tmp, chapter)
    }

    #[test]
    fn pending_only_asks_about_blocks_without_values_or_a_current_hash() {
        let log = "\
## Decision 2026-12-01T10:00:00Z [SIGNED]
- kind: decision
- id: a
- action: explicit

### Values
- mesh.dx = 1.6 mm

## Decision 2026-12-02T10:00:00Z [SIGNED]
- kind: decision
- id: b
- action: inferred
";
        let blocks = parse_decisions(log);
        let cache = IndexCache::default();
        let todo = pending(&blocks, &cache);
        assert_eq!(todo.len(), 1, "the explicit block must not be asked about");
        assert_eq!(todo[0].id.as_deref(), Some("b"));
        assert_eq!(status(&blocks, &cache).pending, 1);
        assert_eq!(status(&blocks, &cache).explicit, 1);
    }

    #[test]
    fn a_changed_block_is_pending_again_and_a_stale_entry_is_dropped() {
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("NUMTAC_INDEX_DIR", tmp.path());
        let (_home, chapter) = chapter();
        let log = "\
## Decision 2026-12-01T10:00:00Z [SIGNED]
- kind: decision
- id: a
- action: first
";
        let blocks = parse_decisions(log);
        let mut inferred = BTreeMap::new();
        inferred.insert(
            "a".to_string(),
            InferredBlock {
                values: vec![decision_log::ValuePair {
                    name: "mesh.dx".to_string(),
                    value: "1.6 mm".to_string(),
                }],
                depends_on: vec!["mesh.n".to_string()],
            },
        );
        let after = store(&chapter, &blocks, &inferred).unwrap();
        assert_eq!(after.indexed, 1);
        assert_eq!(after.pending, 0);

        let merged = merge(&blocks, &load(&chapter));
        assert_eq!(merged["a"].values[0].value, "1.6 mm");
        assert_eq!(merged["a"].depends_on, vec!["mesh.n".to_string()]);

        // Changing the block invalidates its inference.
        let changed = log.replace("action: first", "action: second");
        let changed_blocks = parse_decisions(&changed);
        assert_eq!(pending(&changed_blocks, &load(&chapter)).len(), 1);
        assert!(merge(&changed_blocks, &load(&chapter)).is_empty());

        // A block that leaves the log drops its entry on the next store.
        let gone = parse_decisions("");
        store(&chapter, &gone, &BTreeMap::new()).unwrap();
        assert!(load(&chapter).blocks.is_empty());
        std::env::remove_var("NUMTAC_INDEX_DIR");
    }
}
