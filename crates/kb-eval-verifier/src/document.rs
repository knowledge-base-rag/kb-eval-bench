use std::fs;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use flate2::read::ZlibDecoder;
use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

/// Supported vault document formats for deterministic on-disk verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    Markdown,
    Pdf,
    Docx,
    Text,
}

/// A vault file loaded directly from disk with 1-indexed lines and live BLAKE3 digest.
#[derive(Debug, Clone)]
pub struct LoadedDocument {
    pub rel_path: String,
    pub blake3_hex: String,
    pub byte_len: u64,
    pub kind: DocKind,
    pub extractable: bool,
    pub lines: Vec<String>,
    /// Filesystem modification time as Unix seconds (UTC), when available.
    pub modified_unix_secs: Option<i64>,
}

impl LoadedDocument {
    /// Return joined 1-indexed line slice (`start_line..=end_line`, inclusive).
    #[must_use]
    pub fn slice_lines(&self, start_line: u32, end_line: u32) -> Option<String> {
        if start_line == 0 || end_line < start_line || self.lines.is_empty() {
            return None;
        }
        let start_idx = usize::try_from(start_line - 1).ok()?;
        let end_idx = usize::try_from(end_line - 1).ok()?;
        if start_idx >= self.lines.len() || end_idx >= self.lines.len() {
            return None;
        }
        Some(self.lines[start_idx..=end_idx].join("\n"))
    }

    /// Return a clamped 1-indexed line window with `margin` lines before and after.
    #[must_use]
    pub fn slice_window(&self, start_line: u32, end_line: u32, margin: u32) -> Option<String> {
        if self.lines.is_empty() || start_line == 0 || end_line < start_line {
            return None;
        }
        let max_line = u32::try_from(self.lines.len()).unwrap_or(u32::MAX);
        let lo = start_line.saturating_sub(margin).max(1).min(max_line);
        let hi = end_line.saturating_add(margin).min(max_line);
        self.slice_lines(lo, hi)
    }

    #[must_use]
    pub fn full_text(&self) -> String {
        self.lines.join("\n")
    }
}

/// Normalize a relative vault path to POSIX forward slashes, rejecting traversal or absolute paths.
pub fn normalize_rel_path(raw: &str) -> Result<String> {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.trim_start_matches("./");
    if stripped.is_empty() {
        bail!("empty path");
    }
    if stripped.starts_with('/') || (stripped.len() >= 2 && stripped.as_bytes()[1] == b':') {
        bail!("absolute path rejected: {raw}");
    }
    let mut parts = Vec::new();
    for comp in Path::new(stripped).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg
                    .to_str()
                    .ok_or_else(|| anyhow::anyhow!("non-UTF-8 path segment in {raw}"))?;
                parts.push(s);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("path traversal rejected: {raw}");
            }
        }
    }
    if parts.is_empty() {
        bail!("empty normalized path: {raw}");
    }
    Ok(parts.join("/"))
}

/// Resolve `rel_path` strictly inside `vault_root`, refusing any symlink escape.
pub fn resolve_contained_path(vault_root: &Path, rel_path: &str) -> Result<(String, PathBuf)> {
    let norm = normalize_rel_path(rel_path)?;
    let canonical_root = fs::canonicalize(vault_root)
        .with_context(|| format!("failed to canonicalize vault root {}", vault_root.display()))?;
    let joined = vault_root.join(&norm);
    let canonical_target = fs::canonicalize(&joined).with_context(|| format!("vault file not found: {norm}"))?;
    if !canonical_target.starts_with(&canonical_root) {
        bail!("symlink escape rejected for {norm}");
    }
    Ok((norm, canonical_target))
}

/// Load and deterministically extract text + BLAKE3 hash from a vault file on disk.
pub fn load_vault_document(vault_root: &Path, rel_path: &str) -> Result<LoadedDocument> {
    let (norm, abs_path) = resolve_contained_path(vault_root, rel_path)?;
    let bytes = fs::read(&abs_path).with_context(|| format!("failed to read vault file {}", abs_path.display()))?;
    let blake3_hex = blake3::hash(&bytes).to_hex().to_string();
    let byte_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let modified_unix_secs = fs::metadata(&abs_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(system_time_to_unix_secs);

    let ext = Path::new(&norm)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    let (kind, extractable, lines) = match ext.as_str() {
        "md" | "markdown" => {
            let text = String::from_utf8_lossy(&bytes);
            (DocKind::Markdown, true, split_lines_preserving(&text))
        }
        "docx" => match extract_docx_lines(&bytes) {
            Ok(lines) if has_meaningful_text(&lines) => (DocKind::Docx, true, lines),
            _ => (DocKind::Docx, false, Vec::new()),
        },
        "pdf" => match extract_pdf_lines(&bytes) {
            Ok(lines) if has_meaningful_text(&lines) => (DocKind::Pdf, true, lines),
            _ => (DocKind::Pdf, false, Vec::new()),
        },
        _ => {
            let text = String::from_utf8_lossy(&bytes);
            (DocKind::Text, true, split_lines_preserving(&text))
        }
    };

    Ok(LoadedDocument {
        rel_path: norm,
        blake3_hex,
        byte_len,
        kind,
        extractable,
        lines,
        modified_unix_secs,
    })
}

fn system_time_to_unix_secs(ts: std::time::SystemTime) -> Option<i64> {
    match ts.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).ok(),
        Err(e) => i64::try_from(e.duration().as_secs()).ok().map(|s| -s),
    }
}

fn split_lines_preserving(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::to_owned)
        .collect()
}

fn has_meaningful_text(lines: &[String]) -> bool {
    let count: usize = lines
        .iter()
        .flat_map(|l| l.chars())
        .filter(|c| c.is_alphanumeric())
        .count();
    count >= 8
}

/// Pure-Rust DOCX paragraph and table extractor (`word/document.xml`).
pub fn extract_docx_lines(bytes: &[u8]) -> Result<Vec<String>> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor).context("invalid DOCX zip archive")?;
    let mut xml = String::new();
    {
        let mut doc_file = archive
            .by_name("word/document.xml")
            .context("DOCX missing word/document.xml")?;
        doc_file
            .read_to_string(&mut xml)
            .context("failed to read word/document.xml")?;
    }

    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(false);

    let mut lines: Vec<String> = Vec::new();
    let mut in_table_row = false;
    let mut current_row_cells: Vec<String> = Vec::new();
    let mut current_cell_parts: Vec<String> = Vec::new();
    let mut current_para = String::new();
    let mut in_text = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match local_name(e.name().as_ref()) {
                "tr" => {
                    in_table_row = true;
                    current_row_cells.clear();
                }
                "tc" => {
                    current_cell_parts.clear();
                }
                "p" => {
                    current_para.clear();
                }
                "t" => {
                    in_text = true;
                }
                "tab" => current_para.push('\t'),
                "br" => current_para.push(' '),
                _ => {}
            },
            Ok(Event::Empty(e)) => match local_name(e.name().as_ref()) {
                "tab" => current_para.push('\t'),
                "br" => current_para.push(' '),
                _ => {}
            },
            Ok(Event::Text(e)) => {
                if in_text {
                    current_para.push_str(&e.xml_content(quick_xml::XmlVersion::default()));
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_text {
                    let name = e.xml_content(quick_xml::XmlVersion::default());
                    match name.as_ref() {
                        "amp" => current_para.push('&'),
                        "lt" => current_para.push('<'),
                        "gt" => current_para.push('>'),
                        "quot" => current_para.push('"'),
                        "apos" => current_para.push('\''),
                        _ => {
                            if let Ok(Some(ch)) = e.resolve_char_ref() {
                                current_para.push(ch);
                            }
                        }
                    }
                }
            }
            Ok(Event::End(e)) => match local_name(e.name().as_ref()) {
                "t" => {
                    in_text = false;
                }
                "p" => {
                    let trimmed = current_para.trim();
                    if !trimmed.is_empty() {
                        if in_table_row {
                            current_cell_parts.push(trimmed.to_owned());
                        } else {
                            lines.push(trimmed.to_owned());
                        }
                    }
                    current_para.clear();
                }
                "tc" => {
                    current_row_cells.push(current_cell_parts.join(" "));
                    current_cell_parts.clear();
                }
                "tr" => {
                    if !current_row_cells.is_empty() {
                        lines.push(format!("| {} |", current_row_cells.join(" | ")));
                    }
                    in_table_row = false;
                    current_row_cells.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(err) => bail!("malformed DOCX XML: {err}"),
            _ => {}
        }
    }

    Ok(lines)
}

fn local_name(raw: &str) -> &str {
    match raw.rsplit_once(':') {
        Some((_, local)) => local,
        None => raw,
    }
}

/// Pure-Rust deterministic PDF text extractor supporting uncompressed and `/FlateDecode` streams.
///
/// Validates `%PDF-` magic bytes and parses standard `BT ... ET` text blocks (`Tj`, `TJ`, `'`, `"`),
/// emitting `--- Page N ---` headers per extracted content stream. Returns an error on corrupted
/// magic bytes and empty lines on image-only / scanned PDFs so verifiers fail closed.
pub fn extract_pdf_lines(bytes: &[u8]) -> Result<Vec<String>> {
    if !bytes.starts_with(b"%PDF-") {
        bail!("invalid PDF header (missing %PDF- magic bytes)");
    }

    let mut lines: Vec<String> = Vec::new();
    let mut page_num: u32 = 0;
    let mut pos: usize = 0;

    while let Some(stream_rel) = find_subslice(&bytes[pos..], b"stream") {
        let stream_kw = pos + stream_rel;
        // Bound dictionary lookup strictly to the current PDF object (never bleeding past
        // a preceding `endobj`, `endstream`, or `obj` boundary).
        let window_start = stream_kw.saturating_sub(2048);
        let prefix = &bytes[window_start..stream_kw];
        let obj_boundary = rfind_subslice(prefix, b"endobj")
            .or_else(|| rfind_subslice(prefix, b"endstream"))
            .map_or(window_start, |rel| window_start + rel);
        let dict_slice = &bytes[obj_boundary..stream_kw];
        let is_flate = find_subslice(dict_slice, b"/FlateDecode").is_some();
        let is_image = find_subslice(dict_slice, b"/Subtype /Image").is_some()
            || find_subslice(dict_slice, b"/Subtype/Image").is_some();

        let mut data_start = stream_kw + b"stream".len();
        if bytes.get(data_start) == Some(&b'\r') && bytes.get(data_start + 1) == Some(&b'\n') {
            data_start += 2;
        } else if bytes.get(data_start) == Some(&b'\n') || bytes.get(data_start) == Some(&b'\r') {
            data_start += 1;
        } else {
            pos = data_start;
            continue;
        }

        let Some(end_rel) = find_subslice(&bytes[data_start..], b"endstream") else {
            break;
        };
        let raw_stream = trim_trailing_eol(&bytes[data_start..data_start + end_rel]);
        pos = data_start + end_rel + b"endstream".len();

        if is_image {
            continue;
        }

        let decoded: Vec<u8> = if is_flate {
            let mut dec = ZlibDecoder::new(raw_stream);
            let mut out = Vec::new();
            if dec.read_to_end(&mut out).is_err() {
                continue;
            }
            out
        } else {
            raw_stream.to_vec()
        };

        let page_lines = extract_text_ops_from_stream(&decoded);
        if !page_lines.is_empty() {
            page_num += 1;
            lines.push(format!("--- Page {page_num} ---"));
            lines.extend(page_lines);
        }
    }

    Ok(lines)
}

fn trim_trailing_eol(mut slice: &[u8]) -> &[u8] {
    while let Some(&last) = slice.last() {
        if last == b'\n' || last == b'\r' {
            slice = &slice[..slice.len() - 1];
        } else {
            break;
        }
    }
    slice
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn rfind_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

fn extract_text_ops_from_stream(stream: &[u8]) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current_line = String::new();
    let mut i = 0;
    let mut in_bt = false;

    while i < stream.len() {
        // Check BT / ET boundaries
        if !in_bt {
            if matches_token(stream, i, b"BT") {
                in_bt = true;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }

        if matches_token(stream, i, b"ET") {
            flush_pdf_line(&mut current_line, &mut lines);
            in_bt = false;
            i += 2;
            continue;
        }

        match stream[i] {
            b'(' => {
                let (text, next) = parse_pdf_literal_string(stream, i);
                i = next;
                skip_pdf_ws(stream, &mut i);
                if matches_token(stream, i, b"Tj") || matches_token(stream, i, b"'") || matches_token(stream, i, b"\"")
                {
                    if stream[i] == b'\'' || stream[i] == b'"' {
                        flush_pdf_line(&mut current_line, &mut lines);
                    }
                    current_line.push_str(&text);
                }
            }
            b'<' if stream.get(i + 1) != Some(&b'<') => {
                let (text, next) = parse_pdf_hex_string(stream, i);
                i = next;
                skip_pdf_ws(stream, &mut i);
                if matches_token(stream, i, b"Tj") {
                    current_line.push_str(&text);
                }
            }
            b'[' => {
                let (text, next) = parse_pdf_tj_array(stream, i);
                i = next;
                skip_pdf_ws(stream, &mut i);
                if matches_token(stream, i, b"TJ") {
                    current_line.push_str(&text);
                }
            }
            b'T' if matches_token(stream, i, b"T*")
                || matches_token(stream, i, b"Td")
                || matches_token(stream, i, b"TD")
                || matches_token(stream, i, b"Tm") =>
            {
                flush_pdf_line(&mut current_line, &mut lines);
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    flush_pdf_line(&mut current_line, &mut lines);
    lines
}

fn flush_pdf_line(current: &mut String, out: &mut Vec<String>) {
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_owned());
    }
    current.clear();
}

fn skip_pdf_ws(s: &[u8], i: &mut usize) {
    while *i < s.len() && matches!(s[*i], b' ' | b'\t' | b'\r' | b'\n') {
        *i += 1;
    }
}

fn is_pdf_delim(b: u8) -> bool {
    matches!(
        b,
        b' ' | b'\t' | b'\r' | b'\n' | b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'/' | b'%'
    )
}

fn matches_token(s: &[u8], pos: usize, tok: &[u8]) -> bool {
    if pos + tok.len() > s.len() || &s[pos..pos + tok.len()] != tok {
        return false;
    }
    let before_ok = pos == 0 || is_pdf_delim(s[pos - 1]);
    let after_ok = pos + tok.len() == s.len() || is_pdf_delim(s[pos + tok.len()]);
    before_ok && after_ok
}

fn parse_pdf_literal_string(s: &[u8], start: usize) -> (String, usize) {
    let mut out = Vec::new();
    let mut i = start + 1;
    let mut depth: u32 = 1;
    while i < s.len() && depth > 0 {
        let b = s[i];
        if b == b'\\' && i + 1 < s.len() {
            i += 1;
            match s[i] {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'(' => out.push(b'('),
                b')' => out.push(b')'),
                b'\\' => out.push(b'\\'),
                b'0'..=b'7' => {
                    let mut val = (s[i] - b'0') as u32;
                    let mut count = 1;
                    while count < 3 && i + 1 < s.len() && matches!(s[i + 1], b'0'..=b'7') {
                        i += 1;
                        val = val * 8 + (s[i] - b'0') as u32;
                        count += 1;
                    }
                    out.push((val & 0xFF) as u8);
                }
                other => out.push(other),
            }
            i += 1;
        } else if b == b'(' {
            depth += 1;
            out.push(b);
            i += 1;
        } else if b == b')' {
            depth -= 1;
            if depth > 0 {
                out.push(b);
            }
            i += 1;
        } else {
            out.push(b);
            i += 1;
        }
    }
    (decode_pdf_bytes(&out), i)
}

fn parse_pdf_hex_string(s: &[u8], start: usize) -> (String, usize) {
    let mut hex_digits = Vec::new();
    let mut i = start + 1;
    while i < s.len() && s[i] != b'>' {
        if s[i].is_ascii_hexdigit() {
            hex_digits.push(s[i]);
        }
        i += 1;
    }
    if i < s.len() && s[i] == b'>' {
        i += 1;
    }
    if hex_digits.len() % 2 == 1 {
        hex_digits.push(b'0');
    }
    let bytes = hex::decode(&hex_digits).unwrap_or_default();
    (decode_pdf_bytes(&bytes), i)
}

fn parse_pdf_tj_array(s: &[u8], start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut i = start + 1;
    while i < s.len() && s[i] != b']' {
        match s[i] {
            b'(' => {
                let (part, next) = parse_pdf_literal_string(s, i);
                out.push_str(&part);
                i = next;
            }
            b'<' if s.get(i + 1) != Some(&b'<') => {
                let (part, next) = parse_pdf_hex_string(s, i);
                out.push_str(&part);
                i = next;
            }
            b'-' | b'0'..=b'9' => {
                let num_start = i;
                i += 1;
                while i < s.len() && (s[i].is_ascii_digit() || s[i] == b'.') {
                    i += 1;
                }
                if let Ok(num_str) = std::str::from_utf8(&s[num_start..i])
                    && let Ok(adj) = num_str.parse::<f64>()
                    && adj <= -180.0
                    && !out.ends_with(' ')
                {
                    out.push(' ');
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    if i < s.len() && s[i] == b']' {
        i += 1;
    }
    (out, i)
}

fn decode_pdf_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 4 {
        let (pairs, _) = bytes[2..].as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|&[hi, lo]| u16::from_be_bytes([hi, lo])).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    #[test]
    fn rejects_path_traversal() {
        assert!(normalize_rel_path("../secret.md").is_err());
        assert!(normalize_rel_path("/etc/passwd").is_err());
        assert!(normalize_rel_path("C:\\Windows\\win.ini").is_err());
        assert_eq!(normalize_rel_path("./notes\\adr-001.md").unwrap(), "notes/adr-001.md");
    }

    #[test]
    fn extracts_minimal_pdf_and_rejects_corrupt_pdf() {
        let pdf = b"%PDF-1.4\n1 0 obj\n<< /Length 52 >>\nstream\nBT /F1 12 Tf 72 720 Td (Revenue Q4: $42,500) Tj ET\nendstream\nendobj\n%%EOF\n";
        let lines = extract_pdf_lines(pdf).unwrap();
        assert_eq!(lines, vec!["--- Page 1 ---", "Revenue Q4: $42,500"]);

        assert!(extract_pdf_lines(b"NOT A PDF").is_err());
    }

    #[test]
    fn extracts_docx_paragraphs_and_tables() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sample.docx");
        let file = fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("word/document.xml", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Vendor SLA 2026</w:t></w:r></w:p>
    <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Tier</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Penalty Cap</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
  </w:body>
</w:document>"#,
        )
        .unwrap();
        zip.finish().unwrap();

        let doc = load_vault_document(dir.path(), "sample.docx").unwrap();
        assert!(doc.extractable);
        assert_eq!(doc.lines[0], "Vendor SLA 2026");
        assert_eq!(doc.lines[1], "| Tier | Penalty Cap |");
    }
}
