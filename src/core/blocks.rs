use super::models::{BlockKind, MarkdownBlock};
use std::ops::Range;

fn fence(line: &str) -> Option<(u8, usize)> {
    let s = line.trim_start_matches(' ');
    if line.len() - s.len() > 3 {
        return None;
    }
    let c = *s.as_bytes().first()?;
    if c != b'`' && c != b'~' {
        return None;
    }
    let n = s.bytes().take_while(|b| *b == c).count();
    (n >= 3).then_some((c, n))
}
fn fence_close(line: &str, c: u8, n: usize) -> bool {
    let s = line.trim();
    s.len() >= n && s.bytes().all(|b| b == c)
}
fn list_indent(line: &str) -> Option<usize> {
    let s = line.trim_start();
    let indent = line.len() - s.len();
    let unordered = ["- ", "* ", "+ "].iter().any(|p| s.starts_with(p));
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let ordered = digits > 0 && (s[digits..].starts_with(". ") || s[digits..].starts_with(") "));
    (unordered || ordered).then_some(indent)
}
fn heading(s: &str) -> bool {
    let t = s.trim_start();
    let n = t.bytes().take_while(|c| *c == b'#').count();
    (1..=6).contains(&n) && t.as_bytes().get(n).is_some_and(u8::is_ascii_whitespace)
}
fn separator(s: &str) -> bool {
    let t = s.trim().trim_matches('|');
    t.contains('-')
        && t.split('|').all(|c| {
            let c = c.trim().trim_matches(':');
            c.len() >= 3 && c.bytes().all(|b| b == b'-')
        })
}
fn special(lines: &[&str], i: usize) -> bool {
    let s = lines[i].trim_start();
    fence(lines[i]).is_some()
        || s.starts_with("$$")
        || heading(s)
        || s.starts_with('>')
        || list_indent(lines[i]).is_some()
        || (i + 1 < lines.len() && s.contains('|') && separator(lines[i + 1]))
}
/// Line offsets are relative to the unchanged input, including CRLF bytes in raw_text.
pub fn split_blocks(text: &str) -> Vec<MarkdownBlock> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut result = vec![];
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim().is_empty() {
            i += 1;
            continue;
        }
        let start = i;
        let s = lines[i].trim_start();
        let kind;
        if let Some((c, n)) = fence(lines[i]) {
            kind = BlockKind::FencedCode;
            i += 1;
            while i < lines.len() {
                let close = fence_close(lines[i], c, n);
                i += 1;
                if close {
                    break;
                }
            }
        } else if let Some(rest) = s.strip_prefix("$$") {
            kind = BlockKind::DisplayMath;
            i += 1;
            if !rest.contains("$$") {
                while i < lines.len() {
                    let close = lines[i].contains("$$");
                    i += 1;
                    if close {
                        break;
                    }
                }
            }
        } else if s.starts_with("> ↳ ") {
            kind = BlockKind::BranchAnchor;
            i += 1;
            while i < lines.len() && lines[i].trim_start().starts_with("> ↳ ") {
                i += 1;
            }
        } else if heading(s) {
            kind = BlockKind::Heading;
            i += 1;
        } else if i + 1 < lines.len() && s.contains('|') && separator(lines[i + 1]) {
            kind = BlockKind::Table;
            i += 2;
            while i < lines.len() && !lines[i].trim().is_empty() && lines[i].contains('|') {
                i += 1;
            }
        } else if s.starts_with('>') {
            kind = BlockKind::Blockquote;
            i += 1;
            while i < lines.len()
                && lines[i].trim_start().starts_with('>')
                && !lines[i].trim_start().starts_with("> ↳ ")
            {
                i += 1;
            }
        } else if let Some(indent) = list_indent(lines[i]) {
            kind = BlockKind::List;
            i += 1;
            while i < lines.len() {
                if lines[i].trim().is_empty() {
                    let mut j = i + 1;
                    while j < lines.len() && lines[j].trim().is_empty() {
                        j += 1;
                    }
                    if j < lines.len() && lines[j].len() - lines[j].trim_start().len() > indent {
                        i = j;
                        continue;
                    }
                    break;
                }
                let next_indent = lines[i].len() - lines[i].trim_start().len();
                if next_indent <= indent {
                    break;
                }
                i += 1;
            }
        } else {
            kind = BlockKind::Paragraph;
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() && !special(&lines, i) {
                i += 1;
            }
        }
        result.push(MarkdownBlock {
            index: result.len(),
            kind,
            start_line: start,
            end_line: i,
            raw_text: lines[start..i].concat(),
        });
    }
    result
}
pub fn parse_blocks(text: &str) -> Vec<MarkdownBlock> {
    split_blocks(text)
}
fn escaped(bytes: &[u8], i: usize) -> bool {
    let mut n = 0;
    let mut j = i;
    while j > 0 && bytes[j - 1] == b'\\' {
        j -= 1;
        n += 1;
    }
    n % 2 == 1
}
pub fn code_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ignored = vec![];
    let mut offsets = vec![0];
    for line in text.split_inclusive('\n') {
        offsets.push(offsets.last().unwrap() + line.len());
    }
    for b in split_blocks(text) {
        if b.kind == BlockKind::FencedCode {
            let start = offsets[b.start_line];
            ignored.push(start..start + b.raw_text.len());
        }
    }
    let fences = ignored.clone();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(r) = fences.iter().find(|r| r.contains(&i)) {
            i = r.end;
            continue;
        }
        if bytes[i] == b'`' && !escaped(bytes, i) {
            let n = bytes[i..].iter().take_while(|c| **c == b'`').count();
            let marker = "`".repeat(n);
            let mut search = i + n;
            let mut closed = None;
            while let Some(next) = text[search..].find(&marker) {
                let next = search + next;
                if bytes.get(next.wrapping_sub(1)) != Some(&b'`')
                    && bytes.get(next + n) != Some(&b'`')
                {
                    closed = Some(next + n);
                    break;
                }
                search = next + n;
            }
            if let Some(end) = closed {
                ignored.push(i..end);
                i = end;
            } else {
                i += n;
            }
        } else {
            i += text[i..].chars().next().unwrap().len_utf8();
        }
    }
    ignored.sort_by_key(|r| r.start);
    ignored
}
/// Protect math source verbatim; fenced and inline code do not introduce math delimiters.
pub fn math_ranges(text: &str) -> Vec<Range<usize>> {
    let ignored = code_ranges(text);
    let bytes = text.as_bytes();
    let mut ranges = vec![];
    let mut i = 0;
    while i < bytes.len() {
        if let Some(r) = ignored.iter().find(|r| r.contains(&i)) {
            i = r.end;
            continue;
        }
        let (open, close) = if bytes[i] == b'$' && !escaped(bytes, i) {
            if bytes.get(i + 1) == Some(&b'$') {
                (2, "$$")
            } else {
                (1, "$")
            }
        } else if text[i..].starts_with("\\[") && !escaped(bytes, i) {
            (2, "\\]")
        } else if text[i..].starts_with("\\(") && !escaped(bytes, i) {
            (2, "\\)")
        } else {
            i += text[i..].chars().next().unwrap().len_utf8();
            continue;
        };
        let start = i;
        i += open;
        let mut found = false;
        while i < bytes.len() {
            if text[i..].starts_with(close) && !escaped(bytes, i) {
                i += close.len();
                found = true;
                break;
            }
            i += text[i..].chars().next().unwrap().len_utf8();
        }
        // An unclosed delimiter protects the remaining source too.
        ranges.push(start..i);
        if !found {
            break;
        }
    }
    ranges
}
pub fn verify_math_integrity(before: &str, after: &str) -> bool {
    let a = math_ranges(before);
    let b = math_ranges(after);
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| before.as_bytes()[x.clone()] == after.as_bytes()[y])
}
