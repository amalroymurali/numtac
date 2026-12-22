//! BillBoard — the chapter canvas of variable/value cards.
//!
//! `billboard.qmd` is an optional chapter-root file. Sections are `##`
//! headings; each card is a `.numtac-card` fenced div with a `###` title, a
//! `Variable | Value` pipe table, an optional `Source:` note and any extra
//! display prose. Signed mandates live in `decisions.qmd`; the canvas is the
//! editable board around them.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::decision_log;
use crate::error::{AppError, AppResult};
use crate::fs_guard;
use crate::mandates::{self, Mandate, Proposal};

pub const BILLBOARD_FILE: &str = "billboard.qmd";
pub const DEFAULT_SECTION: &str = "General";
pub const RECOVERED_SECTION: &str = "Recovered";
pub const MISSING_SECTION: &str = "Signed mandates not on board";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardRow {
    pub variable: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawCard {
    pub title: String,
    pub section: String,
    pub rows: Vec<CardRow>,
    pub source: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
struct CardBlock {
    title: Option<String>,
    rows: Vec<CardRow>,
    source: Option<String>,
    extras: Vec<String>,
    error: Option<String>,
    raw: String,
}

#[derive(Debug, Clone)]
enum Block {
    Prose(String),
    Card(CardBlock),
}

#[derive(Debug, Clone)]
struct Section {
    title: String,
    blocks: Vec<Block>,
}

#[derive(Debug, Clone, Default)]
pub struct BillboardDoc {
    preamble: String,
    sections: Vec<Section>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardDraft {
    pub title: String,
    pub rows: Vec<CardRow>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardProposalInfo {
    pub decision_id: Option<String>,
    pub action: String,
    pub rows: Vec<CardRow>,
    pub timestamp: Option<String>,
    pub matches_current: bool,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillboardCard {
    pub title: String,
    pub section: String,
    pub rows: Vec<CardRow>,
    pub source: Option<String>,
    pub state: String,
    pub mandate: Option<Mandate>,
    pub proposal: Option<CardProposalInfo>,
    pub parse_error: Option<String>,
    pub value_errors: Vec<String>,
    pub missing: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillboardSection {
    pub title: String,
    pub cards: Vec<BillboardCard>,
    pub synthetic: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillboardView {
    pub exists: bool,
    pub sections: Vec<BillboardSection>,
    pub parse_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CodeConflict {
    pub file: String,
    pub line: Option<usize>,
    pub variable: String,
    pub mandated: String,
    pub found: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardConflictReport {
    pub title: String,
    pub rows: Vec<CardRow>,
    pub prose: Vec<mandates::ProseConflict>,
    pub code: Vec<CodeConflict>,
    pub clean: bool,
    /// A prefilled `## Decision draft` for the ScratchPad.
    pub draft: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardProposalResult {
    pub decision: crate::decision_log::Decision,
    pub view: BillboardView,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardRetireResult {
    pub decision: crate::decision_log::Decision,
    pub view: BillboardView,
}

const LATEX_FORMULA_MARKERS: [&str; 13] = [
    "\\frac", "\\sqrt", "\\sum", "\\int", "\\prod", "\\log", "\\exp", "\\sin",
    "\\cos", "\\tan", "\\cdot", "\\times", "\\left",
];
const RELATION_OPERATORS: [&str; 15] = [
    "=", ":=", "→", "->", "=>", "⇒", "≈", "≡", "≠", "≤", "≥", "<=", ">=", "!=", "\\right",
];
const FORMULA_FUNCTIONS: [&str; 15] = [
    "log10", "log", "ln", "sqrt", "exp", "sin", "cos", "tan", "mean", "sum", "min",
    "max", "abs", "median", "std",
];

fn strip_parenthetical_notes(value: &str) -> Option<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '(' {
            let is_note = out
                .chars()
                .next_back()
                .map(|previous| previous.is_whitespace())
                .unwrap_or(true);
            let mut depth = 0usize;
            let mut close = None;
            for (offset, candidate) in chars[index..].iter().enumerate() {
                if *candidate == '(' {
                    depth += 1;
                } else if *candidate == ')' {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(index + offset);
                        break;
                    }
                }
            }
            let Some(close) = close else {
                return None;
            };
            if is_note {
                out.push(' ');
            } else {
                for candidate in &chars[index..=close] {
                    out.push(*candidate);
                }
            }
            index = close + 1;
        } else if ch == ')' {
            return None;
        } else {
            out.push(ch);
            index += 1;
        }
    }
    Some(out)
}

fn has_formula_function(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("np.") {
        return true;
    }
    for name in FORMULA_FUNCTIONS {
        let mut from = 0usize;
        while let Some(offset) = lower[from..].find(name) {
            let at = from + offset;
            from = at + name.len();
            let before = lower[..at].chars().next_back();
            if before
                .map(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.')
                .unwrap_or(false)
            {
                continue;
            }
            let after = lower[from..].trim_start();
            if after.starts_with('(') {
                return true;
            }
        }
    }
    false
}

fn has_arithmetic_expression(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0usize;
    while start < chars.len() && chars[start].is_whitespace() {
        start += 1;
    }
    if matches!(chars.get(start), Some('+') | Some('-')) {
        start += 1;
    }
    let mut masked = String::new();
    for index in start..chars.len() {
        let ch = chars[index];
        if (ch == '+' || ch == '-')
            && index >= 2
            && (chars[index - 1] == 'e' || chars[index - 1] == 'E')
            && chars[index - 2].is_ascii_digit()
        {
            continue;
        }
        masked.push(ch);
    }
    if masked.contains('+') || masked.contains('*') {
        return true;
    }
    let spaced = masked.split_whitespace().collect::<Vec<_>>().join(" ");
    if spaced.contains(" - ") || spaced.contains(" − ") {
        return true;
    }
    if spaced.contains(" / ") || spaced.contains(" % ") {
        return true;
    }
    let bytes = masked.as_bytes();
    for index in 1..bytes.len().saturating_sub(1) {
        if bytes[index] == b'/' && bytes[index - 1].is_ascii_digit() && bytes[index + 1].is_ascii_digit() {
            return true;
        }
    }
    false
}

/// Returns why a value is a formula/expression rather than a concrete value.
///
/// Parenthetical notes are treated as commentary and ignored, so
/// `72.0022 Hz (target 72 Hz)` passes; an equation such as `50 Dj = 2.5 m`
/// fails. Units (`m/s`, `m^2`, `dB(acoustic)/Hz`), ranges (`0.05-3.0`) and
/// scientific notation (`7.579e-08 s`) are accepted.
pub fn value_formula_error(value: &str) -> Option<&'static str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Some(without_notes) = strip_parenthetical_notes(trimmed) else {
        return Some("has unbalanced parentheses that look like an expression");
    };
    let text = without_notes.trim();
    if text.is_empty() {
        return None;
    }
    if text.contains("^{") || LATEX_FORMULA_MARKERS.iter().any(|marker| text.contains(marker)) {
        return Some("uses LaTeX formula notation");
    }
    if RELATION_OPERATORS.iter().any(|operator| text.contains(operator)) {
        return Some("contains an equation or assignment");
    }
    if text.contains("//") || text.contains("**") || text.contains('×') || text.contains('÷') {
        return Some("contains arithmetic or code operators");
    }
    if has_formula_function(text) {
        return Some("contains a function or calculation");
    }
    if has_arithmetic_expression(text) {
        return Some("contains an arithmetic expression");
    }
    None
}

fn formula_value_error() -> &'static str {
    // Kept separate so the message is identical everywhere a row is refused.
    "rows hold values only"
}

/// Validates every row value and refuses formulas or equations.
pub fn validate_card_rows(rows: &[CardRow]) -> AppResult<()> {
    for row in rows {
        if let Some(reason) = value_formula_error(&row.value) {
            return Err(AppError::new(
                "formulaValue",
                format!(
                    "BillBoard {}: \"{}\" = \"{}\" {reason}. Use a concrete value (units and a short parenthetical note are allowed), not a formula or equation.",
                    formula_value_error(),
                    row.variable,
                    row.value
                ),
            ));
        }
    }
    Ok(())
}

/// One message per offending row, shown on the card and in the composer.
pub fn card_value_errors(rows: &[CardRow]) -> Vec<String> {
    rows.iter()
        .filter_map(|row| {
            value_formula_error(&row.value).map(|reason| {
                format!(
                    "values only: \"{}\" = \"{}\" {reason}",
                    row.variable, row.value
                )
            })
        })
        .collect()
}

fn board_conflict_summary(title: &str, conflicts: &[mandates::ProseConflict]) -> String {
    let mut out = format!(
        "BillBoard card \"{title}\" conflicts with {} value{} in the chapter:",
        conflicts.len(),
        if conflicts.len() == 1 { "" } else { "s" }
    );
    for conflict in conflicts.iter().take(4) {
        out.push_str(&format!(
            "\n- {}:{} — {} = {} (card expects {})",
            conflict.file, conflict.line, conflict.variable, conflict.found, conflict.mandated
        ));
    }
    if conflicts.len() > 4 {
        out.push_str(&format!("\n- …and {} more", conflicts.len() - 4));
    }
    out.push_str("\nResolve the conflicts, then re-scan and sign the card.");
    out
}

/// Builds the prefilled ScratchPad Decision draft that asks the build agent to
/// resolve the listed conflicts.
pub fn resolution_draft(
    title: &str,
    rows: &[CardRow],
    prose: &[mandates::ProseConflict],
    code: &[CodeConflict],
) -> String {
    let count = prose.len() + code.len();
    let mut out = String::new();
    out.push_str("\n\n## Decision draft\n\n");
    out.push_str("### What\n\n");
    out.push_str(&format!("Resolve BillBoard conflicts for \"{title}\"\n\n"));
    out.push_str("### Why\n\n");
    out.push_str(&format!(
        "Signing this BillBoard card is blocked by {count} conflict{} between the card's values and the chapter. Update the conflicting code, ScratchPad, Instructions or card so every value agrees, then re-scan and sign the card.\n\n",
        if count == 1 { "" } else { "s" }
    ));
    out.push_str("### Details\n\n");
    out.push_str(&format!("Card: \"{title}\"\n\n"));
    if !rows.is_empty() {
        out.push_str("Card values:\n");
        for row in rows {
            out.push_str(&format!("- {} = {}\n", row.variable, row.value));
        }
        out.push('\n');
    }
    if !prose.is_empty() {
        out.push_str("Prose conflicts:\n");
        for conflict in prose {
            out.push_str(&format!(
                "- {}:{} — {} = {} (card expects {})\n",
                conflict.file, conflict.line, conflict.variable, conflict.found, conflict.mandated
            ));
        }
        out.push('\n');
    }
    if !code.is_empty() {
        out.push_str("Code conflicts:\n");
        for conflict in code {
            let line = conflict
                .line
                .map(|line| format!(":{line}"))
                .unwrap_or_default();
            let detail = if conflict.detail.trim().is_empty() {
                String::new()
            } else {
                format!(" — {}", conflict.detail.trim())
            };
            out.push_str(&format!(
                "- {}{} — {} = {} (card expects {}){}\n",
                conflict.file, line, conflict.variable, conflict.found, conflict.mandated, detail
            ));
        }
        out.push('\n');
    }
    out.push_str("Update only what is needed: change the code, the Instructions, the ScratchPad (append a correction rather than rewriting history), or the card so the values agree with this card. Do not edit `decisions.qmd`. If a card value itself is wrong, revise the card in BillBoard instead. When the edits are complete, re-scan and sign the card.\n");
    out
}

/// Builds the conflict report returned to the UI before a sign attempt.
pub fn build_conflict_report(
    chapter: &Path,
    title: &str,
    rows: Vec<CardRow>,
    prose: Vec<mandates::ProseConflict>,
    code: Vec<CodeConflict>,
) -> CardConflictReport {
    let _ = chapter;
    let clean = prose.is_empty() && code.is_empty();
    let draft = if clean {
        String::new()
    } else {
        resolution_draft(title, &rows, &prose, &code)
    };
    CardConflictReport {
        title: title.to_string(),
        rows,
        prose,
        code,
        clean,
        draft,
    }
}

/// Loads a card for the sign conflict scan and refuses malformed/formula rows.
pub fn sign_check_card(chapter: &Path, title: &str) -> AppResult<(String, Vec<CardRow>)> {
    let (doc, _) = load_doc(chapter)?;
    let (section_index, block_index) = locate_card(&doc, title)?;
    let Block::Card(card) = &doc.sections[section_index].blocks[block_index] else {
        unreachable!("located block is a card");
    };
    if card.error.is_some() {
        return Err(AppError::new(
            "malformedCard",
            card.error
                .clone()
                .unwrap_or_else(|| "the card is malformed".to_string()),
        ));
    }
    let rows = clean_rows(&card.rows)?;
    Ok((card_title(card), rows))
}

/// Refuses a `sign_card` proposal/sign while deterministic prose conflicts exist.
pub fn refuse_prose_conflicts(
    chapter: &Path,
    title: &str,
    rows: &[CardRow],
) -> AppResult<()> {
    let conflicts = mandates::scan_stage_conflicts_blocking(chapter, title, rows);
    if conflicts.is_empty() {
        Ok(())
    } else {
        Err(AppError::new(
            "billboardConflict",
            board_conflict_summary(title, &conflicts),
        ))
    }
}

fn split_table_row(line: &str) -> Vec<String> {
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

fn is_separator_row(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let trimmed = cell.trim();
            !trimmed.is_empty()
                && trimmed
                    .chars()
                    .all(|ch| ch == '-' || ch == ':' || ch == ' ')
                && trimmed.contains('-')
        })
}

fn parse_card(lines: &[String]) -> CardBlock {
    let raw = lines.join("\n");
    let mut title: Option<String> = None;
    let mut table_lines: Vec<String> = Vec::new();
    let mut source: Option<String> = None;
    let mut extras: Vec<String> = Vec::new();

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if title.is_none() {
            if let Some(rest) = trimmed.strip_prefix("### ") {
                title = Some(rest.trim().to_string());
                continue;
            }
        }
        if trimmed.starts_with('|') {
            table_lines.push(trimmed.to_string());
            continue;
        }
        if trimmed.to_lowercase().starts_with("source:") {
            let value = trimmed["source:".len()..].trim();
            if !value.is_empty() {
                source = Some(value.to_string());
            }
            continue;
        }
        extras.push(trimmed.to_string());
    }

    let mut rows = Vec::new();
    let mut header_seen = false;
    for line in &table_lines {
        let cells = split_table_row(line);
        if is_separator_row(&cells) {
            continue;
        }
        if !header_seen {
            header_seen = true;
            continue;
        }
        if cells.len() < 2 {
            continue;
        }
        let variable = cells[0].trim().to_string();
        let value = cells[1].trim().to_string();
        if variable.is_empty() || value.is_empty() {
            continue;
        }
        rows.push(CardRow { variable, value });
    }

    let mut errors = Vec::new();
    if title.is_none() {
        errors.push("card has no ### title".to_string());
    }
    if rows.is_empty() {
        errors.push("card has no variable/value rows".to_string());
    }
    let error = if errors.is_empty() {
        None
    } else {
        Some(errors.join("; "))
    };

    CardBlock {
        title,
        rows,
        source,
        extras,
        error,
        raw,
    }
}

fn flush_prose(blocks: &mut Vec<Block>, prose: &mut Vec<String>) {
    while prose.last().map(|line| line.trim().is_empty()).unwrap_or(false) {
        prose.pop();
    }
    while prose.first().map(|line| line.trim().is_empty()).unwrap_or(false) {
        prose.remove(0);
    }
    if !prose.is_empty() {
        blocks.push(Block::Prose(prose.join("\n")));
    }
    prose.clear();
}

pub fn parse(text: &str) -> BillboardDoc {
    let lines: Vec<&str> = text.lines().collect();
    let mut doc = BillboardDoc::default();
    let mut index = 0;
    while index < lines.len() && !lines[index].strip_prefix("## ").is_some() {
        doc.preamble.push_str(lines[index]);
        doc.preamble.push('\n');
        index += 1;
    }
    doc.preamble = doc.preamble.trim_end().to_string();

    while index < lines.len() {
        let Some(rest) = lines[index].strip_prefix("## ") else {
            index += 1;
            continue;
        };
        let title = rest.trim().trim_end_matches('#').trim().to_string();
        index += 1;
        let mut blocks = Vec::new();
        let mut prose: Vec<String> = Vec::new();
        while index < lines.len() && lines[index].strip_prefix("## ").is_none() {
            let trimmed = lines[index].trim();
            if trimmed.starts_with(":::") && trimmed.contains(".numtac-card") {
                flush_prose(&mut blocks, &mut prose);
                index += 1;
                let mut card_lines: Vec<String> = Vec::new();
                while index < lines.len() {
                    let closing = lines[index].trim();
                    if closing == ":::" || closing.starts_with(":::") {
                        index += 1;
                        break;
                    }
                    card_lines.push(lines[index].to_string());
                    index += 1;
                }
                blocks.push(Block::Card(parse_card(&card_lines)));
            } else {
                prose.push(lines[index].to_string());
                index += 1;
            }
        }
        flush_prose(&mut blocks, &mut prose);
        doc.sections.push(Section { title, blocks });
    }
    doc
}

fn card_title(card: &CardBlock) -> String {
    card.title
        .clone()
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| "Untitled card".to_string())
}

fn escape_cell(value: &str) -> String {
    value.replace('|', "\\|").replace('\n', " ")
}

fn render_card(card: &CardBlock) -> String {
    if card.error.is_some() {
        return card.raw.trim_end().to_string();
    }
    let mut out = String::new();
    out.push_str("::: {.numtac-card}\n");
    out.push_str(&format!("### {}\n\n", card_title(card)));
    out.push_str("| Variable | Value |\n| --- | --- |\n");
    for row in &card.rows {
        out.push_str(&format!(
            "| {} | {} |\n",
            escape_cell(&row.variable),
            escape_cell(&row.value)
        ));
    }
    if let Some(source) = &card.source {
        out.push('\n');
        out.push_str(&format!("Source: {source}\n"));
    }
    for extra in &card.extras {
        out.push('\n');
        out.push_str(extra);
        out.push('\n');
    }
    out.push_str(":::");
    out
}

pub fn render(doc: &BillboardDoc) -> String {
    let mut out = String::new();
    let preamble = doc.preamble.trim();
    if !preamble.is_empty() {
        out.push_str(preamble);
        out.push_str("\n\n");
    }
    for (index, section) in doc.sections.iter().enumerate() {
        if index > 0 && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&format!("## {}\n\n", section.title.trim()));
        for block in &section.blocks {
            match block {
                Block::Prose(text) => {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        out.push_str(trimmed);
                        out.push_str("\n\n");
                    }
                }
                Block::Card(card) => {
                    out.push_str(&render_card(card));
                    out.push_str("\n\n");
                }
            }
        }
    }
    let mut result = out.trim_end().to_string();
    result.push('\n');
    result
}

fn load_doc(chapter: &Path) -> AppResult<(BillboardDoc, bool)> {
    let path = chapter.join(BILLBOARD_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => Ok((parse(&text), true)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok((
            BillboardDoc {
                preamble: "# BillBoard".to_string(),
                sections: Vec::new(),
            },
            false,
        )),
        Err(err) => Err(AppError::new(
            "io",
            format!("cannot read {}: {err}", path.display()),
        )),
    }
}

fn write_doc(chapter: &Path, doc: &BillboardDoc) -> AppResult<()> {
    if !chapter.is_dir() {
        return Err(AppError::new(
            "notADirectory",
            format!("chapter is not a folder: {}", chapter.display()),
        ));
    }
    let chapter = chapter.canonicalize().map_err(|err| {
        AppError::new("io", format!("cannot resolve {}: {err}", chapter.display()))
    })?;
    if let Err(violations) = fs_guard::validate_chapter_schema(&chapter) {
        return Err(AppError::new(
            "invalidChapter",
            format!(
                "refusing to write into a chapter that violates the closed schema ({} violation(s))",
                violations.len()
            ),
        ));
    }
    let temp = chapter.join("code").join(".numtac-billboard.tmp");
    let target = chapter.join(BILLBOARD_FILE);
    fs::write(&temp, render(doc).as_bytes()).map_err(|err| {
        AppError::new("io", format!("cannot write {}: {err}", temp.display()))
    })?;
    fs::rename(&temp, &target).map_err(|err| {
        let _ = fs::remove_file(&temp);
        AppError::new("io", format!("cannot replace {}: {err}", target.display()))
    })?;
    Ok(())
}

fn clean_rows(rows: &[CardRow]) -> AppResult<Vec<CardRow>> {
    let mut cleaned = Vec::new();
    for row in rows {
        let variable = row.variable.trim();
        let value = row.value.trim();
        if variable.is_empty() || value.is_empty() {
            return Err(AppError::new(
                "emptyRow",
                "every BillBoard row needs a variable and a value",
            ));
        }
        if let Some(reason) = value_formula_error(value) {
            return Err(AppError::new(
                "formulaValue",
                format!(
                    "BillBoard {}: \"{variable}\" = \"{value}\" {reason}. Use a concrete value (units and a short parenthetical note are allowed), not a formula or equation.",
                    formula_value_error()
                ),
            ));
        }
        cleaned.push(CardRow {
            variable: variable.to_string(),
            value: value.to_string(),
        });
    }
    if cleaned.is_empty() {
        return Err(AppError::new(
            "emptyCard",
            "a BillBoard card needs at least one variable/value row",
        ));
    }
    Ok(cleaned)
}

fn clean_title(title: &str) -> AppResult<String> {
    let title = title.trim();
    if title.is_empty() {
        return Err(AppError::new(
            "emptyTitle",
            "a BillBoard card needs a title",
        ));
    }
    Ok(title.to_string())
}

fn all_card_titles(doc: &BillboardDoc) -> Vec<String> {
    let mut titles = Vec::new();
    for section in &doc.sections {
        for block in &section.blocks {
            if let Block::Card(card) = block {
                titles.push(card_title(card));
            }
        }
    }
    titles
}

fn locate_card(doc: &BillboardDoc, title: &str) -> AppResult<(usize, usize)> {
    let key = mandates::normalize_title(title);
    let mut matches = Vec::new();
    for (section_index, section) in doc.sections.iter().enumerate() {
        for (block_index, block) in section.blocks.iter().enumerate() {
            if let Block::Card(card) = block {
                if mandates::normalize_title(&card_title(card)) == key {
                    matches.push((section_index, block_index));
                }
            }
        }
    }
    match matches.len() {
        0 => Err(AppError::new(
            "unknownCard",
            format!("no BillBoard card titled {title:?}"),
        )),
        1 => Ok(matches[0]),
        _ => Err(AppError::new(
            "duplicateCardTitle",
            format!("more than one BillBoard card is titled {title:?}"),
        )),
    }
}

fn ensure_section<'a>(doc: &'a mut BillboardDoc, title: &str) -> &'a mut Section {
    let clean = if title.trim().is_empty() {
        DEFAULT_SECTION.to_string()
    } else {
        title.trim().to_string()
    };
    let key = mandates::normalize_title(&clean);
    if let Some(index) = doc
        .sections
        .iter()
        .position(|section| mandates::normalize_title(&section.title) == key)
    {
        return &mut doc.sections[index];
    }
    doc.sections.push(Section {
        title: clean,
        blocks: Vec::new(),
    });
    doc.sections.last_mut().expect("section was just pushed")
}

fn raw_card(block: &CardBlock, section: &str) -> RawCard {
    RawCard {
        title: card_title(block),
        section: section.to_string(),
        rows: block.rows.clone(),
        source: block.source.clone(),
        error: block.error.clone(),
    }
}

/// Finds one card by normalized title. Duplicate titles are an error.
pub fn find_card(chapter: &Path, title: &str) -> AppResult<Option<RawCard>> {
    let (doc, _) = load_doc(chapter)?;
    let key = mandates::normalize_title(title);
    let mut matches = Vec::new();
    for section in &doc.sections {
        for block in &section.blocks {
            if let Block::Card(card) = block {
                if mandates::normalize_title(&card_title(card)) == key {
                    matches.push(raw_card(card, &section.title));
                }
            }
        }
    }
    match matches.len() {
        0 => Ok(None),
        1 => Ok(Some(matches.remove(0))),
        _ => Err(AppError::new(
            "duplicateCardTitle",
            format!("more than one BillBoard card is titled {title:?}"),
        )),
    }
}

/// Adds a draft card to a section (creating the section if needed).
pub fn add_card(
    chapter: &Path,
    section: &str,
    title: &str,
    rows: &[CardRow],
    source: Option<&str>,
) -> AppResult<()> {
    let title = clean_title(title)?;
    let rows = clean_rows(rows)?;
    let (mut doc, _) = load_doc(chapter)?;
    let key = mandates::normalize_title(&title);
    if all_card_titles(&doc)
        .iter()
        .any(|existing| mandates::normalize_title(existing) == key)
    {
        return Err(AppError::new(
            "duplicateCardTitle",
            format!("a BillBoard card titled {title:?} already exists"),
        ));
    }
    let source = source
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let section = ensure_section(&mut doc, section);
    section.blocks.push(Block::Card(CardBlock {
        title: Some(title),
        rows,
        source,
        extras: Vec::new(),
        error: None,
        raw: String::new(),
    }));
    write_doc(chapter, &doc)
}

/// Updates a card's rows. A card with an active mandate needs `revise`.
pub fn update_card(chapter: &Path, title: &str, rows: &[CardRow], revise: bool) -> AppResult<()> {
    update_card_with_title(chapter, title, None, rows, revise)
}

/// Updates a card's rows and, for an unsigned card, optionally its title.
/// A card with an active mandate needs `revise` to change rows and its title
/// is locked because it is the mandate identity.
pub fn update_card_with_title(
    chapter: &Path,
    title: &str,
    new_title: Option<&str>,
    rows: &[CardRow],
    revise: bool,
) -> AppResult<()> {
    let rows = clean_rows(rows)?;
    let (mut doc, _) = load_doc(chapter)?;
    let (section_index, block_index) = locate_card(&doc, title)?;
    let snap = mandates::snapshot(chapter)?;
    let key = mandates::normalize_title(title);
    let active = snap
        .active
        .iter()
        .any(|mandate| mandates::normalize_title(&mandate.title) == key);
    if active && !revise {
        return Err(AppError::new(
            "cardSigned",
            "this card has a signed mandate; use Revise to change its rows and propose a new signature",
        ));
    }
    let renamed = match new_title {
        Some(candidate) => {
            let clean = clean_title(candidate)?;
            if mandates::normalize_title(&clean) != key {
                Some(clean)
            } else {
                None
            }
        }
        None => None,
    };
    if renamed.is_some() && active {
        return Err(AppError::new(
            "cardSigned",
            "a signed card's title is its identity; retire it and create a new card to change the title",
        ));
    }
    if let Some(clean) = &renamed {
        let new_key = mandates::normalize_title(clean);
        let mut duplicate = false;
        'sections: for (sidx, section) in doc.sections.iter().enumerate() {
            for (bidx, block) in section.blocks.iter().enumerate() {
                if sidx == section_index && bidx == block_index {
                    continue;
                }
                if let Block::Card(card) = block {
                    if mandates::normalize_title(&card_title(card)) == new_key {
                        duplicate = true;
                        break 'sections;
                    }
                }
            }
        }
        if duplicate {
            return Err(AppError::new(
                "duplicateCardTitle",
                format!("a BillBoard card titled {clean:?} already exists"),
            ));
        }
    }
    let block = match &mut doc.sections[section_index].blocks[block_index] {
        Block::Card(card) => card,
        Block::Prose(_) => unreachable!("located block is a card"),
    };
    if block.error.is_some() {
        return Err(AppError::new(
            "malformedCard",
            block
                .error
                .clone()
                .unwrap_or_else(|| "the card is malformed".to_string()),
        ));
    }
    block.rows = rows;
    if let Some(clean) = renamed {
        block.title = Some(clean);
    }
    write_doc(chapter, &doc)
}

/// Removes a card that is not backed by an active mandate.
pub fn remove_card(chapter: &Path, title: &str) -> AppResult<()> {
    let (mut doc, _) = load_doc(chapter)?;
    let (section_index, block_index) = locate_card(&doc, title)?;
    let snap = mandates::snapshot(chapter)?;
    let key = mandates::normalize_title(title);
    if snap
        .active
        .iter()
        .any(|mandate| mandates::normalize_title(&mandate.title) == key)
    {
        return Err(AppError::new(
            "cardMandated",
            "this card has an active mandate; retire it through a Decision before removing it",
        ));
    }
    doc.sections[section_index].blocks.remove(block_index);
    write_doc(chapter, &doc)
}

/// Restores a card's rows from its signed mandate, recreating a missing card.
pub fn restore_card(chapter: &Path, title: &str) -> AppResult<()> {
    let (mut doc, _) = load_doc(chapter)?;
    let snap = mandates::snapshot(chapter)?;
    let key = mandates::normalize_title(title);
    let mandate = snap
        .active
        .iter()
        .find(|mandate| mandates::normalize_title(&mandate.title) == key)
        .cloned()
        .ok_or_else(|| {
            AppError::new(
                "noMandate",
                format!("BillBoard card {title:?} has no active mandate to restore"),
            )
        })?;
    let located = {
        let key = mandates::normalize_title(title);
        let mut matches = Vec::new();
        for (section_index, section) in doc.sections.iter().enumerate() {
            for (block_index, block) in section.blocks.iter().enumerate() {
                if let Block::Card(card) = block {
                    if mandates::normalize_title(&card_title(card)) == key {
                        matches.push((section_index, block_index));
                    }
                }
            }
        }
        matches
    };
    match located.len() {
        0 => {
            let section = ensure_section(&mut doc, RECOVERED_SECTION);
            section.blocks.push(Block::Card(CardBlock {
                title: Some(mandate.title.clone()),
                rows: mandate.rows.clone(),
                source: None,
                extras: Vec::new(),
                error: None,
                raw: String::new(),
            }));
        }
        1 => {
            let (section_index, block_index) = located[0];
            if let Block::Card(card) = &mut doc.sections[section_index].blocks[block_index] {
                card.title = Some(mandate.title.clone());
                card.rows = mandate.rows.clone();
                card.error = None;
            }
        }
        _ => {
            return Err(AppError::new(
                "duplicateCardTitle",
                format!("more than one BillBoard card is titled {title:?}"),
            ));
        }
    }
    write_doc(chapter, &doc)
}

/// Moves a card to a section at a card index (display-only layout).
pub fn move_card(chapter: &Path, title: &str, to_section: &str, index: usize) -> AppResult<()> {
    let (mut doc, _) = load_doc(chapter)?;
    let (section_index, block_index) = locate_card(&doc, title)?;
    let block = doc.sections[section_index].blocks.remove(block_index);
    let target = ensure_section(&mut doc, to_section);
    let card_positions: Vec<usize> = target
        .blocks
        .iter()
        .enumerate()
        .filter_map(|(block_index, block)| matches!(block, Block::Card(_)).then_some(block_index))
        .collect();
    let insert_at = if index >= card_positions.len() {
        target.blocks.len()
    } else {
        card_positions[index]
    };
    target.blocks.insert(insert_at, block);
    write_doc(chapter, &doc)
}

/// Reorders whole sections (display-only layout).
pub fn move_section(chapter: &Path, title: &str, to_index: usize) -> AppResult<()> {
    let (mut doc, _) = load_doc(chapter)?;
    let key = mandates::normalize_title(title);
    let from = doc
        .sections
        .iter()
        .position(|section| mandates::normalize_title(&section.title) == key)
        .ok_or_else(|| AppError::new("unknownSection", format!("no BillBoard section {title:?}")))?;
    let section = doc.sections.remove(from);
    let target = to_index.min(doc.sections.len());
    doc.sections.insert(target, section);
    write_doc(chapter, &doc)
}

fn proposal_info(
    proposal: &Proposal,
    matches_current: bool,
) -> CardProposalInfo {
    CardProposalInfo {
        decision_id: proposal.decision_id.clone(),
        action: proposal.action.clone(),
        rows: proposal.rows.clone(),
        timestamp: proposal.timestamp.clone(),
        matches_current,
        line: proposal.line,
    }
}

/// Reads the canvas and resolves each card against the signed Decision log.
pub fn read_view(chapter: &Path) -> AppResult<BillboardView> {
    let (doc, exists) = load_doc(chapter)?;
    let snap = mandates::snapshot(chapter)?;
    let mut active_by_key: HashMap<String, Mandate> = HashMap::new();
    for mandate in &snap.active {
        active_by_key.insert(mandates::normalize_title(&mandate.title), mandate.clone());
    }
    let retired = snap.retired.clone();
    let proposals = snap.proposals.clone();
    let mut parse_errors = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut sections = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    for section in &doc.sections {
        let mut cards = Vec::new();
        for block in &section.blocks {
            let Block::Card(card) = block else {
                continue;
            };
            let title = card_title(card);
            let key = mandates::normalize_title(&title);
            *seen.entry(key.clone()).or_insert(0) += 1;
            seen_keys.insert(key.clone());
            let mandate = active_by_key.get(&key).cloned();
            let latest_sign = proposals
                .iter()
                .rev()
                .find(|proposal| proposal.key == key && proposal.action == "sign_card");
            let latest_retire = proposals
                .iter()
                .rev()
                .find(|proposal| proposal.key == key && proposal.action == "retire_card");
            let sign_matches = latest_sign
                .map(|proposal| mandates::rows_equivalent(&card.rows, &proposal.rows))
                .unwrap_or(false);
            let retire_matches = latest_retire
                .map(|_| mandate.is_some())
                .unwrap_or(false);

            let state = if card.error.is_some() {
                if let Some(message) = &card.error {
                    parse_errors.push(format!("{title}: {message}"));
                }
                "malformed"
            } else if let Some(active) = &mandate {
                if mandates::rows_equivalent(&card.rows, &active.rows) {
                    if retire_matches {
                        "retiring"
                    } else {
                        "signed"
                    }
                } else if sign_matches {
                    "revising"
                } else {
                    "stale"
                }
            } else if retired.contains(&key) {
                if sign_matches {
                    "awaitingSignature"
                } else {
                    "retired"
                }
            } else if sign_matches {
                "awaitingSignature"
            } else {
                "draft"
            };

            let proposal = if mandate.is_some() {
                latest_retire
                    .map(|proposal| proposal_info(proposal, retire_matches))
                    .or_else(|| {
                        latest_sign.map(|proposal| proposal_info(proposal, sign_matches))
                    })
            } else {
                latest_sign
                    .map(|proposal| proposal_info(proposal, sign_matches))
                    .or_else(|| {
                        latest_retire.map(|proposal| proposal_info(proposal, false))
                    })
            };
            let value_errors = card_value_errors(&card.rows);
            cards.push(BillboardCard {
                title,
                section: section.title.clone(),
                rows: card.rows.clone(),
                source: card.source.clone(),
                state: state.to_string(),
                mandate,
                proposal,
                parse_error: card.error.clone(),
                value_errors,
                missing: false,
            });
        }
        sections.push(BillboardSection {
            title: section.title.clone(),
            cards,
            synthetic: false,
        });
    }

    for (key, count) in &seen {
        if *count > 1 {
            parse_errors.push(format!(
                "duplicate card title: {key} appears {count} times; rename or remove the duplicates"
            ));
        }
    }

    let mut missing_cards = Vec::new();
    for mandate in &snap.active {
        let key = mandates::normalize_title(&mandate.title);
        if seen_keys.contains(&key) {
            continue;
        }
        let latest_retire = proposals
            .iter()
            .rev()
            .find(|proposal| proposal.key == key && proposal.action == "retire_card");
        let proposal = latest_retire.map(|proposal| proposal_info(proposal, true));
        let value_errors = card_value_errors(&mandate.rows);
        missing_cards.push(BillboardCard {
            title: mandate.title.clone(),
            section: MISSING_SECTION.to_string(),
            rows: mandate.rows.clone(),
            source: None,
            state: "missing".to_string(),
            mandate: Some(mandate.clone()),
            proposal,
            parse_error: None,
            value_errors,
            missing: true,
        });
    }
    if !missing_cards.is_empty() {
        sections.insert(
            0,
            BillboardSection {
                title: MISSING_SECTION.to_string(),
                cards: missing_cards,
                synthetic: true,
            },
        );
    }

    Ok(BillboardView {
        exists,
        sections,
        parse_errors,
    })
}

/// Creates a proposed `sign_card` Decision for an existing card and returns
/// any advisory prose conflicts.
pub fn propose_sign(chapter: &Path, title: &str) -> AppResult<CardProposalResult> {
    let (doc, _) = load_doc(chapter)?;
    let (section_index, block_index) = locate_card(&doc, title)?;
    let Block::Card(card) = &doc.sections[section_index].blocks[block_index] else {
        unreachable!("located block is a card");
    };
    if card.error.is_some() {
        return Err(AppError::new(
            "malformedCard",
            card.error
                .clone()
                .unwrap_or_else(|| "the card is malformed".to_string()),
        ));
    }
    let rows = clean_rows(&card.rows)?;
    let title_text = card_title(card);
    let snap = mandates::snapshot(chapter)?;
    let key = mandates::normalize_title(&title_text);
    let values: Vec<decision_log::ValuePair> = rows
        .iter()
        .map(|row| decision_log::ValuePair {
            name: row.variable.clone(),
            value: row.value.clone(),
        })
        .collect();
    // A pending or signed card must not conflict with another active card.
    mandates::validate_sign_transition(
        chapter,
        "sign_card",
        &format!("{{\"card\":{}}}", serde_json::to_string(&title_text).unwrap_or_else(|_| "\"\"".to_string())),
        &values,
    )?;
    if snap.active.iter().any(|mandate| {
        mandates::normalize_title(&mandate.title) == key
            && mandates::rows_equivalent(&mandate.rows, &rows)
    }) {
        return Err(AppError::new(
            "cardAlreadySigned",
            "this exact card is already signed and in force",
        ));
    }
    let parameters = format!(
        "{{\"card\":{}}}",
        serde_json::to_string(&title_text).unwrap_or_else(|_| "\"\"".to_string())
    );
    let what = format!("Sign BillBoard card \"{title_text}\"");
    let why = "Put this card's variables and values in force for every agent and run.";
    let decision = decision_log::propose_full(
        chapter,
        "decision",
        "sign_card",
        &parameters,
        &what,
        why,
        "",
        &values,
    )?;
    let view = read_view(chapter)?;
    Ok(CardProposalResult { decision, view })
}

/// Creates a proposed `retire_card` Decision for a card in force.
pub fn propose_retire(chapter: &Path, title: &str) -> AppResult<CardRetireResult> {
    let snap = mandates::snapshot(chapter)?;
    let key = mandates::normalize_title(title);
    let mandate = snap
        .active
        .iter()
        .find(|mandate| mandates::normalize_title(&mandate.title) == key)
        .ok_or_else(|| {
            AppError::new(
                "noMandate",
                format!("BillBoard card {title:?} has no active mandate to retire"),
            )
        })?;
    let parameters = format!(
        "{{\"card\":{}}}",
        serde_json::to_string(&mandate.title).unwrap_or_else(|_| "\"\"".to_string())
    );
    let what = format!("Retire BillBoard card \"{}\"", mandate.title);
    let why = "Take this card out of force for agents and runs.";
    let decision = decision_log::propose_full(
        chapter,
        "decision",
        "retire_card",
        &parameters,
        &what,
        why,
        "",
        &[],
    )?;
    let view = read_view(chapter)?;
    Ok(CardRetireResult { decision, view })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(root: &Path) -> std::path::PathBuf {
        let chapter = root.join("chapter-01");
        for dir in fs_guard::CHAPTER_DIRS {
            std::fs::create_dir_all(chapter.join(dir)).unwrap();
        }
        for file in fs_guard::CHAPTER_FILES {
            std::fs::write(chapter.join(file), "# placeholder\n").unwrap();
        }
        std::fs::write(chapter.join("decisions.qmd"), "# Workbench\n").unwrap();
        chapter
    }

    #[test]
    fn parses_and_renders_sections_and_cards() {
        let text = "# BillBoard\n\n## Domain\n\n::: {.numtac-card}\n### Domain baseline\n\n| Variable | Value |\n| --- | --- |\n| Re_tau | 180 |\n| domain.length | 25 mm |\n\nSource: instruct.qmd:14\n:::\n";
        let doc = parse(text);
        assert_eq!(doc.sections.len(), 1);
        assert_eq!(doc.sections[0].title, "Domain");
        let Block::Card(card) = &doc.sections[0].blocks[0] else {
            panic!("expected card")
        };
        assert_eq!(card.title.as_deref(), Some("Domain baseline"));
        assert_eq!(card.rows.len(), 2);
        assert_eq!(card.source.as_deref(), Some("instruct.qmd:14"));
        let rendered = render(&doc);
        assert!(rendered.contains("### Domain baseline"));
        assert!(rendered.contains("| Re_tau | 180 |"));
        let reparsed = parse(&rendered);
        let Block::Card(card2) = &reparsed.sections[0].blocks[0] else {
            panic!("expected card")
        };
        assert_eq!(card2.rows, card.rows);
    }

    #[test]
    fn optional_file_keeps_a_v1_chapter_valid() {
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        assert!(fs_guard::validate_chapter_schema(&ch).is_ok());
        add_card(
            &ch,
            "Domain",
            "Domain baseline",
            &[CardRow {
                variable: "Re_tau".into(),
                value: "180".into(),
            }],
            Some("instruct.qmd:14"),
        )
        .unwrap();
        assert!(ch.join(BILLBOARD_FILE).is_file());
        assert!(fs_guard::validate_chapter_schema(&ch).is_ok());
        let doc = parse(&fs::read_to_string(ch.join(BILLBOARD_FILE)).unwrap());
        assert_eq!(doc.sections[0].title, "Domain");
    }

    #[test]
    fn duplicate_titles_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        let rows = [CardRow {
            variable: "Re_tau".into(),
            value: "180".into(),
        }];
        add_card(&ch, "Domain", "Domain baseline", &rows, None).unwrap();
        let err = add_card(&ch, "Other", "  domain   BASELINE ", &rows, None).unwrap_err();
        assert_eq!(err.code, "duplicateCardTitle");
    }

    #[test]
    fn move_card_and_section_preserve_content() {
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        let rows = [CardRow {
            variable: "Re_tau".into(),
            value: "180".into(),
        }];
        add_card(&ch, "Domain", "Card A", &rows, None).unwrap();
        add_card(&ch, "Domain", "Card B", &rows, None).unwrap();
        move_card(&ch, "Card B", "Mesh", 0).unwrap();
        let view = read_view(&ch).unwrap();
        assert_eq!(view.sections.len(), 2);
        assert_eq!(view.sections[1].title, "Mesh");
        assert_eq!(view.sections[1].cards[0].title, "Card B");
        move_section(&ch, "Mesh", 0).unwrap();
        let view = read_view(&ch).unwrap();
        assert_eq!(view.sections[0].title, "Mesh");
    }

    #[test]
    fn values_only_rule_allows_notes_and_units_but_refuses_formulas() {
        for ok in [
            "180",
            "180.0",
            "1.0 mm",
            "25 mm",
            "8pi",
            "8π",
            "7.579719957552381e-08 s",
            "0.05-3.0",
            "72.0022 Hz (target 72 Hz)",
            "dB(acoustic)/Hz (psd_dBac_hz)",
            "50% efficient",
            "advanced-time FWH (Antares)",
            "25 (10 gc_revolve, 7 gc_cap, 8 isocontour)",
            "p, rho, u, v, w",
        ] {
            assert_eq!(value_formula_error(ok), None, "should allow {ok:?}");
        }
        for bad in [
            "50 Dj = 2.5 m",
            "St = f Dj / Uj",
            "1 + (N - nperseg) // hop (5 for N = 39267)",
            "trapezoid of PSD over the band; OASPL_dB = 10 log10(p2 / p_ref^2)",
            "10 log10(x)",
            "\\frac{a}{b}",
            "sqrt(4)",
            "1/2",
            "2 * x",
            "x^{2}",
            "(target 72 Hz",
        ] {
            assert!(value_formula_error(bad).is_some(), "should refuse {bad:?}");
        }
    }

    #[test]
    fn add_card_and_propose_refuse_formula_values_and_view_labels_them() {
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        let err = add_card(
            &ch,
            "Noise",
            "Noise spectrum",
            &[CardRow {
                variable: "psd.n_averages".into(),
                value: "1 + (N - nperseg) // hop".into(),
            }],
            None,
        )
        .unwrap_err();
        assert_eq!(err.code, "formulaValue");
        assert!(err.message.contains("values only"));

        // A hand-edited card on disk remains visible, flagged, and cannot be proposed.
        fs::write(
            ch.join(BILLBOARD_FILE),
            "# BillBoard\n\n## Noise\n\n::: {.numtac-card}\n### Noise spectrum\n\n| Variable | Value |\n| --- | --- |\n| psd.df | 72.0022 Hz (target 72 Hz) |\n| psd.n_averages | 1 + (N - nperseg) // hop |\n:::\n",
        )
        .unwrap();
        let view = read_view(&ch).unwrap();
        let card = &view.sections[0].cards[0];
        assert_eq!(card.state, "draft");
        assert_eq!(card.value_errors.len(), 1);
        assert!(card.value_errors[0].contains("psd.n_averages"));
        let err = propose_sign(&ch, "Noise spectrum").unwrap_err();
        assert_eq!(err.code, "formulaValue");
    }

    #[test]
    fn resolution_draft_lists_prose_and_code_conflicts() {
        let rows = vec![CardRow {
            variable: "Re_tau".into(),
            value: "180".into(),
        }];
        let prose = vec![mandates::ProseConflict {
            file: "instruct.qmd".into(),
            line: 12,
            card: "Domain baseline".into(),
            variable: "Re_tau".into(),
            mandated: "180".into(),
            found: "395".into(),
        }];
        let code = vec![CodeConflict {
            file: "code/run.py".into(),
            line: Some(42),
            variable: "Re_tau".into(),
            mandated: "180".into(),
            found: "395".into(),
            detail: "hard-coded value".into(),
        }];
        let draft = resolution_draft("Domain baseline", &rows, &prose, &code);
        assert!(draft.contains("## Decision draft"));
        assert!(draft.contains("### What"));
        assert!(draft.contains("Resolve BillBoard conflicts for \"Domain baseline\""));
        assert!(draft.contains("instruct.qmd:12"));
        assert!(draft.contains("code/run.py:42"));
        assert!(draft.contains("Card values:"));
        let report = build_conflict_report(Path::new("."), "Domain baseline", rows, prose, code);
        assert!(!report.clean);
        assert!(report.draft.contains("Code conflicts:"));
    }

    #[test]
    fn malformed_card_is_reported_and_preserved() {
        let tmp = tempfile::tempdir().unwrap();
        let ch = chapter(tmp.path());
        let raw = "# BillBoard\n\n## Domain\n\n::: {.numtac-card}\n### Broken\n\nno table here\n:::\n";
        fs::write(ch.join(BILLBOARD_FILE), raw).unwrap();
        let view = read_view(&ch).unwrap();
        assert_eq!(view.sections[0].cards[0].state, "malformed");
        assert!(!view.parse_errors.is_empty());
        let doc = parse(&fs::read_to_string(ch.join(BILLBOARD_FILE)).unwrap());
        assert!(render(&doc).contains("no table here"));
    }
}
