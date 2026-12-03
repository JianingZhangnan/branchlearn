use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaRef {
    pub mime_type: String,
    pub uri: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QuoteInput {
    pub text: String,
    pub hint_node_id: Option<String>,
    pub hint_block_index: Option<usize>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TurnInput {
    pub conversation_id: String,
    pub parent_conversation_id: Option<String>,
    pub user_step: u64,
    pub assistant_step: u64,
    pub created_at: String,
    pub model: String,
    pub question_raw: String,
    pub question_clean: String,
    pub quotes: Vec<QuoteInput>,
    pub media: Vec<MediaRef>,
    pub answer_markdown: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Heading,
    Paragraph,
    DisplayMath,
    List,
    Blockquote,
    Table,
    FencedCode,
    BranchAnchor,
}
#[derive(Debug, Clone)]
pub struct MarkdownBlock {
    pub index: usize,
    pub kind: BlockKind,
    pub start_line: usize,
    pub end_line: usize,
    pub raw_text: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QuoteMatch {
    pub matched: bool,
    pub source_node_id: Option<String>,
    pub block_index: Option<usize>,
    pub block_kind: Option<BlockKind>,
    pub confidence: f32,
    pub quote_text: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InjectedLink {
    pub target_node_id: String,
    pub block_kind: Option<BlockKind>,
    pub confidence: f32,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NodeMeta {
    pub node_id: String,
    pub mount_parent: String,
    pub parent_ids: Vec<String>,
    pub children: Vec<String>,
    pub conversation_id: String,
    pub parent_conversation_id: Option<String>,
    pub user_step: u64,
    pub assistant_step: u64,
    pub question_summary: String,
    pub created_at: String,
    pub injected_links: Vec<InjectedLink>,
    pub match_confidence: f32,
    pub fallback: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConversationState {
    pub parent_conversation_id: Option<String>,
    pub transcript_path: String,
    pub processed_user_steps: Vec<u64>,
    // Allocation hint only: every Hook still parses the transcript in full.
    pub last_transcript_bytes: Option<u64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub schema_version: u32,
    pub topic_name: String,
    pub conversations: BTreeMap<String, ConversationState>,
    pub nodes: BTreeMap<String, NodeMeta>,
    // Stable processing order supports disambiguation even when clocks coincide.
    pub node_order: Vec<String>,
    pub filenames: BTreeMap<String, String>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            schema_version: 1,
            topic_name: String::new(),
            conversations: BTreeMap::new(),
            nodes: BTreeMap::new(),
            node_order: Vec::new(),
            filenames: BTreeMap::new(),
        }
    }
}
