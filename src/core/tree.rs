use crate::Result;
use anyhow::{bail, Context};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub fn parse_id(s: &str) -> Option<Vec<u32>> {
    if s.is_empty() {
        return None;
    }
    s.split('.')
        .map(|x| {
            if x.is_empty() || x.starts_with('0') || !x.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            x.parse::<u32>().ok().filter(|n| *n > 0)
        })
        .collect()
}
pub fn format_id(parts: &[u32]) -> String {
    parts
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(".")
}
pub fn depth(id: &str) -> usize {
    parse_id(id).map_or(0, |v| v.len())
}
pub fn parent_of(id: &str) -> String {
    id.rsplit_once('.').map_or("", |(p, _)| p).into()
}
pub fn lca(ids: &[String]) -> String {
    let Some(mut prefix) = ids.first().and_then(|s| parse_id(s)) else {
        return String::new();
    };
    for id in &ids[1..] {
        let Some(p) = parse_id(id) else {
            return String::new();
        };
        prefix.truncate(prefix.iter().zip(&p).take_while(|(a, b)| a == b).count());
    }
    format_id(&prefix)
}
pub fn mount_parent(ids: &[String], policy: &str) -> String {
    match policy {
        "first_quote" => ids.first().cloned().unwrap_or_default(),
        "last_quote" => ids.last().cloned().unwrap_or_default(),
        _ => lca(ids),
    }
}
pub fn next_child_id<'a>(parent: &str, ids: impl IntoIterator<Item = &'a str>) -> Result<String> {
    let p = if parent.is_empty() {
        vec![]
    } else {
        parse_id(parent).context("invalid parent ID")?
    };
    let mut max = 0;
    for id in ids {
        if let Some(n) = parse_id(id) {
            if n.len() == p.len() + 1 && n.starts_with(&p) {
                max = max.max(n[p.len()]);
            }
        }
    }
    let next = max.checked_add(1).context("node number exhausted")?;
    Ok(if parent.is_empty() {
        next.to_string()
    } else {
        format!("{parent}.{next}")
    })
}
pub fn filename_id(stem: &str) -> Option<String> {
    let id = stem.split_whitespace().next()?;
    parse_id(id).map(|_| id.to_string())
}
pub fn frontmatter_id(text: &str) -> Option<String> {
    let header = text
        .strip_prefix("---\r\n")
        .or_else(|| text.strip_prefix("---\n"))?;
    for line in header.lines() {
        if line == "---" {
            break;
        }
        if let Some(v) = line.strip_prefix("node_id:") {
            let id = v.trim().trim_matches(['\'', '"']);
            return parse_id(id).map(|_| id.to_string());
        }
    }
    None
}
pub fn scan_node_files(dir: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut primary = BTreeMap::new();
    let mut secondary = BTreeMap::new();
    if !dir.exists() {
        return Ok(primary);
    }
    for entry in std::fs::read_dir(dir)? {
        let e = entry?;
        let p = e.path();
        if !e.file_type()?.is_file() || p.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if stem.starts_with(['.', '_']) {
            continue;
        }
        if let Some(id) = filename_id(stem) {
            if primary.insert(id.clone(), p.clone()).is_some() {
                bail!("duplicate node ID {id}");
            }
        } else if let Some(id) = frontmatter_id(&std::fs::read_to_string(&p)?) {
            if secondary.insert(id.clone(), p).is_some() {
                bail!("duplicate frontmatter ID {id}");
            }
        }
    }
    for (id, p) in secondary {
        if primary.insert(id.clone(), p).is_some() {
            bail!("duplicate node ID {id}");
        }
    }
    Ok(primary)
}
pub fn resolve_node_file(dir: &Path, id: &str) -> Option<PathBuf> {
    scan_node_files(dir)
        .ok()?
        .remove(id)
        .or_else(|| resolve_frontmatter_file(dir, id).ok().flatten())
}
pub fn resolve_frontmatter_file(dir: &Path, id: &str) -> Result<Option<PathBuf>> {
    let mut found = None;
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        if !e.file_type()?.is_file() || p.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        if frontmatter_id(&std::fs::read_to_string(&p)?).as_deref() == Some(id) {
            if found.is_some() {
                bail!("duplicate frontmatter ID {id}");
            }
            found = Some(p);
        }
    }
    Ok(found)
}
pub fn validate_title(title: &str) -> Result<()> {
    if title
        .chars()
        .any(|c| c.is_control() || "\\/:*?\"<>|[]#^".contains(c))
        || title.ends_with(['.', ' '])
    {
        bail!("title contains invalid filename/link characters");
    }
    if title.len() > 180 {
        bail!("title is too long");
    }
    Ok(())
}
