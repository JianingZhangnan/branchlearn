use super::{
    blocks::{math_ranges, split_blocks, verify_math_integrity},
    models::{BlockKind, QuoteMatch},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorStyle {
    BlockCallout,
}
pub fn safe_summary(text: &str) -> String {
    text.chars()
        .filter(|c| !"$`*[]<>\\".contains(*c) && !c.is_control())
        .take(60)
        .collect()
}
pub fn answer_offset(document: &str) -> Option<usize> {
    let mut offset = 0;
    for line in document.split_inclusive('\n') {
        offset += line.len();
        if line.trim_end_matches(['\r', '\n']) == "## Answer" {
            return Some(offset);
        }
    }
    None
}
/// Only insert bytes between complete blocks; never reconstruct source lines.
pub fn inject_link(
    document: &str,
    m: &QuoteMatch,
    target_stem: &str,
    target_id: &str,
    summary: &str,
    layout: &str,
) -> String {
    // Textual guard also covers recovery from a partially committed operation.
    if document.contains(&format!("[[{target_stem}|{target_id}]]"))
        || document.contains(&format!("[[{target_stem}]]"))
    {
        return document.into();
    }
    let start = answer_offset(document).unwrap_or(0);
    let body = &document[start..];
    let newline = if document.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let summary = safe_summary(summary);
    if m.matched {
        if let Some(b) = m.block_index.and_then(|i| {
            split_blocks(body)
                .into_iter()
                .find(|b| b.index == i && b.kind != BlockKind::BranchAnchor)
        }) {
            let lines: Vec<&str> = body.split_inclusive('\n').collect();
            let mut end = b.end_line;
            while end < lines.len() && lines[end].trim_start().starts_with("> ↳ ") {
                end += 1;
            }
            let pos = start + lines[..end].iter().map(|s| s.len()).sum::<usize>();
            let (pos, addition) = if layout == "inline" && end > b.end_line {
                let line_start = start + lines[..end - 1].iter().map(|s| s.len()).sum::<usize>();
                let len = lines[end - 1].trim_end_matches(['\r', '\n']).len();
                (
                    line_start + len,
                    format!(" · [[{target_stem}|{target_id}]]"),
                )
            } else {
                let prefix = if pos > 0 && !document[..pos].ends_with('\n') {
                    newline
                } else {
                    ""
                };
                (
                    pos,
                    format!("{prefix}> ↳ [[{target_stem}|{target_id}]] — *{summary}*{newline}"),
                )
            };
            if !math_ranges(document)
                .iter()
                .any(|r| pos > r.start && pos < r.end)
            {
                let candidate = format!("{}{}{}", &document[..pos], addition, &document[pos..]);
                if verify_math_integrity(document, &candidate) {
                    return candidate;
                }
            }
        }
    }
    let heading = if body.lines().any(|l| l == "## Branches") {
        ""
    } else {
        "## Branches\n\n"
    };
    let addition = format!("{newline}{newline}{heading}- [[{target_stem}]] — *{summary}*{newline}");
    let result = format!("{document}{addition}");
    if verify_math_integrity(document, &result) {
        result
    } else {
        // Malformed open math at EOF: put the fallback navigation before Answer instead.
        let pos = if start > 0 {
            document[..start].rfind("## Answer").unwrap_or(0)
        } else {
            0
        };
        let candidate = format!(
            "{}- [[{target_stem}]] — *{summary}*{newline}{newline}{}",
            &document[..pos],
            &document[pos..]
        );
        if verify_math_integrity(document, &candidate) {
            candidate
        } else {
            document.into()
        }
    }
}
