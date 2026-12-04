//! Traverse one immutable snapshot, excluding embedded views and editor contents.
use anyhow::{ensure, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Document,
    Editable,
    Text,
    Button,
    Rail,
    Other,
}

pub trait Node: Clone {
    fn kind(&self) -> Result<Kind>;
    fn children(&self) -> Result<Vec<Self>>;
}

pub fn source_elements<N: Node>(root: N) -> Result<Vec<N>> {
    let mut stack = vec![(root, 0usize)];
    let mut texts = vec![];
    let mut count = 0;
    while let Some((node, depth)) = stack.pop() {
        count += 1;
        ensure!(
            count <= 16000 && depth <= 90,
            "native text exceeds observation budget"
        );
        let kind = node.kind()?;
        if depth > 0 && kind == Kind::Document {
            continue;
        }
        if matches!(
            kind,
            Kind::Text | Kind::Button | Kind::Editable | Kind::Rail
        ) {
            texts.push(node.clone());
        }
        if kind == Kind::Editable {
            continue;
        }
        let children = node.children()?;
        ensure!(
            children.len() + stack.len() <= 16000 - count,
            "native text exceeds observation budget"
        );
        stack.extend(children.into_iter().rev().map(|child| (child, depth + 1)));
    }
    Ok(texts)
}

/// Inputs are already normalized, native-only text leaves in document order.
/// A complete first user leaf is required; assistant copies and partial quotes
/// cannot identify a source question. Missing history is distinct from ambiguity.
pub fn unique_user_question_index(
    entries: &[(bool, String)],
    question: &str,
) -> Result<Option<usize>> {
    let (mut in_user, mut first) = (false, false);
    let mut found = None;
    for (index, (heading, text)) in entries.iter().enumerate() {
        if *heading && ["You said", "Agent said"].contains(&text.as_str()) {
            in_user = text == "You said";
            first = in_user;
            continue;
        }
        if !in_user || text.is_empty() {
            continue;
        }
        if first && text == question {
            ensure!(found.is_none(), "native source question is ambiguous");
            found = Some(index);
        }
        first = false;
    }
    Ok(found)
}

pub fn older_message_counts(label: &str) -> Option<(usize, usize)> {
    let (shown, total) = label
        .strip_prefix("Load older messages, showing ")?
        .split_once(" of ")?;
    let (shown, total) = (shown.parse().ok()?, total.parse().ok()?);
    (shown > 0 && shown < total).then_some((shown, total))
}

pub fn history_advanced(previous: &str, current: &str) -> bool {
    let Some((old, total)) = older_message_counts(previous) else {
        return false;
    };
    let count = current
        .strip_prefix("Load older messages, showing ")
        .or_else(|| current.strip_prefix("No more older messages, showing "))
        .and_then(|label| label.split_once(" of "))
        .and_then(|(shown, total)| shown.parse::<usize>().ok().zip(total.parse::<usize>().ok()));
    count.is_some_and(|(shown, now_total)| now_total == total && shown > old && shown <= total)
}
