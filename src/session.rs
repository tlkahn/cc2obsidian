use serde::Deserialize;

/// A parsed session: metadata + ordered messages.
#[derive(Debug, Default)]
pub struct Session {
    pub summary: Option<String>,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone)]
pub struct Message {
    pub role: Role,
    pub timestamp: Option<String>,
    pub content: Vec<ContentBlock>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone)]
pub enum ContentBlock {
    Text(String),
    Thinking(String),
    ToolUse {
        name: String,
        input: serde_json::Value,
    },
    ToolResult {
        content: String,
        is_error: bool,
    },
    Image {
        media_type: String,
        data: String, // base64
    },
}

// --- Raw deserialization types ---

#[derive(Deserialize)]
struct RawLine {
    #[serde(rename = "type")]
    line_type: Option<String>,
    #[serde(default)]
    message: Option<RawMessage>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(rename = "gitBranch", default)]
    git_branch: Option<String>,
    #[serde(rename = "isMeta", default)]
    is_meta: Option<bool>,
    #[serde(rename = "isCompactSummary", default)]
    is_compact_summary: Option<bool>,
    #[serde(default)]
    timestamp: Option<String>,
}

#[derive(Deserialize)]
struct RawMessage {
    role: Option<String>,
    content: Option<RawContent>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawContent {
    Text(String),
    Blocks(Vec<RawContentBlock>),
}

#[derive(Deserialize)]
struct RawContentBlock {
    #[serde(rename = "type")]
    block_type: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    thinking: Option<String>,
    // tool_use fields
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    input: Option<serde_json::Value>,
    // tool_result fields
    #[serde(default)]
    content: Option<RawToolResultContent>,
    #[serde(default)]
    is_error: Option<bool>,
    #[serde(rename = "tool_use_id", default)]
    _tool_use_id: Option<String>,
    // image fields
    #[serde(default)]
    source: Option<RawImageSource>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawToolResultContent {
    Text(String),
    Blocks(Vec<RawToolResultBlock>),
}

#[derive(Deserialize)]
struct RawToolResultBlock {
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct RawImageSource {
    #[serde(rename = "type", default)]
    _source_type: Option<String>,
    #[serde(default)]
    media_type: Option<String>,
    #[serde(default)]
    data: Option<String>,
}

fn parse_content_blocks(raw: &RawContent) -> Vec<ContentBlock> {
    match raw {
        RawContent::Text(s) => vec![ContentBlock::Text(s.clone())],
        RawContent::Blocks(blocks) => blocks
            .iter()
            .filter_map(|b| {
                match b.block_type.as_deref() {
                    Some("text") => {
                        Some(ContentBlock::Text(b.text.clone().unwrap_or_default()))
                    }
                    Some("thinking") => {
                        let text = b.thinking.as_deref().or(b.text.as_deref()).unwrap_or("");
                        if text.is_empty() {
                            None // skip empty thinking blocks (signature-only)
                        } else {
                            Some(ContentBlock::Thinking(text.to_string()))
                        }
                    }
                    Some("tool_use") => Some(ContentBlock::ToolUse {
                        name: b.name.clone().unwrap_or_else(|| "Unknown".to_string()),
                        input: b.input.clone().unwrap_or(serde_json::Value::Null),
                    }),
                    Some("tool_result") => {
                        let content_text = match &b.content {
                            Some(RawToolResultContent::Text(s)) => s.clone(),
                            Some(RawToolResultContent::Blocks(blocks)) => blocks
                                .iter()
                                .filter_map(|rb| rb.text.as_ref())
                                .cloned()
                                .collect::<Vec<_>>()
                                .join("\n"),
                            None => String::new(),
                        };
                        Some(ContentBlock::ToolResult {
                            content: content_text,
                            is_error: b.is_error.unwrap_or(false),
                        })
                    }
                    Some("image") => {
                        if let Some(src) = &b.source {
                            Some(ContentBlock::Image {
                                media_type: src.media_type.clone().unwrap_or_else(|| "image/png".to_string()),
                                data: src.data.clone().unwrap_or_default(),
                            })
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            })
            .collect(),
    }
}

/// Parse a full session from JSONL content.
pub fn parse_session(content: &str) -> Session {
    let mut session = Session::default();
    let mut first_user_seen = false;

    for (line_num, line) in content.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let raw: RawLine = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Warning: skipping malformed line {}: {e}", line_num + 1);
                continue;
            }
        };

        match raw.line_type.as_deref() {
            Some("summary") => {
                if session.summary.is_none() {
                    session.summary = raw.summary;
                }
            }
            Some("user") => {
                // Skip meta / compact summary lines
                if raw.is_meta.unwrap_or(false) || raw.is_compact_summary.unwrap_or(false) {
                    continue;
                }

                // Extract cwd/branch from first user message
                if !first_user_seen {
                    session.cwd = raw.cwd.clone();
                    session.git_branch = raw.git_branch.clone();
                    first_user_seen = true;
                }

                if let Some(ref msg) = raw.message {
                    if msg.role.as_deref() == Some("user") {
                        if let Some(ref content) = msg.content {
                            let blocks = parse_content_blocks(content);
                            if !blocks.is_empty() {
                                session.messages.push(Message {
                                    role: Role::User,
                                    timestamp: raw.timestamp.clone(),
                                    content: blocks,
                                });
                            }
                        }
                    }
                }
            }
            Some("assistant") => {
                if let Some(ref msg) = raw.message {
                    if msg.role.as_deref() == Some("assistant") {
                        if let Some(ref content) = msg.content {
                            let blocks = parse_content_blocks(content);
                            if !blocks.is_empty() {
                                session.messages.push(Message {
                                    role: Role::Assistant,
                                    timestamp: raw.timestamp.clone(),
                                    content: blocks,
                                });
                            }
                        }
                    }
                }
            }
            // Skip file-history-snapshot, progress, system, etc.
            _ => {}
        }
    }

    session
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_summary() {
        let jsonl = r#"{"type":"summary","summary":"Test session about Rust"}"#;
        let session = parse_session(jsonl);
        assert_eq!(session.summary.as_deref(), Some("Test session about Rust"));
    }

    #[test]
    fn test_parse_user_string_content() {
        let jsonl = r#"{"type":"user","message":{"role":"user","content":"Hello world"},"cwd":"/home/user","gitBranch":"main","timestamp":"2026-03-12T10:00:00Z"}"#;
        let session = parse_session(jsonl);
        assert_eq!(session.messages.len(), 1);
        assert_eq!(session.messages[0].role, Role::User);
        assert_eq!(session.cwd.as_deref(), Some("/home/user"));
        assert_eq!(session.git_branch.as_deref(), Some("main"));
        match &session.messages[0].content[0] {
            ContentBlock::Text(t) => assert_eq!(t, "Hello world"),
            _ => panic!("Expected text block"),
        }
    }

    #[test]
    fn test_parse_user_array_content() {
        let jsonl = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_123","content":"file contents here"}]},"timestamp":"2026-03-12T10:00:00Z"}"#;
        let session = parse_session(jsonl);
        assert_eq!(session.messages.len(), 1);
        match &session.messages[0].content[0] {
            ContentBlock::ToolResult { content, is_error } => {
                assert_eq!(content, "file contents here");
                assert!(!is_error);
            }
            _ => panic!("Expected tool_result block"),
        }
    }

    #[test]
    fn test_parse_assistant_with_content_blocks() {
        let jsonl = concat!(
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"Let me think..."}]},"timestamp":"2026-03-12T10:00:00Z"}"#,
            "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Here is the answer."}]},"timestamp":"2026-03-12T10:00:01Z"}"#,
            "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","name":"Bash","input":{"command":"ls -la"}}]},"timestamp":"2026-03-12T10:00:02Z"}"#,
        );
        let session = parse_session(jsonl);
        assert_eq!(session.messages.len(), 3);
        match &session.messages[0].content[0] {
            ContentBlock::Thinking(t) => assert_eq!(t, "Let me think..."),
            _ => panic!("Expected thinking block"),
        }
        match &session.messages[1].content[0] {
            ContentBlock::Text(t) => assert_eq!(t, "Here is the answer."),
            _ => panic!("Expected text block"),
        }
        match &session.messages[2].content[0] {
            ContentBlock::ToolUse { name, input } => {
                assert_eq!(name, "Bash");
                assert_eq!(input["command"], "ls -la");
            }
            _ => panic!("Expected tool_use block"),
        }
    }

    #[test]
    fn test_skip_non_message_types() {
        let jsonl = concat!(
            r#"{"type":"file-history-snapshot","snapshot":{}}"#, "\n",
            r#"{"type":"progress","data":{}}"#, "\n",
            r#"{"type":"system","subtype":"turn_duration"}"#, "\n",
            r#"{"type":"user","message":{"role":"user","content":"real message"},"timestamp":"2026-03-12T10:00:00Z"}"#,
        );
        let session = parse_session(jsonl);
        assert_eq!(session.messages.len(), 1);
    }

    #[test]
    fn test_skip_compact_summary() {
        let jsonl = r#"{"type":"user","isCompactSummary":true,"message":{"role":"user","content":"Summary text..."},"timestamp":"2026-03-12T10:00:00Z"}"#;
        let session = parse_session(jsonl);
        assert_eq!(session.messages.len(), 0);
    }

    #[test]
    fn test_skip_empty_thinking() {
        let jsonl = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"thinking","thinking":"","signature":"abc123"}]},"timestamp":"2026-03-12T10:00:00Z"}"#;
        let session = parse_session(jsonl);
        assert_eq!(session.messages.len(), 0); // empty thinking gets filtered, no blocks remain
    }

    #[test]
    fn test_malformed_line_skipped() {
        let jsonl = concat!(
            "not valid json\n",
            r#"{"type":"user","message":{"role":"user","content":"valid"},"timestamp":"2026-03-12T10:00:00Z"}"#,
        );
        let session = parse_session(jsonl);
        assert_eq!(session.messages.len(), 1);
    }

    #[test]
    fn test_tool_result_error() {
        let jsonl = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"Error: file not found","is_error":true}]},"timestamp":"2026-03-12T10:00:00Z"}"#;
        let session = parse_session(jsonl);
        match &session.messages[0].content[0] {
            ContentBlock::ToolResult { content, is_error } => {
                assert_eq!(content, "Error: file not found");
                assert!(is_error);
            }
            _ => panic!("Expected tool_result"),
        }
    }
}
