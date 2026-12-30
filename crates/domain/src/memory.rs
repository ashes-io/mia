//! Shared memory editing and prompt-budgeting rules.
//!
//! Pure logic only: callers read and persist Markdown files in the store while this module
//! normalizes, deduplicates, bounds, and excerpts their contents.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// Hard ceiling for any single memory file managed through Mia's structured edit path.
pub const MAX_MEMORY_BYTES: usize = 128 * 1024;

/// Which writable shared memory tier a bot updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryScope {
    /// The bot's own memory in the active space.
    Bot,
    /// Project-wide memory shared by every bot and session in the project.
    Project,
}

/// Which shared memory tier(s) an agent asks to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryReadScope {
    Bot,
    Project,
    General,
    All,
}

/// How a structured memory mutation applies to an existing Markdown file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryEdit {
    Append,
    Replace,
    Remove,
}

/// Line and byte bounds for injecting one memory tier into startup instructions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryBudget {
    pub max_lines: usize,
    pub max_bytes: usize,
}

impl MemoryBudget {
    pub const PROJECT: Self = Self {
        max_lines: 120,
        max_bytes: 12 * 1024,
    };
    pub const PROJECT_WORKER: Self = Self {
        max_lines: 60,
        max_bytes: 6 * 1024,
    };
    pub const BOT_SPACE: Self = Self {
        max_lines: 120,
        max_bytes: 12 * 1024,
    };
    pub const BOT_GENERAL: Self = Self {
        max_lines: 80,
        max_bytes: 8 * 1024,
    };
}

/// A prompt-ready view of a memory file after applying a [`MemoryBudget`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryExcerpt {
    pub text: String,
    pub total_lines: usize,
    pub total_bytes: usize,
    pub omitted_lines: usize,
    pub truncated: bool,
}

/// Result of applying a [`MemoryEdit`] to a memory file's contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryOutcome {
    pub content: String,
    pub changed: bool,
    pub added_lines: usize,
    pub skipped_duplicates: usize,
}

/// Why a structured memory edit was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MemoryError {
    #[error("the memory entry is empty")]
    Empty,
    #[error("a non-empty target text is required")]
    TargetRequired,
    #[error("the target text was not found in memory")]
    TargetNotFound,
    #[error("the target text matches more than once; give more context")]
    AmbiguousTarget,
    #[error("memory would exceed the {limit}-byte limit ({bytes} bytes)")]
    TooLarge { bytes: usize, limit: usize },
}

/// Applies a normalized, deduplicated, size-bounded edit to a Markdown memory file.
pub fn apply_memory_edit(
    existing: Option<&str>,
    edit: MemoryEdit,
    text: &str,
    target: Option<&str>,
) -> Result<MemoryOutcome, MemoryError> {
    let raw_existing = existing.unwrap_or_default();
    match edit {
        MemoryEdit::Append => append_memory(raw_existing, text),
        MemoryEdit::Replace => replace_memory(raw_existing, text, target),
        MemoryEdit::Remove => remove_memory(raw_existing, target),
    }
}

fn append_memory(raw_existing: &str, text: &str) -> Result<MemoryOutcome, MemoryError> {
    let incoming = normalize_fragment(text);
    if incoming.is_empty() {
        return Err(MemoryError::Empty);
    }
    let existing = normalize_fragment(raw_existing);
    let mut seen: HashSet<String> = existing
        .lines()
        .map(canonical_line)
        .filter(|line| !line.is_empty())
        .collect();

    let mut kept: Vec<&str> = Vec::new();
    let mut added_lines = 0;
    let mut skipped_duplicates = 0;
    for line in incoming.lines() {
        let key = canonical_line(line);
        if key.is_empty() {
            if kept.last().is_some_and(|last| !last.is_empty()) {
                kept.push("");
            }
            continue;
        }
        if seen.insert(key) {
            kept.push(line);
            added_lines += 1;
        } else {
            skipped_duplicates += 1;
        }
    }
    while kept.last().is_some_and(|last| last.is_empty()) {
        kept.pop();
    }

    if added_lines == 0 {
        return Ok(MemoryOutcome {
            content: raw_existing.to_owned(),
            changed: false,
            added_lines: 0,
            skipped_duplicates,
        });
    }

    let combined = if existing.is_empty() {
        kept.join("\n")
    } else {
        format!("{existing}\n{}", kept.join("\n"))
    };
    let content = normalize_document(&combined);
    require_within_limit(&content)?;
    Ok(MemoryOutcome {
        changed: content != raw_existing,
        content,
        added_lines,
        skipped_duplicates,
    })
}

fn replace_memory(
    raw_existing: &str,
    text: &str,
    target: Option<&str>,
) -> Result<MemoryOutcome, MemoryError> {
    let replacement = normalize_fragment(text);
    if replacement.is_empty() {
        return Err(MemoryError::Empty);
    }
    let content = match target {
        Some(raw_target) => {
            let needle = normalize_fragment(raw_target);
            if needle.is_empty() {
                return Err(MemoryError::TargetRequired);
            }
            let base = normalize_fragment(raw_existing);
            let (start, end) = unique_match(&base, &needle)?;
            let mut updated =
                String::with_capacity(base.len() - (end - start) + replacement.len() + 1);
            updated.push_str(&base[..start]);
            updated.push_str(&replacement);
            updated.push_str(&base[end..]);
            normalize_document(&updated)
        }
        None => normalize_document(&replacement),
    };
    require_within_limit(&content)?;
    let added_lines = content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();
    Ok(MemoryOutcome {
        changed: content != raw_existing,
        content,
        added_lines,
        skipped_duplicates: 0,
    })
}

fn remove_memory(raw_existing: &str, target: Option<&str>) -> Result<MemoryOutcome, MemoryError> {
    let raw_target = target.ok_or(MemoryError::TargetRequired)?;
    let needle = normalize_fragment(raw_target);
    if needle.is_empty() {
        return Err(MemoryError::TargetRequired);
    }
    let base = normalize_fragment(raw_existing);
    let (start, mut end) = unique_match(&base, &needle)?;
    let starts_line = start == 0 || base.as_bytes()[start - 1] == b'\n';
    if starts_line && end < base.len() && base.as_bytes()[end] == b'\n' {
        end += 1;
    }
    let mut updated = String::with_capacity(base.len());
    updated.push_str(&base[..start]);
    updated.push_str(&base[end..]);
    let content = normalize_document(&updated);
    Ok(MemoryOutcome {
        changed: content != raw_existing,
        content,
        added_lines: 0,
        skipped_duplicates: 0,
    })
}

/// Returns an excerpt that fits within both `budget.max_lines` and `budget.max_bytes`, keeping
/// roughly the first 40% (structure/headings) and last 60% (newest facts) when truncated.
pub fn excerpt_memory(raw: &str, budget: MemoryBudget) -> MemoryExcerpt {
    let normalized = normalize_fragment(raw);
    if normalized.is_empty() {
        return MemoryExcerpt {
            text: String::new(),
            total_lines: 0,
            total_bytes: 0,
            omitted_lines: 0,
            truncated: false,
        };
    }

    let lines: Vec<&str> = normalized.lines().collect();
    let total_lines = lines.len();
    let total_bytes = normalized.len();

    if total_lines <= budget.max_lines && total_bytes <= budget.max_bytes {
        return MemoryExcerpt {
            text: normalized,
            total_lines,
            total_bytes,
            omitted_lines: 0,
            truncated: false,
        };
    }

    if budget.max_lines == 0 || budget.max_bytes == 0 {
        return MemoryExcerpt {
            text: String::new(),
            total_lines,
            total_bytes,
            omitted_lines: total_lines,
            truncated: true,
        };
    }

    let reserve = omission_marker(total_lines).len() + 2;
    if budget.max_bytes <= reserve + 8 {
        let clipped = truncate_utf8(&normalized, budget.max_bytes);
        let kept_lines = clipped.lines().count();
        return MemoryExcerpt {
            text: clipped,
            total_lines,
            total_bytes,
            omitted_lines: total_lines.saturating_sub(kept_lines),
            truncated: true,
        };
    }

    let usable_bytes = budget.max_bytes - reserve;
    let head_line_cap = if budget.max_lines >= 2 {
        ((budget.max_lines * 2) / 5).max(1)
    } else {
        0
    };
    let tail_line_cap = budget.max_lines - head_line_cap;
    let head_byte_cap = if head_line_cap > 0 {
        (usable_bytes * 2) / 5
    } else {
        0
    };
    let tail_byte_cap = usable_bytes - head_byte_cap;

    let mut head_count = 0;
    let mut head_bytes = 0;
    while head_count < head_line_cap && head_count < total_lines {
        let cost = line_cost(lines[head_count], head_count > 0);
        if head_bytes + cost > head_byte_cap {
            break;
        }
        head_bytes += cost;
        head_count += 1;
    }

    let mut tail_count = 0;
    let mut tail_bytes = 0;
    while tail_count < tail_line_cap && head_count + tail_count < total_lines {
        let index = total_lines - 1 - tail_count;
        let cost = line_cost(lines[index], tail_count > 0);
        if tail_bytes + cost > tail_byte_cap {
            break;
        }
        tail_bytes += cost;
        tail_count += 1;
    }

    // Reclaim unused byte/line slack, favoring recent tail lines first, then head lines.
    while head_count + tail_count < budget.max_lines && head_count + tail_count < total_lines {
        let index = total_lines - 1 - tail_count;
        let cost = line_cost(lines[index], tail_count > 0);
        if head_bytes + tail_bytes + cost > usable_bytes {
            break;
        }
        tail_bytes += cost;
        tail_count += 1;
    }
    while head_count + tail_count < budget.max_lines && head_count + tail_count < total_lines {
        let cost = line_cost(lines[head_count], head_count > 0);
        if head_bytes + tail_bytes + cost > usable_bytes {
            break;
        }
        head_bytes += cost;
        head_count += 1;
    }

    let mut head_part: Vec<String> = lines[..head_count]
        .iter()
        .map(|line| (*line).to_owned())
        .collect();
    let mut tail_part: Vec<String> = lines[total_lines - tail_count..]
        .iter()
        .map(|line| (*line).to_owned())
        .collect();

    // If a single long line blocked head or tail completely, include a UTF-8-safe slice of it.
    if head_part.is_empty() && tail_part.is_empty() {
        if head_line_cap > 0 && head_byte_cap >= 4 {
            head_part.push(truncate_utf8_ellipsis(lines[0], head_byte_cap));
            head_count = 1;
        }
        if total_lines > head_count && tail_byte_cap >= 4 {
            tail_part.push(truncate_utf8_ellipsis(
                lines[total_lines - 1],
                tail_byte_cap,
            ));
            tail_count = 1;
        } else if head_part.is_empty() {
            tail_part.push(truncate_utf8_ellipsis(lines[total_lines - 1], usable_bytes));
            tail_count = 1;
        }
    } else if head_part.is_empty() && head_line_cap > 0 && head_count + tail_count < total_lines {
        let remaining = usable_bytes.saturating_sub(tail_bytes);
        if remaining >= 8 {
            head_part.push(truncate_utf8_ellipsis(
                lines[0],
                remaining.min(head_byte_cap),
            ));
            head_count = 1;
        }
    } else if tail_part.is_empty() && tail_line_cap > 0 && head_count + tail_count < total_lines {
        let remaining = usable_bytes.saturating_sub(head_bytes);
        if remaining >= 8 {
            tail_part.push(truncate_utf8_ellipsis(
                lines[total_lines - 1],
                remaining.min(tail_byte_cap),
            ));
            tail_count = 1;
        }
    }

    let omitted_lines = total_lines.saturating_sub(head_count + tail_count);
    let mut parts = Vec::new();
    if !head_part.is_empty() {
        parts.push(head_part.join("\n"));
    }
    if omitted_lines > 0 {
        parts.push(omission_marker(omitted_lines));
    }
    if !tail_part.is_empty() {
        parts.push(tail_part.join("\n"));
    }
    let text = parts.join("\n");

    MemoryExcerpt {
        text,
        total_lines,
        total_bytes,
        omitted_lines,
        truncated: true,
    }
}

fn require_within_limit(content: &str) -> Result<(), MemoryError> {
    if content.len() > MAX_MEMORY_BYTES {
        return Err(MemoryError::TooLarge {
            bytes: content.len(),
            limit: MAX_MEMORY_BYTES,
        });
    }
    Ok(())
}

fn unique_match(haystack: &str, needle: &str) -> Result<(usize, usize), MemoryError> {
    let mut matches = haystack.match_indices(needle);
    let Some((start, matched)) = matches.next() else {
        return Err(MemoryError::TargetNotFound);
    };
    if matches.next().is_some() {
        return Err(MemoryError::AmbiguousTarget);
    }
    Ok((start, start + matched.len()))
}

fn normalize_fragment(raw: &str) -> String {
    let unified = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut blank_run = 0_usize;
    for line in unified.lines() {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            if !out.is_empty() && blank_run == 0 {
                out.push("");
                blank_run = 1;
            }
        } else {
            out.push(trimmed);
            blank_run = 0;
        }
    }
    while out.last().is_some_and(|line| line.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

fn normalize_document(raw: &str) -> String {
    let body = normalize_fragment(raw);
    if body.is_empty() {
        String::new()
    } else {
        format!("{body}\n")
    }
}

fn canonical_line(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn line_cost(line: &str, has_previous: bool) -> usize {
    line.len() + usize::from(has_previous)
}

fn omission_marker(omitted: usize) -> String {
    format!("... ({omitted} lines omitted) ...")
}

fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let end = text.floor_char_boundary(max_bytes);
    text[..end].to_owned()
}

fn truncate_utf8_ellipsis(text: &str, max_bytes: usize) -> String {
    const ELLIPSIS: &str = "…";
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    if max_bytes <= ELLIPSIS.len() {
        return truncate_utf8(text, max_bytes);
    }
    let end = text.floor_char_boundary(max_bytes - ELLIPSIS.len());
    format!("{}{ELLIPSIS}", &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_normalizes_whitespace_and_deduplicates_lines() {
        let first = apply_memory_edit(
            None,
            MemoryEdit::Append,
            "\r\n- Build with   `cargo test`  \r\n\r\n\r\n- Use SQLite WAL.\n",
            None,
        )
        .unwrap();
        assert!(first.changed);
        assert_eq!(first.added_lines, 2);
        assert_eq!(first.skipped_duplicates, 0);
        assert_eq!(
            first.content,
            "- Build with   `cargo test`\n\n- Use SQLite WAL.\n"
        );

        let second = apply_memory_edit(
            Some(&first.content),
            MemoryEdit::Append,
            "-  Build with `cargo test`\n- Never push to main.\n- Never push to main.\n",
            None,
        )
        .unwrap();
        assert!(second.changed);
        assert_eq!(second.added_lines, 1);
        assert_eq!(second.skipped_duplicates, 2);
        assert_eq!(
            second.content,
            "- Build with   `cargo test`\n\n- Use SQLite WAL.\n- Never push to main.\n"
        );

        let third = apply_memory_edit(
            Some(&second.content),
            MemoryEdit::Append,
            "- Use SQLite WAL.",
            None,
        )
        .unwrap();
        assert!(!third.changed);
        assert_eq!(third.added_lines, 0);
        assert_eq!(third.skipped_duplicates, 1);
        assert_eq!(third.content, second.content);
    }

    #[test]
    fn targeted_replace_and_remove_require_exact_unique_match() {
        let existing = "- Build with make\n- Test with cargo\n- Build with make\n";
        assert_eq!(
            apply_memory_edit(
                Some(existing),
                MemoryEdit::Replace,
                "- Build with just",
                Some("- Build with make"),
            ),
            Err(MemoryError::AmbiguousTarget)
        );
        assert_eq!(
            apply_memory_edit(
                Some(existing),
                MemoryEdit::Replace,
                "- Build with just",
                Some("- Missing line"),
            ),
            Err(MemoryError::TargetNotFound)
        );
        assert_eq!(
            apply_memory_edit(Some(existing), MemoryEdit::Remove, "", None),
            Err(MemoryError::TargetRequired)
        );
        assert_eq!(
            apply_memory_edit(Some(existing), MemoryEdit::Remove, "", Some("   ")),
            Err(MemoryError::TargetRequired)
        );

        let replaced = apply_memory_edit(
            Some(existing),
            MemoryEdit::Replace,
            "- Test with scripts/check",
            Some("- Test with cargo"),
        )
        .unwrap();
        assert!(replaced.changed);
        assert_eq!(
            replaced.content,
            "- Build with make\n- Test with scripts/check\n- Build with make\n"
        );

        let removed = apply_memory_edit(
            Some(&replaced.content),
            MemoryEdit::Remove,
            "",
            Some("- Test with scripts/check"),
        )
        .unwrap();
        assert!(removed.changed);
        assert_eq!(removed.content, "- Build with make\n- Build with make\n");

        let cleared = apply_memory_edit(
            Some("- Sole fact\n"),
            MemoryEdit::Remove,
            "",
            Some("- Sole fact"),
        )
        .unwrap();
        assert!(cleared.changed);
        assert_eq!(cleared.content, "");
    }

    #[test]
    fn whole_replace_and_empty_checks_and_size_limit_are_enforced() {
        assert_eq!(
            apply_memory_edit(None, MemoryEdit::Append, " \n\t ", None),
            Err(MemoryError::Empty)
        );
        assert_eq!(
            apply_memory_edit(Some("old\n"), MemoryEdit::Replace, "  ", None),
            Err(MemoryError::Empty)
        );

        let whole =
            apply_memory_edit(Some("old\n"), MemoryEdit::Replace, "# Fresh\n- Fact", None).unwrap();
        assert!(whole.changed);
        assert_eq!(whole.content, "# Fresh\n- Fact\n");

        let huge = "x".repeat(MAX_MEMORY_BYTES + 1);
        let err = apply_memory_edit(None, MemoryEdit::Append, &huge, None).unwrap_err();
        assert!(matches!(
            err,
            MemoryError::TooLarge {
                limit: MAX_MEMORY_BYTES,
                ..
            }
        ));
    }

    #[test]
    fn excerpt_keeps_head_and_tail_within_line_and_byte_budgets_utf8_safely() {
        let lines: Vec<String> = (1..=100)
            .map(|n| format!("- 第{n}条记录：系统模块说明"))
            .collect();
        let raw = lines.join("\n");

        let full = excerpt_memory(&raw, MemoryBudget::PROJECT);
        assert!(!full.truncated);
        assert_eq!(full.total_lines, 100);
        assert_eq!(full.omitted_lines, 0);

        let by_lines = excerpt_memory(
            &raw,
            MemoryBudget {
                max_lines: 20,
                max_bytes: 16 * 1024,
            },
        );
        assert!(by_lines.truncated);
        assert_eq!(by_lines.total_lines, 100);
        assert_eq!(by_lines.omitted_lines, 80);
        // 40% head = 8 lines, 60% tail = 12 lines.
        assert!(by_lines.text.contains("第1条记录"));
        assert!(by_lines.text.contains("第8条记录"));
        assert!(!by_lines.text.contains("第9条记录"));
        assert!(!by_lines.text.contains("第88条记录"));
        assert!(by_lines.text.contains("第89条记录"));
        assert!(by_lines.text.contains("第100条记录"));
        assert!(by_lines.text.contains("80 lines omitted"));

        let by_bytes = excerpt_memory(
            &raw,
            MemoryBudget {
                max_lines: 120,
                max_bytes: 512,
            },
        );
        assert!(by_bytes.truncated);
        assert!(
            by_bytes.text.len() <= 512,
            "exceeded byte budget: {}",
            by_bytes.text.len()
        );
        assert!(by_bytes.text.contains("第1条记录"), "{}", by_bytes.text);
        assert!(by_bytes.text.contains("第100条记录"), "{}", by_bytes.text);

        // Single huge multi-byte line never panics and stays inside byte budget.
        let giant = format!("{}\n{}", "中".repeat(500), "文".repeat(500));
        let clipped = excerpt_memory(
            &giant,
            MemoryBudget {
                max_lines: 10,
                max_bytes: 120,
            },
        );
        assert!(clipped.truncated);
        assert!(clipped.text.len() <= 120, "{}", clipped.text.len());
    }
}
