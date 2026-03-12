use crate::sanitize;
use crate::session::{ContentBlock, Message, Role, Session};
use std::path::Path;

const MAX_LINE_LEN: usize = 500;
const MAX_TOOL_RESULT_LINES: usize = 50;

/// Generate the output filename (without .md extension).
pub fn output_filename(session: &Session) -> String {
    let date = session
        .messages
        .first()
        .and_then(|m| m.timestamp.as_deref())
        .and_then(|ts| ts.get(..10))
        .unwrap_or("undated");

    let title_source = session
        .summary
        .as_deref()
        .or_else(|| {
            session.messages.iter().find_map(|m| {
                if m.role == Role::User {
                    m.content.iter().find_map(|b| match b {
                        ContentBlock::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                } else {
                    None
                }
            })
        })
        .unwrap_or("session");

    let slug = sanitize::slugify(title_source);
    format!("{date} session-{slug}")
}

/// Render a full session to Obsidian markdown.
pub fn render_session(session: &Session, article_name: &str, vault_dir: &Path) -> String {
    let mut out = String::new();

    // Frontmatter
    let title = session
        .summary
        .as_deref()
        .or_else(|| {
            session.messages.iter().find_map(|m| {
                if m.role == Role::User {
                    m.content.iter().find_map(|b| match b {
                        ContentBlock::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                } else {
                    None
                }
            })
        })
        .unwrap_or("Session");
    let title_truncated: String = if title.chars().count() > 80 {
        title.chars().take(80).collect()
    } else {
        title.to_string()
    };
    // Escape quotes in title for YAML
    let title_escaped = title_truncated.replace('"', r#"\""#);

    let date = session
        .messages
        .first()
        .and_then(|m| m.timestamp.as_deref())
        .and_then(|ts| ts.get(..10))
        .unwrap_or("unknown");

    out.push_str("---\n");
    out.push_str(&format!("title: \"{title_escaped}\"\n"));
    out.push_str(&format!("created: {date}\n"));
    out.push_str("tags:\n  - session\n  - claude-code\n");
    if let Some(ref cwd) = session.cwd {
        out.push_str(&format!("project: \"{cwd}\"\n"));
    }
    if let Some(ref branch) = session.git_branch {
        out.push_str(&format!("git_branch: \"{branch}\"\n"));
    }
    out.push_str("---\n\n");

    // Render messages
    let mut image_counter: usize = 0;
    for msg in &session.messages {
        render_message(&mut out, msg, article_name, vault_dir, &mut image_counter);
    }

    out
}

fn format_time(timestamp: Option<&str>) -> String {
    // Extract HH:MM from ISO timestamp like "2026-03-12T10:30:00Z"
    timestamp
        .and_then(|ts| ts.get(11..16))
        .unwrap_or("??:??")
        .to_string()
}

fn render_message(
    out: &mut String,
    msg: &Message,
    article_name: &str,
    vault_dir: &Path,
    image_counter: &mut usize,
) {
    let time = format_time(msg.timestamp.as_deref());

    match msg.role {
        Role::User => {
            // Collect text content for the user callout
            for block in &msg.content {
                match block {
                    ContentBlock::Text(text) => {
                        out.push_str(&format!("> [!user]+ **User** — {time}\n"));
                        for line in text.lines() {
                            let cleaned = sanitize::strip_ansi(line);
                            let cleaned = sanitize::strip_control_chars(&cleaned);
                            out.push_str(&format!("> {cleaned}\n"));
                        }
                        out.push('\n');
                    }
                    ContentBlock::ToolResult { content, is_error } => {
                        render_tool_result(out, content, *is_error);
                    }
                    ContentBlock::Image { media_type, data } => {
                        render_image(out, media_type, data, article_name, vault_dir, image_counter);
                    }
                    _ => {}
                }
            }
        }
        Role::Assistant => {
            for block in &msg.content {
                match block {
                    ContentBlock::Text(text) => {
                        out.push_str(&format!("**Assistant** — {time}\n\n"));
                        let cleaned = sanitize::strip_ansi(text);
                        let cleaned = sanitize::strip_control_chars(&cleaned);
                        out.push_str(&cleaned);
                        out.push_str("\n\n---\n\n");
                    }
                    ContentBlock::Thinking(text) => {
                        out.push_str("> [!thinking]- Thinking...\n");
                        for line in text.lines() {
                            let cleaned = sanitize::strip_ansi(line);
                            let cleaned = sanitize::strip_control_chars(&cleaned);
                            out.push_str(&format!("> {cleaned}\n"));
                        }
                        out.push('\n');
                    }
                    ContentBlock::ToolUse { name, input } => {
                        render_tool_use(out, name, input);
                    }
                    ContentBlock::ToolResult { content, is_error } => {
                        render_tool_result(out, content, *is_error);
                    }
                    ContentBlock::Image { media_type, data } => {
                        render_image(out, media_type, data, article_name, vault_dir, image_counter);
                    }
                }
            }
        }
    }
}

fn render_tool_use(out: &mut String, name: &str, input: &serde_json::Value) {
    match name {
        "Bash" => {
            let command = input
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let description = input
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let label = if description.is_empty() {
                format!("`Bash`")
            } else {
                format!("`Bash` — {description}")
            };
            out.push_str(&format!("> [!tool]- {label}\n"));
            out.push_str("> ```bash\n");
            for line in command.lines() {
                let line = sanitize::strip_ansi(line);
                let line = sanitize::strip_control_chars(&line);
                let line = sanitize::truncate_line(&line, MAX_LINE_LEN, "input", 0, 0);
                out.push_str(&format!("> {line}\n"));
            }
            out.push_str("> ```\n\n");
        }
        "Read" => {
            let file_path = input
                .get("file_path")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            out.push_str(&format!("> [!tool]- `Read` — {file_path}\n\n"));
        }
        "Write" => {
            let file_path = input
                .get("file_path")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let content = input
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            out.push_str(&format!("> [!tool]- `Write` — {file_path}\n"));
            out.push_str("> ```\n");
            for line in content.lines().take(MAX_TOOL_RESULT_LINES) {
                let line = sanitize::strip_control_chars(line);
                let line = sanitize::truncate_line(&line, MAX_LINE_LEN, file_path, 0, 0);
                out.push_str(&format!("> {line}\n"));
            }
            let total_lines = content.lines().count();
            if total_lines > MAX_TOOL_RESULT_LINES {
                out.push_str(&format!(
                    "> ... ({} more lines)\n",
                    total_lines - MAX_TOOL_RESULT_LINES
                ));
            }
            out.push_str("> ```\n\n");
        }
        "Edit" => {
            let file_path = input
                .get("file_path")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let old = input
                .get("old_string")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let new = input
                .get("new_string")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            out.push_str(&format!("> [!tool]- `Edit` — {file_path}\n"));
            if !old.is_empty() {
                out.push_str("> Old:\n> ```\n");
                for line in old.lines().take(MAX_TOOL_RESULT_LINES) {
                    let line = sanitize::truncate_line(line, MAX_LINE_LEN, file_path, 0, 0);
                    out.push_str(&format!("> {line}\n"));
                }
                out.push_str("> ```\n");
            }
            if !new.is_empty() {
                out.push_str("> New:\n> ```\n");
                for line in new.lines().take(MAX_TOOL_RESULT_LINES) {
                    let line = sanitize::truncate_line(line, MAX_LINE_LEN, file_path, 0, 0);
                    out.push_str(&format!("> {line}\n"));
                }
                out.push_str("> ```\n");
            }
            out.push('\n');
        }
        _ => {
            // Generic tool
            out.push_str(&format!("> [!tool]- `{name}`\n"));
            if !input.is_null() {
                let json_str = serde_json::to_string_pretty(input).unwrap_or_default();
                out.push_str("> ```json\n");
                for line in json_str.lines() {
                    let line = sanitize::truncate_line(line, MAX_LINE_LEN, "input", 0, 0);
                    out.push_str(&format!("> {line}\n"));
                }
                out.push_str("> ```\n");
            }
            out.push('\n');
        }
    }
}

fn render_tool_result(out: &mut String, content: &str, is_error: bool) {
    let callout = if is_error { "[!error]" } else { "[!result]" };
    let label = if is_error {
        "Error"
    } else {
        "Tool result"
    };
    out.push_str(&format!("> {callout}- {label}\n"));
    out.push_str("> ```\n");
    let lines: Vec<&str> = content.lines().collect();
    let total = lines.len();
    for line in lines.iter().take(MAX_TOOL_RESULT_LINES) {
        let cleaned = sanitize::strip_ansi(line);
        let cleaned = sanitize::strip_control_chars(&cleaned);
        let cleaned = sanitize::truncate_line(&cleaned, MAX_LINE_LEN, "result", 0, 0);
        out.push_str(&format!("> {cleaned}\n"));
    }
    if total > MAX_TOOL_RESULT_LINES {
        out.push_str(&format!("> ... ({} more lines)\n", total - MAX_TOOL_RESULT_LINES));
    }
    out.push_str("> ```\n\n");
}

fn render_image(
    out: &mut String,
    media_type: &str,
    data: &str,
    article_name: &str,
    vault_dir: &Path,
    image_counter: &mut usize,
) {
    *image_counter += 1;
    let ext = match media_type {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        _ => "png",
    };
    let filename = format!("image-{}.{ext}", image_counter);
    let image_dir = vault_dir.join("assets").join("images").join(article_name);
    let image_path = image_dir.join(&filename);

    if let Err(e) = sanitize::save_image(data, &image_path) {
        eprintln!("Warning: failed to save image: {e}");
        out.push_str(&format!("> *Image failed to save: {e}*\n\n"));
    } else {
        out.push_str(&format!("![[{filename}]]\n\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{ContentBlock, Message, Role, Session};

    fn make_session(messages: Vec<Message>) -> Session {
        Session {
            summary: Some("Test session".to_string()),
            cwd: Some("/home/user/project".to_string()),
            git_branch: Some("main".to_string()),
            messages,
        }
    }

    #[test]
    fn test_frontmatter() {
        let session = make_session(vec![Message {
            role: Role::User,
            timestamp: Some("2026-03-12T10:30:00Z".to_string()),
            content: vec![ContentBlock::Text("Hello".to_string())],
        }]);
        let md = render_session(&session, "test-article", Path::new("/tmp/vault"));
        assert!(md.starts_with("---\n"));
        assert!(md.contains("title: \"Test session\""));
        assert!(md.contains("created: 2026-03-12"));
        assert!(md.contains("tags:\n  - session\n  - claude-code"));
        assert!(md.contains("project: \"/home/user/project\""));
        assert!(md.contains("git_branch: \"main\""));
        assert!(md.contains("---\n\n"));
    }

    #[test]
    fn test_frontmatter_unicode_title_truncation() {
        // Summary longer than 80 CJK chars — would panic with byte slicing
        let long_summary = "漢字テスト".repeat(20); // 100 chars
        let session = Session {
            summary: Some(long_summary),
            cwd: Some("/home/user/project".to_string()),
            git_branch: Some("main".to_string()),
            messages: vec![Message {
                role: Role::User,
                timestamp: Some("2026-03-12T10:30:00Z".to_string()),
                content: vec![ContentBlock::Text("Hello".to_string())],
            }],
        };
        let md = render_session(&session, "test-article", Path::new("/tmp/vault"));
        assert!(md.starts_with("---\n"));
        assert!(md.contains("title: \""));
        // Title should be truncated to 80 chars, not panic
        let title_line = md.lines().find(|l| l.starts_with("title:")).unwrap();
        // Remove `title: "` prefix and `"` suffix
        let title_val = &title_line[8..title_line.len() - 1];
        assert_eq!(title_val.chars().count(), 80);
    }

    #[test]
    fn test_user_text() {
        let session = make_session(vec![Message {
            role: Role::User,
            timestamp: Some("2026-03-12T10:30:00Z".to_string()),
            content: vec![ContentBlock::Text("Hello world".to_string())],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> [!user]+ **User** — 10:30"));
        assert!(md.contains("> Hello world"));
    }

    #[test]
    fn test_assistant_text() {
        let session = make_session(vec![Message {
            role: Role::Assistant,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::Text("Here is the answer.".to_string())],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("**Assistant** — 10:31"));
        assert!(md.contains("Here is the answer."));
        assert!(md.contains("---"));
    }

    #[test]
    fn test_thinking_block() {
        let session = make_session(vec![Message {
            role: Role::Assistant,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::Thinking("Let me consider...".to_string())],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> [!thinking]- Thinking..."));
        assert!(md.contains("> Let me consider..."));
    }

    #[test]
    fn test_bash_tool_use() {
        let input = serde_json::json!({
            "command": "ls -la",
            "description": "List files"
        });
        let session = make_session(vec![Message {
            role: Role::Assistant,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::ToolUse {
                name: "Bash".to_string(),
                input,
            }],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> [!tool]- `Bash` — List files"));
        assert!(md.contains("> ```bash"));
        assert!(md.contains("> ls -la"));
    }

    #[test]
    fn test_read_tool_use() {
        let input = serde_json::json!({"file_path": "/home/user/main.rs"});
        let session = make_session(vec![Message {
            role: Role::Assistant,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::ToolUse {
                name: "Read".to_string(),
                input,
            }],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> [!tool]- `Read` — /home/user/main.rs"));
    }

    #[test]
    fn test_write_tool_use() {
        let input = serde_json::json!({
            "file_path": "/home/user/new.rs",
            "content": "fn main() {\n    println!(\"hello\");\n}"
        });
        let session = make_session(vec![Message {
            role: Role::Assistant,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::ToolUse {
                name: "Write".to_string(),
                input,
            }],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> [!tool]- `Write` — /home/user/new.rs"));
        assert!(md.contains("> fn main() {"));
    }

    #[test]
    fn test_edit_tool_use() {
        let input = serde_json::json!({
            "file_path": "/home/user/lib.rs",
            "old_string": "let x = 1;",
            "new_string": "let x = 2;"
        });
        let session = make_session(vec![Message {
            role: Role::Assistant,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::ToolUse {
                name: "Edit".to_string(),
                input,
            }],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> [!tool]- `Edit` — /home/user/lib.rs"));
        assert!(md.contains("> let x = 1;"));
        assert!(md.contains("> let x = 2;"));
    }

    #[test]
    fn test_generic_tool_use() {
        let input = serde_json::json!({"pattern": "*.rs"});
        let session = make_session(vec![Message {
            role: Role::Assistant,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::ToolUse {
                name: "Glob".to_string(),
                input,
            }],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> [!tool]- `Glob`"));
        assert!(md.contains("> ```json"));
    }

    #[test]
    fn test_tool_result() {
        let session = make_session(vec![Message {
            role: Role::User,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::ToolResult {
                content: "file1.rs\nfile2.rs".to_string(),
                is_error: false,
            }],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> [!result]- Tool result"));
        assert!(md.contains("> file1.rs"));
    }

    #[test]
    fn test_tool_result_error() {
        let session = make_session(vec![Message {
            role: Role::User,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::ToolResult {
                content: "Error: not found".to_string(),
                is_error: true,
            }],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> [!error]- Error"));
    }

    #[test]
    fn test_tool_result_truncation() {
        let long_content: String = (0..100).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        let session = make_session(vec![Message {
            role: Role::User,
            timestamp: Some("2026-03-12T10:31:00Z".to_string()),
            content: vec![ContentBlock::ToolResult {
                content: long_content,
                is_error: false,
            }],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> ... (50 more lines)"));
    }

    #[test]
    fn test_output_filename() {
        let session = Session {
            summary: Some("Implement feature X".to_string()),
            cwd: None,
            git_branch: None,
            messages: vec![Message {
                role: Role::User,
                timestamp: Some("2026-03-12T10:30:00Z".to_string()),
                content: vec![ContentBlock::Text("hello".to_string())],
            }],
        };
        let name = output_filename(&session);
        assert_eq!(name, "2026-03-12 session-implement-feature-x");
    }

    #[test]
    fn test_output_filename_no_summary() {
        let session = Session {
            summary: None,
            cwd: None,
            git_branch: None,
            messages: vec![Message {
                role: Role::User,
                timestamp: Some("2026-03-12T10:30:00Z".to_string()),
                content: vec![ContentBlock::Text("Fix the bug in parser".to_string())],
            }],
        };
        let name = output_filename(&session);
        assert_eq!(name, "2026-03-12 session-fix-the-bug-in-parser");
    }

    #[test]
    fn test_ansi_stripped_in_output() {
        let session = make_session(vec![Message {
            role: Role::User,
            timestamp: Some("2026-03-12T10:30:00Z".to_string()),
            content: vec![ContentBlock::Text("\x1b[31mred text\x1b[0m".to_string())],
        }]);
        let md = render_session(&session, "test", Path::new("/tmp/vault"));
        assert!(md.contains("> red text"));
        assert!(!md.contains("\x1b"));
    }
}
