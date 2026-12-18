use std::path::Path;

use anyhow::Result;
use walkdir::WalkDir;

use kb_eval_verifier::{DocKind, LoadedDocument, load_vault_document, normalize_rel_path};

/// One indexed chunk from a vault document with exact 1-indexed line spans.
#[derive(Debug, Clone)]
pub struct Chunk {
    pub rel_path: String,
    pub heading_breadcrumb: String,
    pub start_line: u32,
    pub end_line: u32,
    pub text: String,
    pub source_blake3: String,
}

impl Chunk {
    /// Render chunk with explicit 1-indexed line numbers so LLMs can cite exact spans fairly.
    #[must_use]
    pub fn render_for_prompt(&self) -> String {
        let mut out = String::new();
        if self.heading_breadcrumb.is_empty() {
            out.push_str(&format!(
                "=== SOURCE: {} (lines {}-{}, blake3:{}) ===\n",
                self.rel_path,
                self.start_line,
                self.end_line,
                &self.source_blake3[..12.min(self.source_blake3.len())]
            ));
        } else {
            out.push_str(&format!(
                "=== SOURCE: {} | {} (lines {}-{}, blake3:{}) ===\n",
                self.rel_path,
                self.heading_breadcrumb,
                self.start_line,
                self.end_line,
                &self.source_blake3[..12.min(self.source_blake3.len())]
            ));
        }
        for (offset, line) in self.text.lines().enumerate() {
            let line_no = self.start_line + u32::try_from(offset).unwrap_or(0);
            out.push_str(&format!("L{line_no}: {line}\n"));
        }
        out
    }

    #[must_use]
    pub fn approx_persisted_bytes(&self) -> u64 {
        (self.rel_path.len() + self.heading_breadcrumb.len() + self.text.len() + self.source_blake3.len() + 32) as u64
    }
}

/// Walk `vault_root` deterministically (sorted by relative path) and load `.md`, `.pdf`, `.docx`.
pub fn load_vault_documents(vault_root: &Path) -> Result<Vec<LoadedDocument>> {
    let mut rel_paths = Vec::new();
    for entry in WalkDir::new(vault_root).into_iter().filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(vault_root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if is_ignored_vault_path(&rel_str) {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if matches!(ext.as_str(), "md" | "markdown" | "pdf" | "docx")
            && let Ok(norm) = normalize_rel_path(&rel_str)
        {
            rel_paths.push(norm);
        }
    }
    rel_paths.sort();

    let mut docs = Vec::with_capacity(rel_paths.len());
    for rel in rel_paths {
        if let Ok(doc) = load_vault_document(vault_root, &rel) {
            docs.push(doc);
        }
    }
    Ok(docs)
}

pub(crate) fn is_ignored_vault_path(rel_path: &str) -> bool {
    rel_path
        .split('/')
        .any(|seg| seg.starts_with('.') || seg == "_staging" || seg == "node_modules" || seg == "target")
}

/// Fixed-size character window chunker (with line tracking) for the `bm25-fixed` floor baseline.
#[must_use]
pub fn chunk_fixed_window(docs: &[LoadedDocument], target_chars: usize, overlap_chars: usize) -> Vec<Chunk> {
    let mut chunks = Vec::new();

    for doc in docs {
        if !doc.extractable || doc.lines.is_empty() {
            continue;
        }
        let mut i = 0usize;
        while i < doc.lines.len() {
            let start_idx = i;
            let mut chars = 0usize;
            let mut end_idx = i;
            while end_idx < doc.lines.len() {
                let line_len = doc.lines[end_idx].len() + 1;
                if end_idx > start_idx && chars + line_len > target_chars {
                    break;
                }
                chars += line_len;
                end_idx += 1;
            }
            let text = doc.lines[start_idx..end_idx].join("\n");
            if !text.trim().is_empty() {
                chunks.push(Chunk {
                    rel_path: doc.rel_path.clone(),
                    heading_breadcrumb: String::new(),
                    start_line: u32::try_from(start_idx + 1).unwrap_or(1),
                    end_line: u32::try_from(end_idx).unwrap_or(1),
                    text,
                    source_blake3: doc.blake3_hex.clone(),
                });
            }
            if end_idx >= doc.lines.len() {
                break;
            }
            // Step back by overlap_chars (at least 1 line forward progress guaranteed).
            let mut back_chars = 0usize;
            let mut next_start = end_idx;
            while next_start > start_idx + 1 {
                let prev_len = doc.lines[next_start - 1].len() + 1;
                if back_chars + prev_len > overlap_chars {
                    break;
                }
                back_chars += prev_len;
                next_start -= 1;
            }
            i = next_start.max(start_idx + 1);
        }
    }
    chunks
}

/// Heading-aware Markdown & page/section-aware PDF/DOCX chunker for the `hybrid-open` baseline.
///
/// Preserves YAML frontmatter headers, tracks `#`/`##`/`###` heading breadcrumbs, avoids splitting
/// Markdown tables mid-row when possible, and maintains exact 1-indexed line ranges.
#[must_use]
pub fn chunk_heading_aware(
    docs: &[LoadedDocument],
    target_chars: usize,
    max_lines: usize,
    overlap_lines: usize,
) -> Vec<Chunk> {
    let mut chunks = Vec::new();

    for doc in docs {
        if !doc.extractable || doc.lines.is_empty() {
            continue;
        }
        let mut h1 = String::new();
        let mut h2 = String::new();
        let mut h3 = String::new();

        // Split document into heading/page sections first.
        let mut sections: Vec<(String, usize, usize)> = Vec::new();
        let mut sec_start = 0usize;
        let mut sec_heading = String::new();

        for (idx, line) in doc.lines.iter().enumerate() {
            let trimmed = line.trim();
            let is_heading = doc.kind == DocKind::Markdown
                && (trimmed.starts_with("# ") || trimmed.starts_with("## ") || trimmed.starts_with("### "));
            let is_page = doc.kind == DocKind::Pdf && trimmed.starts_with("--- Page ");

            if is_heading || is_page {
                if idx > sec_start {
                    sections.push((sec_heading.clone(), sec_start, idx));
                }
                if is_page {
                    sec_heading = trimmed.trim_matches('-').trim().to_owned();
                } else if let Some(rest) = trimmed.strip_prefix("# ") {
                    h1 = rest.trim().to_owned();
                    h2.clear();
                    h3.clear();
                    sec_heading = h1.clone();
                } else if let Some(rest) = trimmed.strip_prefix("## ") {
                    h2 = rest.trim().to_owned();
                    h3.clear();
                    sec_heading = join_breadcrumb(&[&h1, &h2]);
                } else if let Some(rest) = trimmed.strip_prefix("### ") {
                    h3 = rest.trim().to_owned();
                    sec_heading = join_breadcrumb(&[&h1, &h2, &h3]);
                }
                sec_start = idx;
            }
        }
        if sec_start < doc.lines.len() {
            sections.push((sec_heading, sec_start, doc.lines.len()));
        }

        for (heading, start, end) in sections {
            let mut i = start;
            while i < end {
                let chunk_start = i;
                let mut chars = 0usize;
                let mut j = i;
                while j < end {
                    let line = &doc.lines[j];
                    let line_len = line.len() + 1;
                    let is_table_row = line.trim().starts_with('|');
                    let over_chars = chars + line_len > target_chars;
                    let over_lines = (j - chunk_start) >= max_lines;
                    // Allow slight overflow to keep small Markdown table rows contiguous.
                    if j > chunk_start && (over_lines || (over_chars && (!is_table_row || chars > target_chars + 400)))
                    {
                        break;
                    }
                    chars += line_len;
                    j += 1;
                }
                let text = doc.lines[chunk_start..j].join("\n");
                if !text.trim().is_empty() {
                    chunks.push(Chunk {
                        rel_path: doc.rel_path.clone(),
                        heading_breadcrumb: heading.clone(),
                        start_line: u32::try_from(chunk_start + 1).unwrap_or(1),
                        end_line: u32::try_from(j).unwrap_or(1),
                        text,
                        source_blake3: doc.blake3_hex.clone(),
                    });
                }
                if j >= end {
                    break;
                }
                i = j.saturating_sub(overlap_lines).max(chunk_start + 1);
            }
        }
    }

    chunks
}

fn join_breadcrumb(parts: &[&str]) -> String {
    parts
        .iter()
        .copied()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" > ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn heading_aware_chunker_tracks_breadcrumbs_and_lines() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("adr.md"),
            "# ADR-014\n\n## Decision\nUse Postgres 17.\n\n## Consequences\nZero retention.\n",
        )
        .unwrap();
        let docs = load_vault_documents(dir.path()).unwrap();
        let chunks = chunk_heading_aware(&docs, 950, 24, 2);
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().any(|c| c.heading_breadcrumb == "ADR-014 > Decision"));
        assert!(
            chunks
                .iter()
                .any(|c| c.start_line == 3 && c.text.contains("Use Postgres 17."))
        );
    }
}
