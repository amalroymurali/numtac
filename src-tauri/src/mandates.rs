//! BillBoard mandates: signed cards resolved from `decisions.qmd`, value/name
//! comparison, conflict checks and the agent prompt block.
//!
//! Signed Decision rows are the single source of truth. `billboard.qmd` is the
//! editable canvas; when the two differ the card is shown as revising or stale
//! while the signed rows stay enforced.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::billboard::CardRow;
use crate::decision_log::{self, Decision, ValuePair};
use crate::error::{AppError, AppResult};
use crate::fs_guard;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Mandate {
    pub title: String,
    pub rows: Vec<CardRow>,
    pub decision_id: Option<String>,
    pub signed_by: Option<String>,
    pub signed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub title: String,
    pub key: String,
    pub action: String,
    pub rows: Vec<CardRow>,
    pub decision_id: Option<String>,
    pub timestamp: Option<String>,
    pub line: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub active: Vec<Mandate>,
    pub retired: HashSet<String>,
    pub proposals: Vec<Proposal>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProseConflict {
    pub file: String,
    pub line: usize,
    pub card: String,
    pub variable: String,
    pub mandated: String,
    pub found: String,
}

#[derive(Debug, Clone)]
struct ActiveRow {
    card: String,
    key: String,
    variable: String,
    value: String,
}

#[derive(Debug, Clone)]
struct Conflict {
    card: String,
    variable: String,
    mandated: String,
    proposed: String,
}

/// Normalises a card title for identity comparisons.
pub fn normalize_title(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

const GREEK: [(&str, &str); 18] = [
    ("alpha", "alpha"),
    ("beta", "beta"),
    ("gamma", "gamma"),
    ("delta", "delta"),
    ("epsilon", "epsilon"),
    ("zeta", "zeta"),
    ("eta", "eta"),
    ("theta", "theta"),
    ("kappa", "kappa"),
    ("lambda", "lambda"),
    ("mu", "mu"),
    ("nu", "nu"),
    ("xi", "xi"),
    ("pi", "pi"),
    ("rho", "rho"),
    ("sigma", "sigma"),
    ("tau", "tau"),
    ("omega", "omega"),
];

/// Normalises a variable name: strips markdown wrappers, expands common LaTeX
/// Greek commands and case-folds.
pub fn normalize_variable(name: &str) -> String {
    let mut text = strip_md_wrappers(name).to_string();
    for (ascii, _) in GREEK {
        let pattern = format!("\\{ascii}");
        text = text.replace(&pattern, ascii);
        let braces = format!("{{\\{ascii}}}");
        text = text.replace(&braces, ascii);
    }
    text = text.replace(['{', '}'], "");
    for _ in 0..4 {
        text = text.replace(" _", "_").replace("_ ", "_");
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn normalized_value_text(value: &str) -> String {
    value
        .replace('\u{2212}', "-")
        .replace('π', "pi")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_number_prefix(text: &str) -> Option<(f64, usize)> {
    let bytes = text.as_bytes();
    let mut index = 0;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        index += 1;
    }
    let mut digits = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
        digits += 1;
    }
    if index < bytes.len() && bytes[index] == b'.' {
        let dot = index;
        index += 1;
        let mut frac = 0;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
            frac += 1;
        }
        if digits == 0 && frac == 0 {
            index = dot;
        } else {
            digits += frac;
        }
    }
    if digits == 0 {
        return None;
    }
    let number_end = index;
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        let mut exp = index + 1;
        if exp < bytes.len() && (bytes[exp] == b'+' || bytes[exp] == b'-') {
            exp += 1;
        }
        let start = exp;
        while exp < bytes.len() && bytes[exp].is_ascii_digit() {
            exp += 1;
        }
        if exp > start {
            index = exp;
        }
    }
    let number = text[..index].parse::<f64>().ok()?;
    let _ = number_end;
    Some((number, index))
}

fn parse_value(value: &str) -> Option<(f64, String)> {
    let text = normalized_value_text(value);
    let (number, consumed) = parse_number_prefix(&text)?;
    let unit = text[consumed..].trim().to_string();
    Some((number, unit))
}

/// Numeric-aware value equivalence: `1.0 mm` equals `1 mm`, `180` equals
/// `180.0`, `8π` equals `8pi`; units are never converted.
pub fn value_equivalent(left: &str, right: &str) -> bool {
    let left_text = normalized_value_text(left);
    let right_text = normalized_value_text(right);
    match (parse_value(&left_text), parse_value(&right_text)) {
        (Some((left_num, left_unit)), Some((right_num, right_unit))) => {
            if left_unit != right_unit {
                return false;
            }
            let scale = left_num.abs().max(right_num.abs()).max(1.0);
            (left_num - right_num).abs() <= 1e-12 * scale
        }
        (None, None) => left_text.to_lowercase() == right_text.to_lowercase(),
        _ => false,
    }
}

/// Compares two ordered row lists by normalised variable and value.
pub fn rows_equivalent(left: &[CardRow], right: &[CardRow]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(a, b)| {
            normalize_variable(&a.variable) == normalize_variable(&b.variable)
                && value_equivalent(&a.value, &b.value)
        })
}

fn value_rows(values: &[ValuePair]) -> Vec<CardRow> {
    values
        .iter()
        .map(|pair| CardRow {
            variable: pair.name.clone(),
            value: pair.value.clone(),
        })
        .collect()
}

fn card_title(parameters: &str) -> Option<String> {
    let value: Value = serde_json::from_str(parameters).ok()?;
    let title = value.get("card")?.as_str()?.trim();
    (!title.is_empty()).then(|| title.to_string())
}

fn decisions_text(chapter: &Path) -> AppResult<String> {
    let path = chapter.join(fs_guard::DECISIONS_FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(AppError::new(
            "io",
            format!("cannot read {}: {err}", path.display()),
        )),
    }
}

/// Resolves active mandates, retired titles and unsigned lifecycle proposals
/// from the append-only Decision log.
pub fn snapshot(chapter: &Path) -> AppResult<Snapshot> {
    let text = decisions_text(chapter)?;
    let blocks = decision_log::parse_decisions(&text);

    let mut latest_signed: BTreeMap<String, (Mandate, String)> = BTreeMap::new();
    let mut latest_blocks: HashMap<String, Decision> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for block in &blocks {
        if let Some(id) = block.id.as_deref() {
            if !latest_blocks.contains_key(id) {
                order.push(id.to_string());
            }
            latest_blocks.insert(id.to_string(), block.clone());
        }
        let action = block.action.as_deref().unwrap_or("").trim();
        if action != "sign_card" && action != "retire_card" {
            continue;
        }
        if block.status != "SIGNED" || !decision_log::verify(block) {
            continue;
        }
        let Some(title) = card_title(block.parameters.as_deref().unwrap_or("{}")) else {
            continue;
        };
        let key = normalize_title(&title);
        let rows = value_rows(&block.values);
        let mandate = Mandate {
            title,
            rows,
            decision_id: block.id.clone(),
            signed_by: block.signed_by.clone(),
            signed_at: block.signed_at.clone(),
        };
        latest_signed.insert(key, (mandate, action.to_string()));
    }

    let mut active = Vec::new();
    let mut retired = HashSet::new();
    for (key, (mandate, action)) in latest_signed {
        if action == "retire_card" {
            retired.insert(key);
        } else {
            active.push(mandate);
        }
    }
    active.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));

    let mut proposals = Vec::new();
    for id in order {
        let Some(block) = latest_blocks.get(&id) else {
            continue;
        };
        if block.status != "PROPOSED" {
            continue;
        }
        let action = block.action.as_deref().unwrap_or("").trim();
        if action != "sign_card" && action != "retire_card" {
            continue;
        }
        let Some(title) = card_title(block.parameters.as_deref().unwrap_or("{}")) else {
            continue;
        };
        proposals.push(Proposal {
            key: normalize_title(&title),
            title,
            action: action.to_string(),
            rows: value_rows(&block.values),
            decision_id: block.id.clone(),
            timestamp: block.timestamp.clone(),
            line: block.line,
        });
    }
    proposals.sort_by_key(|proposal| proposal.line);

    Ok(Snapshot {
        active,
        retired,
        proposals,
    })
}

pub fn active_mandates(chapter: &Path) -> AppResult<Vec<Mandate>> {
    Ok(snapshot(chapter)?.active)
}

fn active_rows(snapshot: &Snapshot, exclude_title: Option<&str>) -> Vec<ActiveRow> {
    let excluded = exclude_title.map(normalize_title);
    let mut rows = Vec::new();
    for mandate in &snapshot.active {
        if excluded
            .as_deref()
            .map(|key| key == normalize_title(&mandate.title))
            .unwrap_or(false)
        {
            continue;
        }
        for row in &mandate.rows {
            rows.push(ActiveRow {
                card: mandate.title.clone(),
                key: normalize_variable(&row.variable),
                variable: row.variable.clone(),
                value: row.value.clone(),
            });
        }
    }
    rows
}

fn conflict(card: &str, variable: &str, mandated: &str, proposed: &str) -> Conflict {
    Conflict {
        card: card.to_string(),
        variable: variable.to_string(),
        mandated: mandated.to_string(),
        proposed: proposed.to_string(),
    }
}

fn conflict_error(conflict: Conflict, source: &str) -> AppError {
    AppError::new(
        "mandateConflict",
        format!(
            "BillBoard card \"{}\" mandates {} = {}; {} has {}. Update the signed card first or use the mandated value.",
            conflict.card, conflict.variable, conflict.mandated, source, conflict.proposed
        ),
    )
}

fn check_values(rows: &[ValuePair], active: &[ActiveRow]) -> Option<Conflict> {
    for pair in rows {
        let key = normalize_variable(&pair.name);
        if let Some(row) = active.iter().find(|row| row.key == key) {
            if !value_equivalent(&pair.value, &row.value) {
                return Some(conflict(&row.card, &row.variable, &row.value, &pair.value));
            }
        }
    }
    None
}

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

fn walk_parameters(
    value: &Value,
    inherited: Option<&ActiveRow>,
    active: &[ActiveRow],
) -> Option<Conflict> {
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                let key_norm = normalize_variable(key);
                let matched = active.iter().find(|row| row.key == key_norm);
                if let Some(text) = scalar_text(item) {
                    if let Some(row) = matched {
                        if !value_equivalent(&text, &row.value) {
                            return Some(conflict(&row.card, &row.variable, &row.value, &text));
                        }
                    }
                } else if let Some(found) = walk_parameters(item, matched, active) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => {
            for item in items {
                if let Some(found) = walk_parameters(item, inherited, active) {
                    return Some(found);
                }
            }
            None
        }
        _ => {
            if let Some(row) = inherited {
                if let Some(text) = scalar_text(value) {
                    if !value_equivalent(&text, &row.value) {
                        return Some(conflict(&row.card, &row.variable, &row.value, &text));
                    }
                }
            }
            None
        }
    }
}

fn split_md_cells(line: &str) -> Vec<String> {
    let mut text = line.trim();
    if let Some(stripped) = text.strip_prefix('|') {
        text = stripped;
    }
    if let Some(stripped) = text.strip_suffix('|') {
        text = stripped;
    }
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in text.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '|' {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    if escaped {
        current.push('\\');
    }
    cells.push(current.trim().to_string());
    cells
}

fn strip_md_wrappers(text: &str) -> &str {
    let mut value = text.trim();
    loop {
        let next = if value.len() >= 2 && value.starts_with('`') && value.ends_with('`') {
            &value[1..value.len() - 1]
        } else if value.len() >= 2 && value.starts_with('$') && value.ends_with('$') {
            &value[1..value.len() - 1]
        } else if value.len() >= 2 && value.starts_with('*') && value.ends_with('*') {
            &value[1..value.len() - 1]
        } else {
            value
        };
        let next = next.trim();
        if next == value {
            break;
        }
        value = next;
    }
    value
}

fn variable_variants(variable: &str) -> Vec<String> {
    let raw = variable.trim();
    let mut variants = vec![raw.to_string()];
    if let Some((head, tail)) = raw.rsplit_once('_') {
        let tail = tail.trim_matches(['{', '}']);
        if GREEK.iter().any(|(name, _)| *name == tail) {
            variants.push(format!("{head}_\\{tail}"));
            variants.push(format!("{head}_{{\\{tail}}}"));
        }
    }
    let normalized = normalize_variable(raw);
    if !normalized.is_empty() && normalized != raw.to_lowercase() {
        variants.push(normalized);
    }
    variants.sort();
    variants.dedup();
    variants
}

fn strip_leading_markers(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        if let Some(stripped) = text.strip_prefix(['$', '`', '*']) {
            text = stripped;
        } else {
            return text;
        }
    }
}

fn capture_value(rest: &str, mandated: &str) -> Option<String> {
    let text = strip_leading_markers(rest);
    if text.is_empty() {
        return None;
    }
    let mandated_text = normalized_value_text(mandated);
    let mandated_unit = parse_value(&mandated_text).map(|(_, unit)| unit);
    if let Some((_, consumed)) = parse_number_prefix(text) {
        let mut captured = text[..consumed].to_string();
        let trailing = &text[consumed..];
        let trimmed = trailing.trim_start();
        let wants_unit = mandated_unit.as_deref().map(|unit| !unit.is_empty()).unwrap_or(false);
        if wants_unit && !trimmed.is_empty() {
            let starts_unit = trimmed
                .chars()
                .next()
                .map(|ch| ch.is_alphabetic() || ch == '%' || ch == '°' || ch == 'µ')
                .unwrap_or(false);
            if starts_unit {
                let unit: String = trimmed
                    .chars()
                    .take_while(|ch| ch.is_alphanumeric() || "/%°µ^".contains(*ch))
                    .collect();
                if !unit.is_empty() {
                    captured.push(' ');
                    captured.push_str(&unit);
                }
            }
        }
        let captured = strip_md_wrappers(&captured)
            .trim_end_matches(['.', ',', ';', ')', ']'])
            .trim()
            .to_string();
        return (!captured.is_empty()).then_some(captured);
    }
    let token: String = text
        .chars()
        .take_while(|ch| !ch.is_whitespace() && !",;)|$`*".contains(*ch))
        .collect();
    let token = token.trim_end_matches(['.', ',', ';']).to_string();
    (!token.is_empty()).then_some(token)
}

fn scan_text_for_rows_full(
    text: &str,
    active: &[ActiveRow],
) -> (Vec<ProseConflict>, HashMap<String, usize>) {
    let mut conflicts = Vec::new();
    let mut latest: HashMap<String, usize> = HashMap::new();
    for (line_index, line) in text.lines().enumerate() {
        let line_number = line_index + 1;
        if line.contains('|') {
            let cells = split_md_cells(line);
            for (index, cell) in cells.iter().enumerate() {
                if index + 1 >= cells.len() {
                    continue;
                }
                let key = normalize_variable(cell);
                if key.is_empty() {
                    continue;
                }
                if let Some(row) = active.iter().find(|row| row.key == key) {
                    latest.insert(row.key.clone(), line_number);
                    let found = strip_md_wrappers(&cells[index + 1]).to_string();
                    let symbolic_definition = parse_value(&found).is_none()
                        && parse_value(&row.value).is_some();
                    if !found.is_empty()
                        && !symbolic_definition
                        && !value_equivalent(&found, &row.value)
                    {
                        conflicts.push(ProseConflict {
                            file: String::new(),
                            line: line_number,
                            card: row.card.clone(),
                            variable: row.variable.clone(),
                            mandated: row.value.clone(),
                            found,
                        });
                    }
                }
            }
        }
        let lower_line = line.to_lowercase();
        for row in active {
            let mut hit = false;
            for variant in variable_variants(&row.variable) {
                let needle = variant.to_lowercase();
                if needle.is_empty() {
                    continue;
                }
                let mut from = 0;
                while let Some(offset) = lower_line[from..].find(&needle) {
                    let start = from + offset;
                    let end = start + needle.len();
                    let before_ok = lower_line[..start]
                        .chars()
                        .next_back()
                        .map(|ch| !(ch.is_alphanumeric() || ch == '_'))
                        .unwrap_or(true);
                    let after_raw = &line[end..];
                    let after_ok = after_raw
                        .chars()
                        .next()
                        .map(|ch| !(ch.is_alphanumeric() || ch == '_'))
                        .unwrap_or(true);
                    from = end;
                    if !before_ok || !after_ok {
                        continue;
                    }
                    let rest = strip_leading_markers(after_raw);
                    let op_len = if rest.starts_with(":=") {
                        Some(2)
                    } else if rest.starts_with('=')
                        && !rest.starts_with("==")
                        && !rest.starts_with("=>")
                    {
                        Some(1)
                    } else if rest.starts_with('→') {
                        Some('→'.len_utf8())
                    } else if rest.starts_with("->") {
                        Some(2)
                    } else if rest.to_lowercase().starts_with("is set to")
                        && rest["is set to".len()..]
                            .chars()
                            .next()
                            .map(|ch| !ch.is_alphanumeric())
                            .unwrap_or(true)
                    {
                        Some("is set to".len())
                    } else {
                        None
                    };
                    let Some(op_len) = op_len else {
                        continue;
                    };
                    let value_text = &rest[op_len..];
                    if let Some(found) = capture_value(value_text, &row.value) {
                        latest.insert(row.key.clone(), line_number);
                        let symbolic_definition = parse_value(&found).is_none()
                            && parse_value(&row.value).is_some();
                        if !symbolic_definition && !value_equivalent(&found, &row.value) {
                            conflicts.push(ProseConflict {
                                file: String::new(),
                                line: line_number,
                                card: row.card.clone(),
                                variable: row.variable.clone(),
                                mandated: row.value.clone(),
                                found,
                            });
                            hit = true;
                            break;
                        }
                    }
                }
                if hit {
                    break;
                }
            }
        }
    }
    conflicts.sort_by(|a, b| {
        (a.line, &a.variable, &a.found).cmp(&(b.line, &b.variable, &b.found))
    });
    conflicts.dedup_by(|a, b| a.line == b.line && a.variable == b.variable);
    (conflicts, latest)
}

fn scan_text_for_rows(text: &str, active: &[ActiveRow]) -> Vec<ProseConflict> {
    scan_text_for_rows_full(text, active).0
}

/// Scans prose while ignoring superseded assignments: only the last explicit
/// assignment of each variable counts. Used for the append-only ScratchPad.
fn scan_text_for_rows_latest(text: &str, active: &[ActiveRow]) -> Vec<ProseConflict> {
    let (conflicts, latest) = scan_text_for_rows_full(text, active);
    conflicts
        .into_iter()
        .filter(|conflict| {
            latest.get(&normalize_variable(&conflict.variable)) == Some(&conflict.line)
        })
        .collect()
}

/// Scans prose against a hypothetical card's rows (used by the proposal
/// advisory). File is the stage file name.
pub fn scan_stage_conflicts(
    chapter: &Path,
    title: &str,
    rows: &[CardRow],
) -> Vec<ProseConflict> {
    let active: Vec<ActiveRow> = rows
        .iter()
        .map(|row| ActiveRow {
            card: title.to_string(),
            key: normalize_variable(&row.variable),
            variable: row.variable.clone(),
            value: row.value.clone(),
        })
        .collect();
    if active.is_empty() {
        return Vec::new();
    }
    let files = [
        "instruct.qmd",
        "scratchpad.qmd",
        "results.qmd",
        "draft.qmd",
        "publish.qmd",
        "present.qmd",
    ];
    let mut conflicts = Vec::new();
    for file in files {
        let Ok(text) = std::fs::read_to_string(chapter.join(file)) else {
            continue;
        };
        for mut found in scan_text_for_rows(&text, &active) {
            found.file = file.to_string();
            conflicts.push(found);
        }
    }
    conflicts
}

/// Blocking prose scan for card signing: every current stage document is
/// checked in full, except the append-only ScratchPad where only each
/// variable's latest assignment counts so superseded history never blocks a
/// card.
pub fn scan_stage_conflicts_blocking(
    chapter: &Path,
    title: &str,
    rows: &[CardRow],
) -> Vec<ProseConflict> {
    let active: Vec<ActiveRow> = rows
        .iter()
        .map(|row| ActiveRow {
            card: title.to_string(),
            key: normalize_variable(&row.variable),
            variable: row.variable.clone(),
            value: row.value.clone(),
        })
        .collect();
    if active.is_empty() {
        return Vec::new();
    }
    let mut conflicts = Vec::new();
    for file in ["instruct.qmd", "results.qmd", "draft.qmd", "publish.qmd", "present.qmd"] {
        let Ok(text) = std::fs::read_to_string(chapter.join(file)) else {
            continue;
        };
        for mut found in scan_text_for_rows(&text, &active) {
            found.file = file.to_string();
            conflicts.push(found);
        }
    }
    if let Ok(text) = std::fs::read_to_string(chapter.join("scratchpad.qmd")) {
        for mut found in scan_text_for_rows_latest(&text, &active) {
            found.file = "scratchpad.qmd".to_string();
            conflicts.push(found);
        }
    }
    conflicts
}

fn board_conflict_error(title: &str, conflicts: &[ProseConflict]) -> AppError {
    let mut message = format!(
        "BillBoard card \"{title}\" conflicts with {} value{} in the chapter:",
        conflicts.len(),
        if conflicts.len() == 1 { "" } else { "s" }
    );
    for conflict in conflicts.iter().take(4) {
        message.push_str(&format!(
            "\n- {}:{} — {} = {} (card expects {})",
            conflict.file, conflict.line, conflict.variable, conflict.found, conflict.mandated
        ));
    }
    if conflicts.len() > 4 {
        message.push_str(&format!("\n- …and {} more", conflicts.len() - 4));
    }
    message.push_str("\nResolve the conflicts, then re-scan and sign the card.");
    AppError::new("billboardConflict", message)
}

fn validate_values_parameters(
    chapter: &Path,
    values: &[ValuePair],
    parameters: &str,
    exclude_title: Option<&str>,
) -> AppResult<()> {
    let snap = snapshot(chapter)?;
    let active = active_rows(&snap, exclude_title);
    if active.is_empty() {
        return Ok(());
    }
    if let Some(found) = check_values(values, &active) {
        return Err(conflict_error(found, "this decision"));
    }
    let text = parameters.trim();
    if text.is_empty() || text == "{}" {
        return Ok(());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(_)) => {
            let value: Value = serde_json::from_str(text).map_err(|err| {
                AppError::new("badParameters", format!("decision parameters are not JSON: {err}"))
            })?;
            if let Some(found) = walk_parameters(&value, None, &active) {
                return Err(conflict_error(found, "this decision"));
            }
        }
        Ok(_) | Err(_) => {
            if let Some(found) = scan_text_for_rows(text, &active).into_iter().next() {
                return Err(conflict_error(
                    conflict(&found.card, &found.variable, &found.mandated, &found.found),
                    "this decision",
                ));
            }
        }
    }
    Ok(())
}

/// Checks a proposed/signed card against the current BillBoard file, other
/// active cards, and checks a normal Decision's values/parameters.
pub fn validate_sign_transition(
    chapter: &Path,
    action: &str,
    parameters: &str,
    values: &[ValuePair],
) -> AppResult<()> {
    let action = action.trim();
    if action == "sign_card" {
        let title = card_title(parameters).ok_or_else(|| {
            AppError::new(
                "badCardProposal",
                "a sign_card decision needs a card title in its parameters",
            )
        })?;
        let card = crate::billboard::find_card(chapter, &title)?.ok_or_else(|| {
            AppError::new(
                "cardChanged",
                format!(
                    "BillBoard card \"{title}\" is no longer on the board; propose the signature again."
                ),
            )
        })?;
        let proposed = value_rows(values);
        if proposed.is_empty() {
            return Err(AppError::new(
                "emptyCard",
                "a BillBoard card needs at least one variable/value row",
            ));
        }
        if !rows_equivalent(&card.rows, &proposed) {
            return Err(AppError::new(
                "cardChanged",
                format!(
                    "BillBoard card \"{title}\" changed after the signature was proposed; delete the proposal and propose it again."
                ),
            ));
        }
        validate_values_parameters(chapter, values, "{}", Some(&title))?;
        crate::billboard::validate_card_rows(&proposed)?;
        let conflicts = scan_stage_conflicts_blocking(chapter, &title, &proposed);
        if !conflicts.is_empty() {
            return Err(board_conflict_error(&title, &conflicts));
        }
        return Ok(());
    }
    if action == "retire_card" {
        let title = card_title(parameters).ok_or_else(|| {
            AppError::new(
                "badCardProposal",
                "a retire_card decision needs a card title in its parameters",
            )
        })?;
        let snap = snapshot(chapter)?;
        let key = normalize_title(&title);
        if !snap
            .active
            .iter()
            .any(|mandate| normalize_title(&mandate.title) == key)
        {
            return Err(AppError::new(
                "cardChanged",
                format!("BillBoard card \"{title}\" has no active mandate to retire."),
            ));
        }
        return Ok(());
    }
    validate_values_parameters(chapter, values, parameters, None)
}

/// Gate for editing a Decision: lifecycle decisions are immutable; ordinary
/// edits cannot introduce a conflicting value.
pub fn validate_edit(
    chapter: &Path,
    action: &str,
    parameters: &str,
    values: &[ValuePair],
) -> AppResult<()> {
    let action = action.trim();
    if action == "sign_card" || action == "retire_card" {
        return Err(AppError::new(
            "mandateDecisionLocked",
            "BillBoard sign_card and retire_card decisions are locked; propose a new one from BillBoard instead.",
        ));
    }
    validate_values_parameters(chapter, values, parameters, None)
}

fn collect_json_text(value: &Value, out: &mut String) {
    match value {
        Value::String(text) => {
            out.push_str(text);
            out.push('\n');
        }
        Value::Array(items) => {
            for item in items {
                collect_json_text(item, out);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_json_text(item, out);
            }
        }
        _ => {}
    }
}

/// Gate for executing a signed decision: structured values/parameters and
/// explicit task/argument assignments are checked before anything spawns.
pub fn validate_execution(chapter: &Path, decision: &Decision) -> AppResult<()> {
    let snap = snapshot(chapter)?;
    let active = active_rows(&snap, None);
    if active.is_empty() {
        return Ok(());
    }
    let parameters = decision.parameters.as_deref().unwrap_or("{}");
    let values = decision.values.clone();
    if let Some(found) = check_values(&values, &active) {
        return Err(conflict_error(found, "this run"));
    }
    let mut prose = String::new();
    if let Some(action) = decision.action.as_deref() {
        prose.push_str(action);
        prose.push('\n');
    }
    if let Ok(value) = serde_json::from_str::<Value>(parameters) {
        match value {
            Value::Object(_) => {
                if let Some(found) = walk_parameters(
                    &serde_json::from_str(parameters).unwrap_or(Value::Null),
                    None,
                    &active,
                ) {
                    return Err(conflict_error(found, "this run"));
                }
                collect_json_text(&serde_json::from_str(parameters).unwrap_or(Value::Null), &mut prose);
            }
            _ => prose.push_str(parameters),
        }
    } else {
        prose.push_str(parameters);
    }
    if let Some(found) = scan_text_for_rows(&prose, &active).into_iter().next() {
        return Err(conflict_error(
            conflict(&found.card, &found.variable, &found.mandated, &found.found),
            "this run",
        ));
    }
    Ok(())
}

/// Lists explicit conflicting assignments in prose against the active cards.
pub fn scan_text_conflicts(chapter: &Path, text: &str) -> AppResult<Vec<ProseConflict>> {
    let snap = snapshot(chapter)?;
    let active = active_rows(&snap, None);
    if active.is_empty() {
        return Ok(Vec::new());
    }
    Ok(scan_text_for_rows(text, &active))
}

/// Refuses prose containing an explicit conflicting assignment.
pub fn validate_prose(chapter: &Path, text: &str) -> AppResult<()> {
    let snap = snapshot(chapter)?;
    let active = active_rows(&snap, None);
    if active.is_empty() {
        return Ok(());
    }
    if let Some(found) = scan_text_for_rows(text, &active).into_iter().next() {
        return Err(conflict_error(
            conflict(&found.card, &found.variable, &found.mandated, &found.found),
            "this text",
        ));
    }
    Ok(())
}

/// The leading prompt block injected into every agent brief and OpenCode
/// prompt. Empty when no card is in force.
pub fn prompt_block(chapter: &Path) -> AppResult<String> {
    let mandates = active_mandates(chapter)?;
    if mandates.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::new();
    out.push_str("## BillBoard mandates (signed, in force)\n\n");
    out.push_str("These values are absolute. Do not contradict, recompute, replace or run with another value. If a task requires a different value, stop and report the conflict.\n\n");
    for mandate in &mandates {
        let signer = mandate.signed_by.as_deref().unwrap_or("the scientist");
        let when = mandate.signed_at.as_deref().unwrap_or("an earlier decision");
        out.push_str(&format!("- Card \"{}\" — signed by {signer} at {when}\n", mandate.title));
        for row in &mandate.rows {
            out.push_str(&format!("  - {} = {}\n", row.variable, row.value));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billboard;
    use crate::decision_log::{propose_full, transition, ValuePair};

    fn chapter(root: &Path) -> std::path::PathBuf {
        let chapter = root.join("chapter-01");
        for dir in fs_guard::CHAPTER_DIRS {
            std::fs::create_dir_all(chapter.join(dir)).unwrap();
        }
        for file in fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        std::fs::write(chapter.join("decisions.qmd"), "# Workbench\n").unwrap();
        std::fs::write(chapter.join("billboard.qmd"), "# BillBoard\n").unwrap();
        chapter
    }

    fn with_test_key() {
        use std::sync::Once;
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            let dir = std::env::temp_dir().join("numtac-test-signing-billboard");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("key");
            if !path.exists() {
                std::fs::write(&path, b"numtac-test-key-billboard-0123456789").unwrap();
            }
            std::env::set_var("NUMTAC_SIGNING_KEY", &path);
        });
    }

    fn pair(name: &str, value: &str) -> ValuePair {
        ValuePair {
            name: name.to_string(),
            value: value.to_string(),
        }
    }

    fn propose_sign(chapter: &Path, title: &str, values: &[ValuePair]) -> String {
        let proposal = propose_full(
            chapter,
            "decision",
            "sign_card",
            &format!("{{\"card\":\"{title}\"}}"),
            &format!("Sign BillBoard card \"{title}\""),
            "",
            "",
            values,
        )
        .unwrap();
        proposal.id.unwrap()
    }

    #[test]
    fn comparison_normalises_names_and_numeric_values() {
        assert_eq!(normalize_variable("$Re_\\tau$"), "re_tau");
        assert_eq!(normalize_variable("Re_tau"), "re_tau");
        assert_eq!(normalize_variable("`mesh.dx`"), "mesh.dx");
        assert!(value_equivalent("180", "180.0"));
        assert!(value_equivalent("1.0 mm", "1 mm"));
        assert!(value_equivalent("8pi", "8π"));
        assert!(!value_equivalent("25 mm", "0.025 m"));
        assert!(!value_equivalent("395", "180"));
        let rows = vec![
            CardRow { variable: "Re_tau".into(), value: "180".into() },
            CardRow { variable: "domain.length".into(), value: "25 mm".into() },
        ];
        assert!(rows_equivalent(
            &rows,
            &[
                CardRow { variable: "$Re_\\tau$".into(), value: "180.0".into() },
                CardRow { variable: "domain.length".into(), value: "25 mm".into() },
            ]
        ));
    }

    #[test]
    fn comparison_survives_lone_markdown_wrappers() {
        assert_eq!(normalize_variable("`"), "`");
        assert_eq!(normalize_variable("$"), "$");
        assert_eq!(normalize_variable("*"), "*");
        assert_eq!(normalize_variable("$$"), "");
        assert_eq!(normalize_variable("***"), "*");
    }

    #[test]
    fn conflicting_prose_blocks_propose_and_scratchpad_latest_wins() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        std::fs::write(
            ch.join("scratchpad.qmd"),
            "`|name = expr;` declarations are not in dependency order.\n\n| Re_tau | 395 |\n",
        )
        .unwrap();
        billboard::add_card(
            &ch,
            "Domain",
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "180".into() }],
            None,
        )
        .unwrap();
        // A conflicting latest assignment blocks the proposal; the log is untouched.
        let err = billboard::propose_sign(&ch, "Domain baseline").unwrap_err();
        assert_eq!(err.code, "billboardConflict");
        assert!(err.message.contains("Re_tau"));
        assert!(err.message.contains("395"));
        assert!(decision_log::list_decisions(&ch).unwrap().is_empty());

        // Superseded ScratchPad history no longer blocks: the latest assignment wins.
        std::fs::write(
            ch.join("scratchpad.qmd"),
            "`|name = expr;` declarations are not in dependency order.\n\n| Re_tau | 395 |\n\nRe_tau = 180\n",
        )
        .unwrap();
        let result = billboard::propose_sign(&ch, "Domain baseline").unwrap();
        assert!(result.decision.id.is_some());

        // A newer conflicting assignment is the latest one and blocks again.
        let mut text = std::fs::read_to_string(ch.join("scratchpad.qmd")).unwrap();
        text.push_str("\nRe_tau = 190\n");
        std::fs::write(ch.join("scratchpad.qmd"), text).unwrap();
        let err = billboard::propose_sign(&ch, "Domain baseline").unwrap_err();
        assert_eq!(err.code, "billboardConflict");
        assert!(err.message.contains("190"));
    }

    #[test]
    fn prose_conflict_blocks_sign_transition_without_appending() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        std::fs::write(ch.join("instruct.qmd"), "# Instructions\n\nRe_tau = 395\n").unwrap();
        billboard::add_card(
            &ch,
            "Domain",
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "180".into() }],
            None,
        )
        .unwrap();
        let id = propose_sign(&ch, "Domain baseline", &[pair("Re_tau", "180")]);
        let before = decision_log::list_blocks(&ch).unwrap().len();
        let err = transition(&ch, &id, "SIGNED").unwrap_err();
        assert_eq!(err.code, "billboardConflict");
        assert_eq!(decision_log::list_blocks(&ch).unwrap().len(), before);
    }

    #[test]
    fn signed_card_becomes_active_and_transition_keeps_values() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        billboard::add_card(
            &ch,
            "Domain",
            "Domain baseline",
            &[
                CardRow { variable: "Re_tau".into(), value: "180".into() },
                CardRow { variable: "domain.length".into(), value: "25 mm".into() },
            ],
            None,
        )
        .unwrap();
        let values = [
            pair("Re_tau", "180"),
            pair("domain.length", "25 mm"),
        ];
        let id = propose_sign(&ch, "Domain baseline", &values);
        transition(&ch, &id, "SIGNED").unwrap();
        // The signed transition block itself must verify from the log.
        let rows = decision_log::list_decisions(&ch).unwrap();
        let signed = rows.iter().find(|row| row.id.as_deref() == Some(id.as_str())).unwrap();
        assert!(signed.verified, "the signed card decision lost its values or signature");
        let mandates = active_mandates(&ch).unwrap();
        assert_eq!(mandates.len(), 1);
        assert_eq!(mandates[0].title, "Domain baseline");
        assert_eq!(mandates[0].rows[0].value, "180");

        let view = billboard::read_view(&ch).unwrap();
        let card = &view.sections[0].cards[0];
        assert_eq!(card.state, "signed");
    }

    #[test]
    fn conflicts_are_refused_at_signing_and_execution() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        billboard::add_card(
            &ch,
            "Domain",
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "180".into() }],
            None,
        )
        .unwrap();
        let values = [pair("Re_tau", "180")];
        let id = propose_sign(&ch, "Domain baseline", &values);
        transition(&ch, &id, "SIGNED").unwrap();

        // A normal decision with a conflicting value cannot be signed.
        let other = propose_full(
            &ch,
            "decision",
            "Run",
            "{\"task\":\"Run Re_tau = 395\"}",
            "Run at 395",
            "",
            "",
            &[pair("Re_tau", "395")],
        )
        .unwrap();
        let err = transition(&ch, other.id.as_deref().unwrap(), "SIGNED").unwrap_err();
        assert_eq!(err.code, "mandateConflict");
        assert!(err.message.contains("Domain baseline"));
        assert!(err.message.contains("180"));

        // A second card with the same variable and a different value is refused.
        billboard::add_card(
            &ch,
            "Other",
            "Other card",
            &[CardRow { variable: "Re_tau".into(), value: "200".into() }],
            None,
        )
        .unwrap();
        let id2 = propose_sign(&ch, "Other card", &[pair("Re_tau", "200")]);
        assert_eq!(
            transition(&ch, &id2, "SIGNED").unwrap_err().code,
            "mandateConflict"
        );

        // Execution gate catches an explicit task assignment.
        let signed = decision_log::list_decisions(&ch)
            .unwrap()
            .into_iter()
            .find(|row| row.id.as_deref() == Some(id.as_str()))
            .unwrap();
        let mut bad_run = signed.clone();
        bad_run.action = Some("Run with Re_tau = 395".into());
        let err = validate_execution(&ch, &bad_run).unwrap_err();
        assert_eq!(err.code, "mandateConflict");
    }

    #[test]
    fn revise_retire_and_missing_states_follow_the_log() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        billboard::add_card(
            &ch,
            "Domain",
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "180".into() }],
            None,
        )
        .unwrap();
        let id = propose_sign(&ch, "Domain baseline", &[pair("Re_tau", "180")]);
        transition(&ch, &id, "SIGNED").unwrap();

        // Editing rows while a mandate is active needs the revise flag.
        let err = billboard::update_card(
            &ch,
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "200".into() }],
            false,
        )
        .unwrap_err();
        assert_eq!(err.code, "cardSigned");
        billboard::update_card(
            &ch,
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "200".into() }],
            true,
        )
        .unwrap();
        let view = billboard::read_view(&ch).unwrap();
        assert_eq!(view.sections[0].cards[0].state, "stale");
        let id2 = propose_sign(&ch, "Domain baseline", &[pair("Re_tau", "200")]);
        let view = billboard::read_view(&ch).unwrap();
        assert_eq!(view.sections[0].cards[0].state, "revising");
        // Old mandate stays in force while the revision is unsigned.
        assert!(validate_prose(&ch, "Re_tau = 180").is_ok());
        assert!(validate_prose(&ch, "Re_tau = 200").is_err());
        transition(&ch, &id2, "SIGNED").unwrap();
        assert!(validate_prose(&ch, "Re_tau = 200").is_ok());
        assert!(validate_prose(&ch, "Re_tau = 180").is_err());

        // Deleting the card leaves the mandate visible and enforced.
        billboard::remove_card(&ch, "Domain baseline").unwrap_err();
        let text = std::fs::read_to_string(ch.join("billboard.qmd")).unwrap();
        std::fs::write(ch.join("billboard.qmd"), "# BillBoard\n\n").unwrap();
        let view = billboard::read_view(&ch).unwrap();
        assert!(view.sections.iter().any(|section| {
            section.cards.iter().any(|card| card.state == "missing")
        }));
        assert!(validate_prose(&ch, "Re_tau = 395").is_err());
        billboard::restore_card(&ch, "Domain baseline").unwrap();
        let view = billboard::read_view(&ch).unwrap();
        assert!(view.sections.iter().any(|section| {
            section.cards.iter().any(|card| card.state == "signed")
        }));

        // Retiring through a signed Decision removes the mandate.
        let retire = propose_full(
            &ch,
            "decision",
            "retire_card",
            "{\"card\":\"Domain baseline\"}",
            "Retire card",
            "",
            "",
            &[],
        )
        .unwrap();
        transition(&ch, retire.id.as_deref().unwrap(), "SIGNED").unwrap();
        assert!(active_mandates(&ch).unwrap().is_empty());
        assert!(validate_prose(&ch, "Re_tau = 395").is_ok());
        let _ = text;
    }

    #[test]
    fn stale_proposals_cannot_be_signed() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        billboard::add_card(
            &ch,
            "Domain",
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "180".into() }],
            None,
        )
        .unwrap();
        let id = propose_sign(&ch, "Domain baseline", &[pair("Re_tau", "180")]);
        billboard::update_card(
            &ch,
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "200".into() }],
            true,
        )
        .unwrap();
        let err = transition(&ch, &id, "SIGNED").unwrap_err();
        assert_eq!(err.code, "cardChanged");
    }

    #[test]
    fn lifecycle_decisions_cannot_be_edited() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        billboard::add_card(
            &ch,
            "Domain",
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "180".into() }],
            None,
        )
        .unwrap();
        let id = propose_sign(&ch, "Domain baseline", &[pair("Re_tau", "180")]);
        transition(&ch, &id, "SIGNED").unwrap();
        let err = decision_log::edit_decision_full(
            &ch,
            &id,
            "sign_card",
            "{\"card\":\"Domain baseline\"}",
            "x",
            "",
            "",
            &[],
        )
        .unwrap_err();
        assert_eq!(err.code, "mandateDecisionLocked");
    }

    #[test]
    fn prose_scanner_matches_explicit_assignments_and_tables() {
        assert_eq!(
            scan_text_for_rows(
                "Re_tau = 395 on the fine mesh",
                &[ActiveRow {
                    card: "Domain".into(),
                    key: "re_tau".into(),
                    variable: "Re_tau".into(),
                    value: "180".into(),
                }]
            )
            .len(),
            1
        );
        assert_eq!(
            scan_text_for_rows(
                "| Re_tau | 395 |",
                &[ActiveRow {
                    card: "Domain".into(),
                    key: "re_tau".into(),
                    variable: "Re_tau".into(),
                    value: "180".into(),
                }]
            )
            .len(),
            1
        );
        assert_eq!(
            scan_text_for_rows(
                "$Re_\\tau = 180$ and Re_tau = 180.0",
                &[ActiveRow {
                    card: "Domain".into(),
                    key: "re_tau".into(),
                    variable: "Re_tau".into(),
                    value: "180".into(),
                }]
            )
            .len(),
            0
        );
    }

    #[test]
    fn prompt_block_and_blocking_scan_use_signed_cards() {
        with_test_key();
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        billboard::add_card(
            &ch,
            "Domain",
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "180".into() }],
            None,
        )
        .unwrap();
        let id = propose_sign(&ch, "Domain baseline", &[pair("Re_tau", "180")]);
        transition(&ch, &id, "SIGNED").unwrap();

        let block = prompt_block(&ch).unwrap();
        assert!(block.contains("BillBoard mandates"));
        assert!(block.contains("Domain baseline"));
        assert!(block.contains("Re_tau = 180"));
        assert!(block.contains("absolute"));

        std::fs::write(
            ch.join("instruct.qmd"),
            "# Instructions\n\nRun Re_tau = 395 on the fine mesh.\n\n| Re_tau | 395 |\n",
        )
        .unwrap();
        let conflicts = scan_stage_conflicts_blocking(
            &ch,
            "Domain baseline",
            &[CardRow { variable: "Re_tau".into(), value: "180".into() }],
        );
        assert_eq!(conflicts.len(), 2);
        assert!(conflicts.iter().all(|conflict| conflict.file == "instruct.qmd"));

        for snippet in [
            "Re_tau = 395",
            "Re_tau := 395",
            "Re_tau → 395",
            "Re_tau is set to 395",
            "$Re_\\tau$ = 395",
            "| `Re_tau` | 395 |",
        ] {
            assert!(
                validate_prose(&ch, snippet).is_err(),
                "expected a conflict for {snippet:?}"
            );
        }
        assert!(validate_prose(&ch, "Re_tau = 180.0 and the Reynolds number was 395").is_ok());
    }
}
