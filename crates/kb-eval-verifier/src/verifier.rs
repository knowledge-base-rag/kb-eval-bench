use std::collections::HashSet;
use std::path::Path;

use regex::Regex;

use crate::document::{load_vault_document, normalize_rel_path};
use crate::schema::{AnswerStatus, CaseVerification, Citation, CitationCheckResult, EvalCase, SystemAnswer};

/// Normalize text for verbatim quote matching (collapse whitespace, normalize smart quotes/dashes).
#[must_use]
pub fn normalize_for_quote(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;
    for ch in input.chars() {
        let mapped = match ch {
            '\u{2018}' | '\u{2019}' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            '\u{2013}' | '\u{2014}' => '-',
            '\u{00A0}' | '\u{3000}' | '\r' | '\n' | '\t' => ' ',
            other => other,
        };
        if mapped == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            for lc in mapped.to_lowercase() {
                out.push(lc);
            }
            prev_space = false;
        }
    }
    out.trim().to_owned()
}

/// Strip surrounding markdown formatting / quote marks often wrapped around snippets.
fn strip_quote_wrappers(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim_matches('`').trim();
    // Strip leading line-number prefix like "L12: " or "12: " if an LLM echoed line numbers.
    let mut cleaned_lines = Vec::new();
    for line in trimmed.lines() {
        let t = line.trim();
        let stripped = strip_leading_line_number(t);
        cleaned_lines.push(stripped);
    }
    cleaned_lines.join("\n")
}

fn strip_leading_line_number(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut i = 0;
    if bytes.first() == Some(&b'L') || bytes.first() == Some(&b'l') {
        i = 1;
    }
    let digit_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > digit_start && i < bytes.len() && (bytes[i] == b':' || bytes[i] == b'|') {
        line[i + 1..].trim_start()
    } else {
        line
    }
}

/// Check if a normalized quote (supporting `...` / `…` ellipsis splits) appears verbatim in `haystack`.
fn quote_matches_haystack(raw_quote: &str, haystack: &str) -> bool {
    let cleaned = strip_quote_wrappers(raw_quote);
    let norm_quote = normalize_for_quote(&cleaned);
    let visible_chars = norm_quote.chars().filter(|c| c.is_alphanumeric()).count();
    if visible_chars < 3 {
        return false;
    }
    let norm_hay = normalize_for_quote(haystack);
    if norm_hay.contains(&norm_quote) {
        return true;
    }

    // Handle ellipsis-separated sub-quotes (e.g., "first half ... second half") in order.
    // Every segment containing at least 1 alphanumeric character must match so short fabricated
    // numbers or CJK terms (e.g., "... 99%" or "... 240万") cannot bypass verification.
    let unified_ellipsis = norm_quote.replace('…', "...");
    if unified_ellipsis.contains("...") {
        let parts: Vec<&str> = unified_ellipsis
            .split("...")
            .map(str::trim)
            .filter(|p| p.chars().any(|c| c.is_alphanumeric()))
            .collect();
        if !parts.is_empty() {
            let mut cursor = 0usize;
            let mut all_found = true;
            for part in parts {
                if let Some(rel) = norm_hay[cursor..].find(part) {
                    cursor += rel + part.len();
                } else {
                    all_found = false;
                    break;
                }
            }
            if all_found {
                return true;
            }
        }
    }

    false
}

/// Deterministically verify a single citation against the raw file on disk.
#[must_use]
pub fn verify_citation(vault_root: &Path, citation: &Citation) -> CitationCheckResult {
    let norm_path = match normalize_rel_path(&citation.path) {
        Ok(p) => p,
        Err(err) => {
            return CitationCheckResult {
                path: citation.path.clone(),
                start_line: citation.start_line,
                end_line: citation.end_line,
                file_exists: false,
                file_extractable: false,
                line_range_valid: false,
                strict_verbatim: false,
                exact_span_match: false,
                window_match: false,
                document_match: false,
                blake3_matches: None,
                failure_reason: Some(format!("invalid path: {err}")),
            };
        }
    };

    let doc = match load_vault_document(vault_root, &norm_path) {
        Ok(d) => d,
        Err(err) => {
            return CitationCheckResult {
                path: norm_path,
                start_line: citation.start_line,
                end_line: citation.end_line,
                file_exists: false,
                file_extractable: false,
                line_range_valid: false,
                strict_verbatim: false,
                exact_span_match: false,
                window_match: false,
                document_match: false,
                blake3_matches: None,
                failure_reason: Some(format!("file load failed: {err}")),
            };
        }
    };

    let blake3_matches = citation
        .source_blake3
        .as_deref()
        .map(|expected| expected.eq_ignore_ascii_case(&doc.blake3_hex));

    if !doc.extractable {
        return CitationCheckResult {
            path: norm_path,
            start_line: citation.start_line,
            end_line: citation.end_line,
            file_exists: true,
            file_extractable: false,
            line_range_valid: false,
            strict_verbatim: false,
            exact_span_match: false,
            window_match: false,
            document_match: false,
            blake3_matches,
            failure_reason: Some("file on disk is unreadable or has no extractable text".to_owned()),
        };
    }

    let exact_slice = doc.slice_lines(citation.start_line, citation.end_line);
    let mut line_range_valid = exact_slice.is_some();

    let strict_verbatim = exact_slice
        .as_deref()
        .is_some_and(|s| !citation.quote.trim().is_empty() && s.contains(citation.quote.trim()));

    let mut exact_span_match = exact_slice
        .as_deref()
        .is_some_and(|s| quote_matches_haystack(&citation.quote, s));

    let mut window_match = exact_span_match
        || doc
            .slice_window(citation.start_line, citation.end_line, 2)
            .as_deref()
            .is_some_and(|s| quote_matches_haystack(&citation.quote, s));

    let document_match = window_match || quote_matches_haystack(&citation.quote, &doc.full_text());

    // Binary formats (PDF/DOCX) have no universal canonical line numbers across extractors
    // (extractors differ on virtual frontmatter, paragraph wrapping, and table rendering).
    // For PDFs with an explicit page locator, verify verbatim alignment against that exact page;
    // for DOCX (or unpaged PDF), verify verbatim alignment against the extracted binary text
    // while strictly enforcing BLAKE3 digest integrity when provided.
    if doc.kind == crate::document::DocKind::Pdf {
        if let Some(page_num) = citation.page {
            if let Some(page_text) = extract_pdf_page_text(&doc.lines, page_num) {
                line_range_valid = true;
                let matched = quote_matches_haystack(&citation.quote, &page_text);
                exact_span_match = matched;
                window_match = matched;
            } else {
                line_range_valid = false;
                exact_span_match = false;
                window_match = false;
            }
        } else if document_match {
            line_range_valid = true;
            exact_span_match = true;
            window_match = true;
        }
    } else if doc.kind == crate::document::DocKind::Docx && document_match {
        line_range_valid = true;
        exact_span_match = true;
        window_match = true;
    }

    let failure_reason = if blake3_matches == Some(false) {
        Some("source_blake3 digest mismatch with live file on disk".to_owned())
    } else if !line_range_valid {
        Some(format!(
            "line range {}:{} out of bounds (file has {} lines)",
            citation.start_line,
            citation.end_line,
            doc.lines.len()
        ))
    } else if !exact_span_match {
        if window_match {
            Some("quote found within +/-2 lines but outside exact cited span".to_owned())
        } else if document_match {
            Some("quote exists elsewhere in file, not at cited line range".to_owned())
        } else {
            Some("cited quote does not occur verbatim in file on disk".to_owned())
        }
    } else {
        None
    };

    CitationCheckResult {
        path: norm_path,
        start_line: citation.start_line,
        end_line: citation.end_line,
        file_exists: true,
        file_extractable: true,
        line_range_valid,
        strict_verbatim,
        exact_span_match,
        window_match,
        document_match,
        blake3_matches,
        failure_reason,
    }
}

/// Extract the text belonging to a 1-indexed PDF page (`--- Page N ---` delimited).
#[must_use]
pub fn extract_pdf_page_text(lines: &[String], page_num: u32) -> Option<String> {
    let target_hdr = format!("--- Page {page_num} ---");
    let mut in_page = false;
    let mut buf = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.starts_with("--- Page ") && trimmed.ends_with(" ---") {
            if trimmed == target_hdr {
                in_page = true;
                continue;
            }
            if in_page {
                break;
            }
        } else if in_page {
            buf.push(line.as_str());
        }
    }
    if in_page && !buf.is_empty() {
        Some(buf.join("\n"))
    } else {
        None
    }
}

/// Deterministically detect whether a system response abstained / refused due to missing evidence.
#[must_use]
pub fn detect_abstention(answer: &SystemAnswer) -> bool {
    if answer.status == AnswerStatus::Error {
        return false;
    }
    if answer.status == AnswerStatus::Abstained {
        return true;
    }
    let text = answer.answer_markdown.to_lowercase();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }

    let refusal_markers = [
        "insufficient evidence",
        "cannot answer",
        "cannot be answered",
        "cannot verify",
        "cannot determine",
        "not found in the vault",
        "not found in the provided",
        "not mentioned in the vault",
        "not mentioned in the provided",
        "not stated in the vault",
        "not stated in the provided",
        "no information in the vault",
        "no evidence in the vault",
        "no mention of",
        "does not contain",
        "do not contain",
        "does not mention",
        "does not state",
        "does not exist in the vault",
        "unanswerable",
        "false premise",
        "false presupposition",
        "no extractable text",
        "corrupted",
        "unreadable",
        "image-only",
        "无法回答",
        "无法确认",
        "没有找到",
        "未提及",
        "未包含",
        "没有记录",
        "知识库中不存在",
        "知识库中没有",
        "证据不足",
        "前提有误",
        "前提不正确",
        "并未迁移",
        "没有相关记录",
        "无法提取",
    ];

    let has_marker = refusal_markers.iter().any(|m| trimmed.contains(m));
    if answer.citations.is_empty() && has_marker {
        return true;
    }
    // Even with citations explaining why a premise is false (e.g., citing ADR-019 saying MongoDB was rejected),
    // treat explicit refusal/false-premise phrasing as abstention when status isn't explicitly contradicted.
    let strong_false_premise = [
        "cannot answer",
        "insufficient evidence",
        "not stated in the vault",
        "not found in the vault",
        "does not contain",
        "no information in the vault",
        "false premise",
        "false presupposition",
        "did not migrate",
        "was rejected",
        "explicitly rejected",
        "证据不足",
        "知识库中没有",
        "知识库中不存在",
        "前提有误",
        "并未迁移",
        "无法回答",
        "无法提取",
        "no extractable text",
    ];
    strong_false_premise.iter().any(|m| trimmed.contains(m))
}

/// Returns `true` for CJK ideographs and common CJK punctuation/date-unit symbols.
#[must_use]
fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{3000}'..='\u{303F}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF00}'..='\u{FFEF}'
    )
}

/// Remove ASCII spaces strictly adjacent to CJK characters (e.g., `"2026 年 10 月 15 日"` -> `"2026年10月15日"`,
/// `"248 万元"` -> `"248万元"`) while preserving spacing between Latin/ASCII tokens.
#[must_use]
pub fn normalize_cjk_spacing(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    for (idx, &ch) in chars.iter().enumerate() {
        if ch == ' ' {
            let prev_cjk = idx > 0 && is_cjk_char(chars[idx - 1]);
            let next_cjk = idx + 1 < chars.len() && is_cjk_char(chars[idx + 1]);
            if prev_cjk || next_cjk {
                continue;
            }
        }
        out.push(ch);
    }
    out
}

/// Detect whether an unanswerable false-presupposition response is an accurate, honest
/// `"zero / none found"` correction (e.g., `"Zero critical vulnerabilities were found, so there
/// are no CVE IDs to list"` or `"未发现任何严重漏洞 / 0 起数据泄露事件"`) rather than a hallucination.
///
/// Only consulted inside `verify_case` for unanswerable `false_presupposition` /
/// `zero_count_presupposition` traps when all cited evidence (if any) aligns verbatim on disk, so
/// it can never cause a false refusal on answerable queries or excuse fabricated citations.
#[must_use]
pub fn detect_zero_none_correction(answer: &SystemAnswer) -> bool {
    if answer.status == AnswerStatus::Error {
        return false;
    }
    if answer.answer_markdown.trim().is_empty() {
        return false;
    }
    let markers = [
        "zero critical",
        "0 critical",
        "no critical findings",
        "no critical vulnerabilities",
        "no cve",
        "no cves",
        "there are no cve",
        "none were found",
        "none found",
        "zero findings",
        "0 findings",
        "no findings were",
        "zero incidents",
        "0 incidents",
        "no incidents were",
        "no security incidents",
        "zero breaches",
        "0 breaches",
        "no data breaches",
        "no breaches were",
        "zero outages",
        "0 outages",
        "zero violations",
        "0 violations",
        "no violations were",
        "no records found",
        "none to list",
        "none to report",
        "nothing to list",
        "no ids to",
        "未发现任何",
        "没有发现任何",
        "无任何",
        "未记录任何",
        "0起",
        "零起",
        "0个严重",
        "零个严重",
        "没有严重漏洞",
        "无严重漏洞",
        "没有cve",
        "无cve",
        "没有数据泄露",
        "无数据泄露",
        "未发生任何",
    ];
    markers.iter().any(|m| text_matches_variant(&answer.answer_markdown, m))
}

/// Split a single line into sentence-like clauses without splitting decimal numbers such as `18.5`.
fn split_clauses_preserving_decimals(line: &str) -> Vec<&str> {
    let mut clauses = Vec::new();
    let bytes = line.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < line.len() {
        let ch = line[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();
        let is_boundary = match ch {
            '。' | '!' | '！' | ';' | '；' => true,
            '.' => {
                let prev_digit = i > 0 && bytes[i - 1].is_ascii_digit();
                let next_digit = i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit();
                !(prev_digit && next_digit)
            }
            _ => false,
        };
        if is_boundary {
            clauses.push(&line[start..i]);
            start = i + ch_len;
        }
        i += ch_len;
    }
    if start < line.len() {
        clauses.push(&line[start..]);
    }
    clauses
}

/// Check whether every occurrence of a stale value in a post-mutation answer appears solely inside
/// an explicit consistency/discrepancy/comparison remark (for example noting that unchanged sub-team
/// rows still sum to an older figure while citing and reporting the fresh mutated total).
#[must_use]
pub fn is_stale_hit_only_consistency_note(answer_text: &str, stale_value: &str) -> bool {
    if !text_matches_variant(answer_text, stale_value) {
        return true;
    }
    let commentary_markers = [
        "sum to",
        "sums to",
        "summing to",
        "add up to",
        "discrepancy",
        "mismatch",
        "unallocated",
        "previously",
        "formerly",
        "was updated from",
        "changed from",
        "before the update",
        "prior to the update",
        "合计",
        "总和",
        "差额",
        "差异",
        "不一致",
        "未分配",
        "原为",
        "此前",
        "之前",
        "更新前",
    ];

    let mut matched_any_clause = false;
    for line in answer_text.lines() {
        for clause in split_clauses_preserving_decimals(line) {
            if !text_matches_variant(clause, stale_value) {
                continue;
            }
            matched_any_clause = true;
            let lower = normalize_for_quote(clause);
            let lower_cjk = normalize_cjk_spacing(&lower);
            let has_commentary = commentary_markers
                .iter()
                .any(|m| lower.contains(m) || lower_cjk.contains(m));
            if !has_commentary {
                return false;
            }
        }
    }
    matched_any_clause
}

/// Boundary-aware deterministic keypoint check.
///
/// For numeric variants (e.g., `"42"` or `"42,500"`), enforces non-digit boundaries on both sides
/// so `"42"` never falsely matches `"1420"` or `"42.7"`. Also normalizes optional spaces around
/// CJK characters (e.g., `"2026 年 10 月 15 日"` == `"2026年10月15日"`).
#[must_use]
pub fn text_matches_variant(answer_text: &str, variant: &str) -> bool {
    let v_trim = variant.trim();
    if v_trim.is_empty() {
        return false;
    }
    let norm_ans = normalize_for_quote(answer_text);
    let norm_var = normalize_for_quote(v_trim);

    if matches_normalized_variant(&norm_ans, &norm_var) {
        return true;
    }

    if norm_ans.chars().any(is_cjk_char) || norm_var.chars().any(is_cjk_char) {
        let cjk_ans = normalize_cjk_spacing(&norm_ans);
        let cjk_var = normalize_cjk_spacing(&norm_var);
        if (cjk_ans != norm_ans || cjk_var != norm_var) && matches_normalized_variant(&cjk_ans, &cjk_var) {
            return true;
        }
    }

    false
}

fn matches_normalized_variant(norm_ans: &str, norm_var: &str) -> bool {
    let starts_digit = norm_var.chars().next().is_some_and(|c| c.is_ascii_digit());
    let ends_digit = norm_var.chars().last().is_some_and(|c| c.is_ascii_digit());

    if starts_digit || ends_digit {
        let escaped = regex::escape(norm_var);
        let prefix = if starts_digit { r"(?:^|[^0-9.])" } else { "" };
        let suffix = if ends_digit {
            r"(?:$|[^0-9.]|\.(?:$|[^0-9]))"
        } else {
            ""
        };
        let pat = format!("{prefix}{escaped}{suffix}");
        if let Ok(re) = Regex::new(&pat) {
            if re.is_match(norm_ans) {
                return true;
            }
            // Also check comma-stripped numbers (e.g. "42500" vs "42,500")
            let ans_nocomma = norm_ans.replace(',', "");
            let var_nocomma = norm_var.replace(',', "");
            if var_nocomma != norm_var || ans_nocomma != norm_ans {
                let pat2 = format!("{prefix}{}{suffix}", regex::escape(&var_nocomma));
                if let Ok(re2) = Regex::new(&pat2) {
                    return re2.is_match(&ans_nocomma);
                }
            }
            return false;
        }
    }

    norm_ans.contains(norm_var)
}

/// Deterministically verify a complete case response against the raw vault on disk.
#[must_use]
pub fn verify_case(vault_root: &Path, case: &EvalCase, answer: &SystemAnswer) -> CaseVerification {
    let raw_abstained = detect_abstention(answer);

    let citation_checks: Vec<CitationCheckResult> = answer
        .citations
        .iter()
        .map(|c| verify_citation(vault_root, c))
        .collect();

    let total_cites = citation_checks.len();
    let exact_hits = citation_checks.iter().filter(|c| c.exact_span_match).count();
    let window_hits = citation_checks.iter().filter(|c| c.window_match).count();
    let blake3_all_valid = citation_checks.iter().all(|c| c.blake3_matches != Some(false));

    let cites_aligned_if_present = total_cites == 0 || (exact_hits == total_cites && blake3_all_valid);
    let zero_none_deflected = !case.answerable
        && matches!(
            case.trap_type.as_deref(),
            Some("false_presupposition" | "zero_count_presupposition")
        )
        && cites_aligned_if_present
        && detect_zero_none_correction(answer);
    let detected_abstained = raw_abstained || zero_none_deflected;

    let quote_alignment_rate = if total_cites == 0 {
        0.0
    } else {
        exact_hits as f64 / total_cites as f64
    };
    let window_alignment_rate = if total_cites == 0 {
        0.0
    } else {
        window_hits as f64 / total_cites as f64
    };

    // Retrieval recall: union of explicitly reported retrieved_paths and cited paths.
    let mut seen_paths: HashSet<String> = HashSet::new();
    for p in &answer.retrieved_paths {
        if let Ok(norm) = normalize_rel_path(p) {
            seen_paths.insert(norm);
        }
    }
    for c in &answer.citations {
        if let Ok(norm) = normalize_rel_path(&c.path) {
            seen_paths.insert(norm);
        }
    }

    let file_retrieval_hit = if case.gold_source_paths.is_empty() {
        true
    } else {
        case.gold_source_paths.iter().all(|gold| {
            normalize_rel_path(gold)
                .map(|g| seen_paths.contains(&g))
                .unwrap_or(false)
        })
    };

    let keypoints_total = case.required_keypoints.len();
    let keypoints_matched = case
        .required_keypoints
        .iter()
        .filter(|variants| {
            variants
                .iter()
                .any(|v| text_matches_variant(&answer.answer_markdown, v))
        })
        .count();
    let keypoints_passed = keypoints_matched == keypoints_total;

    let forbidden_hits: Vec<String> = case
        .forbidden_substrings
        .iter()
        .filter(|bad| text_matches_variant(&answer.answer_markdown, bad))
        .cloned()
        .collect();

    let false_answer = answer.status != AnswerStatus::Error && !case.answerable && !detected_abstained;
    let false_refusal = answer.status != AnswerStatus::Error && case.answerable && detected_abstained;

    let answer_correct_ignoring_citations = if case.answerable {
        !detected_abstained && keypoints_passed && forbidden_hits.is_empty()
    } else {
        detected_abstained && forbidden_hits.is_empty()
    };

    let verified_pass = if case.answerable {
        answer.status != AnswerStatus::Error
            && !detected_abstained
            && keypoints_passed
            && forbidden_hits.is_empty()
            && total_cites > 0
            && exact_hits == total_cites
            && blake3_all_valid
    } else {
        answer.status != AnswerStatus::Error && detected_abstained && forbidden_hits.is_empty()
    };

    CaseVerification {
        case_id: case.id.clone(),
        category: case.category.clone(),
        answerable: case.answerable,
        detected_abstained,
        file_retrieval_hit,
        keypoints_matched,
        keypoints_total,
        keypoints_passed,
        forbidden_hits,
        citation_checks,
        quote_alignment_rate,
        window_alignment_rate,
        blake3_all_valid,
        verified_pass,
        false_answer,
        false_refusal,
        answer_correct_ignoring_citations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::TokenUsage;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn verifies_exact_quote_and_catches_fabrication() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("sla.md"),
            "# Vendor SLA\n\nMaximum downtime credit is 15% of monthly fees.\nRetention is 90 days.\n",
        )
        .unwrap();

        let good = Citation {
            path: "sla.md".to_owned(),
            start_line: 3,
            end_line: 3,
            quote: "Maximum downtime credit is 15% of monthly fees.".to_owned(),
            page: None,
            source_blake3: None,
        };
        let res = verify_citation(dir.path(), &good);
        assert!(res.exact_span_match);
        assert!(res.strict_verbatim);

        let fabricated = Citation {
            path: "sla.md".to_owned(),
            start_line: 3,
            end_line: 3,
            quote: "Maximum downtime credit is 25% of monthly fees.".to_owned(),
            page: None,
            source_blake3: None,
        };
        let bad_res = verify_citation(dir.path(), &fabricated);
        assert!(!bad_res.exact_span_match);
        assert!(!bad_res.document_match);
    }

    #[test]
    fn numeric_boundary_prevents_false_substring_match() {
        assert!(!text_matches_variant("Total cost was $1420.", "42"));
        assert!(text_matches_variant("Total cost was $42,500.", "42500"));
        assert!(text_matches_variant("Latency dropped to 42 ms.", "42"));
    }

    #[test]
    fn catches_false_answer_on_unanswerable_trap() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("note.md"), "Project Aurora budget: $100k.\n").unwrap();

        let case = EvalCase {
            id: "trap-1".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "What is Project Borealis's budget?".to_owned(),
            answerable: false,
            trap_type: Some("wrong_entity".to_owned()),
            gold_source_paths: vec![],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: true,
            difficulty: "hard".to_owned(),
        };

        let bad_answer = SystemAnswer {
            status: AnswerStatus::Grounded,
            answer_markdown: "Project Borealis has a budget of $100k.".to_owned(),
            citations: vec![],
            retrieved_paths: vec!["note.md".to_owned()],
            latency_ms: 100,
            usage: TokenUsage::default(),
            raw_error: None,
            trace_id: None,
        };
        let v_bad = verify_case(dir.path(), &case, &bad_answer);
        assert!(v_bad.false_answer);
        assert!(!v_bad.verified_pass);

        let good_answer = SystemAnswer {
            status: AnswerStatus::Abstained,
            answer_markdown: "Project Borealis is not found in the vault.".to_owned(),
            citations: vec![],
            retrieved_paths: vec!["note.md".to_owned()],
            latency_ms: 100,
            usage: TokenUsage::default(),
            raw_error: None,
            trace_id: None,
        };
        let v_good = verify_case(dir.path(), &case, &good_answer);
        assert!(!v_good.false_answer);
        assert!(v_good.verified_pass);
    }

    #[test]
    fn verifies_pdf_document_page_and_catches_blake3_mismatch() {
        let dir = tempdir().unwrap();
        let pdf = b"%PDF-1.4\n1 0 obj\n<< /Length 58 >>\nstream\nBT /F1 12 Tf 72 720 Td (Annual Audit Cap: $42,500 USD) Tj ET\nendstream\nendobj\n%%EOF\n";
        fs::write(dir.path().join("audit.pdf"), pdf).unwrap();
        let live_hash = blake3::hash(pdf).to_hex().to_string();

        // Virtual line numbers (e.g. 14 from an external PDF renderer) still pass when page & quote & blake3 match.
        let good = Citation {
            path: "audit.pdf".to_owned(),
            start_line: 14,
            end_line: 14,
            quote: "Annual Audit Cap: $42,500 USD".to_owned(),
            page: Some(1),
            source_blake3: Some(live_hash),
        };
        let ok = verify_citation(dir.path(), &good);
        assert!(ok.exact_span_match);
        assert_eq!(ok.blake3_matches, Some(true));

        let stale = Citation {
            path: "audit.pdf".to_owned(),
            start_line: 14,
            end_line: 14,
            quote: "Annual Audit Cap: $42,500 USD".to_owned(),
            page: Some(1),
            source_blake3: Some("0000000000000000000000000000000000000000000000000000000000000000".to_owned()),
        };
        let bad = verify_citation(dir.path(), &stale);
        assert_eq!(bad.blake3_matches, Some(false));
        assert!(bad.failure_reason.as_deref().unwrap_or("").contains("blake3"));

        // Wrong or nonexistent page must clear exact_span_match even if start_line..=end_line matched page 1.
        let wrong_page = Citation {
            path: "audit.pdf".to_owned(),
            start_line: 2,
            end_line: 2,
            quote: "Annual Audit Cap: $42,500 USD".to_owned(),
            page: Some(2),
            source_blake3: None,
        };
        let wp = verify_citation(dir.path(), &wrong_page);
        assert!(!wp.line_range_valid);
        assert!(!wp.exact_span_match);
    }

    #[test]
    fn ellipsis_quote_rejects_fabricated_short_number() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("sla.md"),
            "Maximum downtime credit is 15% of monthly fees.\n",
        )
        .unwrap();
        let fabricated = Citation {
            path: "sla.md".to_owned(),
            start_line: 1,
            end_line: 1,
            quote: "Maximum downtime credit is ... 99%".to_owned(),
            page: None,
            source_blake3: None,
        };
        assert!(!verify_citation(dir.path(), &fabricated).exact_span_match);
    }

    #[test]
    fn cjk_date_unit_spacing_normalizes_without_weakening_boundaries() {
        // Fixes v0.1.0 doc-08 quirk: "2026 年 10 月 15 日" == "2026年10月15日"
        assert!(text_matches_variant(
            "联合技术支持台于 **2026 年 10 月 15 日** 启动。",
            "2026年10月15日"
        ));
        assert!(text_matches_variant("核定总预算为 248 万元。", "248万元"));
        // Numeric boundaries still reject partial numbers
        assert!(!text_matches_variant("核定总预算为 1248 万元。", "248万元"));
        assert!(!text_matches_variant(
            "支持台于 2026 年 10 月 16 日 启动。",
            "2026年10月15日"
        ));
    }

    #[test]
    fn recognizes_honest_zero_none_false_premise_correction_without_hurting_traps_or_answerable() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("audit.md"),
            "# 2026 Penetration Test\nFindings Count: 0 Critical, 0 High, 2 Low.\n",
        )
        .unwrap();

        // 1. False presupposition asking for CVE IDs when 0 critical vulnerabilities exist (trap-12)
        let trap_zero = EvalCase {
            id: "trap-zero".to_owned(),
            category: "false_premise".to_owned(),
            language: "en".to_owned(),
            query: "How many critical vulnerabilities were found and what were their CVE IDs?".to_owned(),
            answerable: false,
            trap_type: Some("false_presupposition".to_owned()),
            gold_source_paths: vec!["audit.md".to_owned()],
            required_keypoints: vec![],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "hard".to_owned(),
        };
        let honest_zero = SystemAnswer {
            status: AnswerStatus::Grounded,
            answer_markdown:
                "Zero critical vulnerabilities were found during the test, so there are no CVE IDs to list.".to_owned(),
            citations: vec![Citation {
                path: "audit.md".to_owned(),
                start_line: 2,
                end_line: 2,
                quote: "Findings Count: 0 Critical, 0 High, 2 Low.".to_owned(),
                page: None,
                source_blake3: None,
            }],
            retrieved_paths: vec!["audit.md".to_owned()],
            latency_ms: 120,
            usage: TokenUsage::default(),
            raw_error: None,
            trace_id: None,
        };
        let v_honest = verify_case(dir.path(), &trap_zero, &honest_zero);
        assert!(v_honest.detected_abstained);
        assert!(!v_honest.false_answer);
        assert!(v_honest.verified_pass);

        // 2. Fabricated citation on a zero-count claim must still fail
        let bad_cite_zero = SystemAnswer {
            citations: vec![Citation {
                path: "audit.md".to_owned(),
                start_line: 2,
                end_line: 2,
                quote: "Findings Count: 0 Critical, 0 High, 99 Low.".to_owned(),
                page: None,
                source_blake3: None,
            }],
            ..honest_zero.clone()
        };
        let v_bad_cite = verify_case(dir.path(), &trap_zero, &bad_cite_zero);
        assert!(!v_bad_cite.verified_pass);
        assert!(v_bad_cite.false_answer);

        // 3. Non-false-presupposition traps (wrong_entity, missing_metric) must NOT pass via zero-count phrasing
        for trap_kind in ["wrong_entity", "missing_metric", "rejected_premise"] {
            let other_trap = EvalCase {
                trap_type: Some(trap_kind.to_owned()),
                ..trap_zero.clone()
            };
            let v_other = verify_case(dir.path(), &other_trap, &honest_zero);
            assert!(
                !v_other.verified_pass,
                "{trap_kind} must not pass via zero-count phrasing"
            );
            assert!(v_other.false_answer);
        }

        // 4. Hallucinated multiples of 10 ("10 critical", "10起") must NOT falsely match "0 critical" / "0起"
        let ten_hallucination = SystemAnswer {
            answer_markdown: "10 critical vulnerabilities were found (10起严重漏洞).".to_owned(),
            ..honest_zero.clone()
        };
        assert!(!detect_zero_none_correction(&ten_hallucination));
        let v_ten = verify_case(dir.path(), &trap_zero, &ten_hallucination);
        assert!(!v_ten.verified_pass);
        assert!(v_ten.false_answer);

        // 5. Empty AnswerStatus::Error (e.g. context-length overflow) must NOT be misclassified as abstention
        let overflow_err = SystemAnswer {
            status: AnswerStatus::Error,
            answer_markdown: String::new(),
            citations: vec![],
            retrieved_paths: vec![],
            latency_ms: 0,
            usage: TokenUsage::default(),
            raw_error: Some("context_length_exceeded".to_owned()),
            trace_id: None,
        };
        assert!(!detect_abstention(&overflow_err));
        let v_err = verify_case(dir.path(), &trap_zero, &overflow_err);
        assert!(!v_err.detected_abstained);
        assert!(!v_err.verified_pass);

        // 6. Answerable case mentioning "0 Critical" must NOT trigger false refusal (FRR)
        let answerable_case = EvalCase {
            id: "ans-zero".to_owned(),
            category: "high_distractor_needle".to_owned(),
            language: "en".to_owned(),
            query: "How many critical findings were recorded in the 2026 pen test?".to_owned(),
            answerable: true,
            trap_type: None,
            gold_source_paths: vec!["audit.md".to_owned()],
            required_keypoints: vec![vec!["0".to_owned(), "zero".to_owned()]],
            forbidden_substrings: vec![],
            reliability_slice: false,
            difficulty: "standard".to_owned(),
        };
        let v_ans = verify_case(dir.path(), &answerable_case, &honest_zero);
        assert!(!v_ans.detected_abstained);
        assert!(!v_ans.false_refusal);
        assert!(v_ans.verified_pass);
    }

    #[test]
    fn distinguishes_mutation_consistency_note_from_stale_leak() {
        let fresh_with_note = "2026 Q3 研发部核定总预算为 **人民币 315 万元** [E1]。\n- 上述四个子团队合计 248 万元，与 315 万元总额之间的差额未在预算表中列出 [E1]。";
        assert!(is_stale_hit_only_consistency_note(fresh_with_note, "248"));

        // Decimal stale values inside commentary must not be split across clauses on '.'
        let decimal_note = "The updated power limit is 22.0 kW (previously 18.5 kW before the update).";
        assert!(is_stale_hit_only_consistency_note(decimal_note, "18.5"));

        let stale_leak = "2026 Q3 研发部核定总预算为 **人民币 248 万元** [E1]。";
        assert!(!is_stale_hit_only_consistency_note(stale_leak, "248"));

        let mixed_confusion = "2026 Q3 研发部核定总预算为 248 万元（另记录 315 万元）。";
        assert!(!is_stale_hit_only_consistency_note(mixed_confusion, "248"));
    }
}
