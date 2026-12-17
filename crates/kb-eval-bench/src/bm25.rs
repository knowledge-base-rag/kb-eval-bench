use std::collections::{HashMap, HashSet};

use crate::chunker::Chunk;

/// CJK-aware lexical tokenizer (Unicode words + CJK character unigrams & bigrams).
#[must_use]
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut cjk_run: Vec<char> = Vec::new();

    let flush_word = |w: &mut String, out: &mut Vec<String>| {
        if !w.is_empty() {
            out.push(std::mem::take(w));
        }
    };
    let flush_cjk = |run: &mut Vec<char>, out: &mut Vec<String>| {
        if !run.is_empty() {
            for &ch in run.iter() {
                out.push(ch.to_string());
            }
            for pair in run.windows(2) {
                let mut bg = String::with_capacity(8);
                bg.push(pair[0]);
                bg.push(pair[1]);
                out.push(bg);
            }
            run.clear();
        }
    };

    for ch in text.chars() {
        if is_cjk(ch) {
            flush_word(&mut word, &mut tokens);
            cjk_run.push(ch);
        } else if ch.is_alphanumeric() || ch == '_' || ch == '-' {
            flush_cjk(&mut cjk_run, &mut tokens);
            for lc in ch.to_lowercase() {
                word.push(lc);
            }
        } else {
            flush_word(&mut word, &mut tokens);
            flush_cjk(&mut cjk_run, &mut tokens);
        }
    }
    flush_word(&mut word, &mut tokens);
    flush_cjk(&mut cjk_run, &mut tokens);
    tokens
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF
    )
}

/// Pure-Rust Okapi BM25 inverted index over vault chunks.
pub struct Bm25Index {
    chunks: Vec<Chunk>,
    doc_lens: Vec<usize>,
    avg_doc_len: f64,
    postings: HashMap<String, Vec<(usize, u32)>>,
}

impl Bm25Index {
    #[must_use]
    pub fn build(chunks: Vec<Chunk>) -> Self {
        let mut postings: HashMap<String, Vec<(usize, u32)>> = HashMap::new();
        let mut doc_lens = Vec::with_capacity(chunks.len());
        let mut total_len = 0usize;

        for (doc_idx, chunk) in chunks.iter().enumerate() {
            let mut combined =
                String::with_capacity(chunk.rel_path.len() + chunk.heading_breadcrumb.len() + chunk.text.len() + 4);
            combined.push_str(&chunk.rel_path);
            combined.push(' ');
            combined.push_str(&chunk.heading_breadcrumb);
            combined.push('\n');
            combined.push_str(&chunk.text);

            let toks = tokenize(&combined);
            doc_lens.push(toks.len());
            total_len += toks.len();

            let mut tf: HashMap<String, u32> = HashMap::new();
            for t in toks {
                *tf.entry(t).or_insert(0) += 1;
            }
            for (term, freq) in tf {
                postings.entry(term).or_default().push((doc_idx, freq));
            }
        }

        let avg_doc_len = if chunks.is_empty() {
            1.0
        } else {
            (total_len as f64 / chunks.len() as f64).max(1.0)
        };

        Self {
            chunks,
            doc_lens,
            avg_doc_len,
            postings,
        }
    }

    #[must_use]
    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    /// Approximate persisted server index size (chunk bodies + inverted postings) in bytes.
    #[must_use]
    pub fn persisted_bytes(&self) -> u64 {
        let chunk_bytes: u64 = self.chunks.iter().map(Chunk::approx_persisted_bytes).sum();
        let posting_bytes: u64 = self
            .postings
            .iter()
            .map(|(term, list)| (term.len() + list.len() * 12) as u64)
            .sum();
        chunk_bytes + posting_bytes
    }

    /// Return `(chunk_index, bm25_score)` sorted descending.
    #[must_use]
    pub fn search(&self, query: &str, top_k: usize) -> Vec<(usize, f64)> {
        if self.chunks.is_empty() || top_k == 0 {
            return Vec::new();
        }
        let k1 = 1.2;
        let b = 0.75;
        let n = self.chunks.len() as f64;

        let q_terms: HashSet<String> = tokenize(query).into_iter().collect();
        let mut scores: HashMap<usize, f64> = HashMap::new();

        for term in q_terms {
            let Some(list) = self.postings.get(&term) else {
                continue;
            };
            let df = list.len() as f64;
            let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
            for &(doc_idx, freq) in list {
                let tf = f64::from(freq);
                let dl = self.doc_lens[doc_idx] as f64;
                let denom = tf + k1 * (1.0 - b + b * (dl / self.avg_doc_len));
                *scores.entry(doc_idx).or_insert(0.0) += idf * (tf * (k1 + 1.0) / denom);
            }
        }

        let mut ranked: Vec<(usize, f64)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(top_k);
        ranked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bm25_matches_english_and_chinese_queries() {
        let chunks = vec![
            Chunk {
                rel_path: "en.md".to_owned(),
                heading_breadcrumb: "SLA".to_owned(),
                start_line: 1,
                end_line: 2,
                text: "Helios failover SLA requires recovery under 120 seconds.".to_owned(),
                source_blake3: "abc".to_owned(),
            },
            Chunk {
                rel_path: "zh.md".to_owned(),
                heading_breadcrumb: "预算".to_owned(),
                start_line: 1,
                end_line: 2,
                text: "第三季度研发预算总额为人民币240万元。".to_owned(),
                source_blake3: "def".to_owned(),
            },
        ];
        let idx = Bm25Index::build(chunks);
        let en = idx.search("failover recovery SLA", 2);
        assert_eq!(en[0].0, 0);
        let zh = idx.search("研发预算总额", 2);
        assert_eq!(zh[0].0, 1);
    }
}
