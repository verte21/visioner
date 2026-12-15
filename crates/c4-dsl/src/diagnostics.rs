use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ByteSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageDiagnostic {
    pub line: u32,
    pub column: u32,
    pub code: String,
    pub message: String,
    pub suggestions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckReport {
    pub ok: bool,
    pub diagnostics: Vec<StageDiagnostic>,
}

impl CheckReport {
    pub fn from_diagnostics(diagnostics: Vec<StageDiagnostic>) -> Self {
        Self {
            ok: diagnostics.is_empty(),
            diagnostics,
        }
    }
}

pub struct LineIndex {
    line_starts: Vec<usize>,
    line_offset: u32,
}

impl LineIndex {
    pub fn new(source: &str, line_offset: u32) -> Self {
        let mut line_starts = vec![0];
        for (idx, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(idx + 1);
            }
        }
        Self {
            line_starts,
            line_offset,
        }
    }

    pub fn line_col(&self, offset: usize) -> (u32, u32) {
        let idx = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = self.line_starts[idx];
        (
            self.line_offset + idx as u32 + 1,
            (offset.saturating_sub(line_start)) as u32 + 1,
        )
    }
}

pub fn suggest_entity_paths(query: &str, candidates: &[String], max_suggestions: usize) -> Vec<String> {
    let query_lower = query.to_ascii_lowercase();
    let mut scored: Vec<(usize, &String)> = candidates
        .iter()
        .filter_map(|candidate| {
            let cand_lower = candidate.to_ascii_lowercase();
            let dist = levenshtein_distance(&query_lower, &cand_lower);
            let leaf_dist = candidate
                .rsplit('.')
                .next()
                .map(|leaf| levenshtein_distance(query_lower.rsplit('.').next().unwrap_or(&query_lower), &leaf.to_ascii_lowercase()))
                .unwrap_or(dist);
            let effective = dist.min(leaf_dist + 1);
            let threshold = (query.len() / 2).clamp(2, 6);
            if effective <= threshold || cand_lower.contains(&query_lower) {
                Some((effective, candidate))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    scored
        .into_iter()
        .take(max_suggestions)
        .map(|(_, s)| s.clone())
        .collect()
}

fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0; b_chars.len() + 1];

    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_chars.len()]
}
