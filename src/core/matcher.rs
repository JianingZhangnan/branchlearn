use super::{
    blocks::split_blocks,
    models::{BlockKind, MarkdownBlock, QuoteInput, QuoteMatch},
};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

pub fn normalize_skeleton(input: &str) -> String {
    let mut out = String::new();
    let mut chars = input.nfkc().peekable();
    while let Some(mut c) = chars.next() {
        if c == '\\' {
            let mut command = String::new();
            while chars.peek().is_some_and(char::is_ascii_alphabetic) {
                command.push(chars.next().unwrap());
            }
            // Text functions survive KaTeX copy as ordinary letters. This is a
            // small lexical class, not a table mapping mathematical symbols.
            if [
                "det", "sin", "cos", "tan", "log", "ln", "exp", "lim", "min", "max",
            ]
            .contains(&command.as_str())
            {
                out.push_str(&command);
            }
            continue;
        }
        if c == '−' {
            c = '-';
        }
        if c.is_ascii_alphanumeric()
            || ('一'..='鿿').contains(&c)
            || ('㐀'..='䶿').contains(&c)
            || "=+-()".contains(c)
        {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}
#[derive(Debug, Clone)]
pub struct MatchCandidate {
    pub node_id: String,
    pub answer: String,
}
fn hit(q: &QuoteInput, id: &str, b: &MarkdownBlock, confidence: f32) -> QuoteMatch {
    QuoteMatch {
        matched: true,
        source_node_id: Some(id.into()),
        block_index: Some(b.index),
        block_kind: Some(b.kind),
        confidence,
        quote_text: q.text.clone(),
    }
}
fn grams(s: &str) -> HashSet<String> {
    let c: Vec<char> = s.chars().collect();
    c.windows(3).map(|w| w.iter().collect()).collect()
}
/// AGY can copy KaTeX's rendered tree, TeX annotation, and rendered tree again.
/// Keep the original quote for display. For this specific multiline clipboard
/// shape, require *all* substantial TeX annotations and prose fragments to occur
/// in one source window. Repetition of rendered glyphs then adds no false grams.
fn clipboard_evidence(raw: &str) -> Option<Vec<String>> {
    if raw.lines().count() < 8 {
        return None;
    }
    let mut tex = Vec::new();
    for line in raw.lines() {
        let command = line
            .as_bytes()
            .windows(2)
            .any(|w| w[0] == b'\\' && w[1].is_ascii_alphabetic());
        if command {
            let s = normalize_skeleton(line);
            if s.chars().count() >= 4 && !tex.contains(&s) {
                tex.push(s);
            }
        }
    }
    if tex.len() < 2 || tex.iter().map(String::len).sum::<usize>() < 24 {
        return None;
    }
    let mut prose = String::new();
    for c in raw.chars().chain(std::iter::once(' ')) {
        if ('一'..='鿿').contains(&c) || ('㐀'..='䶿').contains(&c) {
            prose.push(c);
        } else {
            if prose.chars().count() >= 4 && !tex.contains(&prose) {
                tex.push(prose.clone());
            }
            prose.clear();
        }
    }
    Some(tex)
}
/// Candidates must be supplied newest first. Search exact levels globally before fuzzy scoring.
pub fn match_quote(q: &QuoteInput, candidates: &[MatchCandidate], threshold: f32) -> QuoteMatch {
    let fallback = QuoteMatch {
        quote_text: q.text.clone(),
        ..Default::default()
    };
    let raw = q.text.trim();
    if raw.is_empty() {
        return fallback;
    }
    let prepared: Vec<(&str, Vec<MarkdownBlock>)> = candidates
        .iter()
        .map(|c| (c.node_id.as_str(), split_blocks(&c.answer)))
        .collect();
    if let (Some(id), Some(index)) = (&q.hint_node_id, q.hint_block_index) {
        if let Some((_, blocks)) = prepared.iter().find(|(x, _)| *x == id) {
            if let Some(b) = blocks
                .iter()
                .find(|b| b.index == index && b.kind != BlockKind::BranchAnchor)
            {
                return hit(q, id, b, 1.0);
            }
        }
    }
    let skeleton = normalize_skeleton(raw);
    // Very short symbol-only selections cannot locate a unique semantic block.
    if skeleton.chars().count() < 4 && !raw.chars().any(|c| c.is_alphanumeric()) {
        return fallback;
    }
    if let Some(evidence) = clipboard_evidence(raw) {
        for (id, all) in &prepared {
            let blocks: Vec<_> = all
                .iter()
                .filter(|b| b.kind != BlockKind::BranchAnchor)
                .collect();
            for n in 1..=5 {
                for window in blocks.windows(n) {
                    let source = normalize_skeleton(
                        &window
                            .iter()
                            .map(|b| b.raw_text.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                    if evidence.iter().all(|piece| source.contains(piece)) {
                        return hit(q, id, window[n - 1], 0.94);
                    }
                }
            }
        }
    }
    if skeleton.chars().count() < 4 {
        let mut exact = None;
        for (id, blocks) in &prepared {
            for b in blocks
                .iter()
                .filter(|b| b.kind != BlockKind::BranchAnchor && b.raw_text.contains(raw))
            {
                if exact.is_some() {
                    return fallback;
                }
                exact = Some(hit(q, id, b, 1.0));
            }
        }
        return exact.unwrap_or(fallback);
    }
    // Raw selections can span arbitrarily many blocks. Locate their end directly
    // in the original source; the 2..5 window bound applies only to normalization.
    for (candidate, (id, blocks)) in candidates.iter().zip(&prepared) {
        if let Some(start) = candidate.answer.find(raw) {
            let end = start + raw.len();
            if let Some(block) = blocks.iter().find(|b| {
                let end_byte = candidate
                    .answer
                    .split_inclusive('\n')
                    .take(b.end_line)
                    .map(str::len)
                    .sum::<usize>();
                let start_byte = candidate
                    .answer
                    .split_inclusive('\n')
                    .take(b.start_line)
                    .map(str::len)
                    .sum::<usize>();
                b.kind != BlockKind::BranchAnchor && end > start_byte && end <= end_byte
            }) {
                return hit(q, id, block, 1.0);
            }
        }
    }
    for level in 0..2 {
        if level == 1 && skeleton.chars().count() < 4 {
            continue;
        }
        for (id, all) in &prepared {
            let blocks: Vec<_> = all
                .iter()
                .filter(|b| b.kind != BlockKind::BranchAnchor)
                .collect();
            for b in &blocks {
                let found = if level == 0 {
                    b.raw_text.contains(raw)
                } else {
                    normalize_skeleton(&b.raw_text).contains(&skeleton)
                };
                if found {
                    return hit(q, id, b, if level == 0 { 1.0 } else { 0.94 });
                }
            }
            for n in 2..=5 {
                for window in blocks.windows(n) {
                    let text = window
                        .iter()
                        .map(|b| b.raw_text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    let found = if level == 0 {
                        text.contains(raw)
                    } else {
                        normalize_skeleton(&text).contains(&skeleton)
                    };
                    if found {
                        return hit(q, id, window[n - 1], if level == 0 { 1.0 } else { 0.94 });
                    }
                }
            }
        }
    }
    if skeleton.chars().count() < 4 {
        return fallback;
    }
    let qgrams = grams(&skeleton);
    let mut best = fallback;
    for (id, blocks) in &prepared {
        for b in blocks.iter().filter(|b| b.kind != BlockKind::BranchAnchor) {
            let bg = grams(&normalize_skeleton(&b.raw_text));
            let score = qgrams.intersection(&bg).count() as f32 / qgrams.len().max(1) as f32;
            if score >= threshold && (!best.matched || score > best.confidence + 0.02) {
                best = hit(q, id, b, score);
            }
        }
    }
    best
}
