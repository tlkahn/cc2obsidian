use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A discovered session file with metadata.
pub struct SessionEntry {
    pub path: PathBuf,
    pub summary: String,
    pub mtime: SystemTime,
    pub size_kb: u64,
}

/// Discover session .jsonl files under ~/.claude/projects/.
pub fn discover_sessions(limit: usize) -> Result<Vec<SessionEntry>, Box<dyn std::error::Error>> {
    let claude_dir = dirs::home_dir()
        .ok_or("Cannot determine home directory")?
        .join(".claude")
        .join("projects");

    if !claude_dir.exists() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    walk_sessions(&claude_dir, &mut entries)?;

    // Sort by mtime descending
    entries.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    entries.truncate(limit);

    Ok(entries)
}

fn walk_sessions(dir: &Path, entries: &mut Vec<SessionEntry>) -> Result<(), Box<dyn std::error::Error>> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk_sessions(&path, entries)?;
        } else if let Some(ext) = path.extension() {
            if ext == "jsonl" {
                // Skip agent files
                if let Some(name) = path.file_stem().and_then(|s| s.to_str()) {
                    if name.starts_with("agent-") {
                        continue;
                    }
                }

                let metadata = std::fs::metadata(&path)?;
                let mtime = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let size_kb = metadata.len() / 1024;

                let summary = extract_summary(&path).unwrap_or_else(|| "(no summary)".to_string());

                entries.push(SessionEntry {
                    path,
                    summary,
                    mtime,
                    size_kb,
                });
            }
        }
    }
    Ok(())
}

/// Extract summary from first summary line, or first non-meta user message.
fn extract_summary(path: &Path) -> Option<String> {
    use std::io::BufRead;
    let file = std::fs::File::open(path).ok()?;
    let reader = std::io::BufReader::new(file);

    for line in reader.lines().take(200) {
        let line = line.ok()?;
        let val: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        match val.get("type").and_then(|v| v.as_str()) {
            Some("summary") => {
                if let Some(s) = val.get("summary").and_then(|v| v.as_str()) {
                    let s = s.trim();
                    if !s.is_empty() {
                        return Some(truncate_summary(s));
                    }
                }
            }
            Some("user") => {
                // Skip meta/compact summary
                if val.get("isMeta").and_then(|v| v.as_bool()).unwrap_or(false) {
                    continue;
                }
                if val
                    .get("isCompactSummary")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    continue;
                }

                if let Some(msg) = val.get("message") {
                    if let Some(content) = msg.get("content") {
                        let text = match content {
                            serde_json::Value::String(s) => Some(s.clone()),
                            serde_json::Value::Array(blocks) => blocks.iter().find_map(|b| {
                                if b.get("type").and_then(|v| v.as_str()) == Some("text") {
                                    b.get("text").and_then(|v| v.as_str()).map(String::from)
                                } else {
                                    None
                                }
                            }),
                            _ => None,
                        };
                        if let Some(t) = text {
                            let t = t.trim();
                            if !t.is_empty() {
                                return Some(truncate_summary(t));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    None
}

fn truncate_summary(s: &str) -> String {
    // Take first line, max 80 chars
    let first_line = s.lines().next().unwrap_or(s);
    if first_line.chars().count() > 80 {
        let truncated: String = first_line.chars().take(77).collect();
        format!("{truncated}...")
    } else {
        first_line.to_string()
    }
}

/// Show interactive picker and return selected session.
pub fn pick_session(sessions: &[SessionEntry]) -> Result<&SessionEntry, Box<dyn std::error::Error>> {
    use chrono::{DateTime, Utc};

    let options: Vec<String> = sessions
        .iter()
        .map(|s| {
            let dt: DateTime<Utc> = s.mtime.into();
            let date_str = dt.format("%Y-%m-%d %H:%M").to_string();
            format!("{date_str}  {:>4} KB  {}", s.size_kb, s.summary)
        })
        .collect();

    let selection = inquire::Select::new("Select a session:", options)
        .prompt()
        .map_err(|e| format!("Selection cancelled: {e}"))?;

    // Find index by matching the displayed string
    let idx = sessions
        .iter()
        .enumerate()
        .find_map(|(i, s)| {
            let dt: DateTime<Utc> = s.mtime.into();
            let date_str = dt.format("%Y-%m-%d %H:%M").to_string();
            let label = format!("{date_str}  {:>4} KB  {}", s.size_kb, s.summary);
            if label == selection {
                Some(i)
            } else {
                None
            }
        })
        .unwrap_or(0);

    Ok(&sessions[idx])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_summary_short() {
        assert_eq!(truncate_summary("Hello world"), "Hello world");
    }

    #[test]
    fn test_truncate_summary_long() {
        let long = "a".repeat(100);
        let result = truncate_summary(&long);
        assert_eq!(result.chars().count(), 80); // 77 + "..."
        assert!(result.ends_with("..."));
    }

    #[test]
    fn test_truncate_summary_unicode() {
        // 100 CJK chars — each is 3 bytes, would panic with byte slicing
        let cjk = "社字的解释汉典释义辞海说文".repeat(10);
        let result = truncate_summary(&cjk);
        assert_eq!(result.chars().count(), 80); // 77 + "..."
        assert!(result.ends_with("..."));
    }

    #[test]
    fn test_truncate_summary_multiline() {
        assert_eq!(truncate_summary("first line\nsecond line"), "first line");
    }

    #[test]
    fn test_extract_summary_from_summary_line() {
        let dir = std::env::temp_dir().join("cc2obsidian_test_discover");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"summary","summary":"My test session"}
{"type":"user","message":{"role":"user","content":"Hello"},"timestamp":"2026-03-12T10:00:00Z"}
"#,
        )
        .unwrap();
        assert_eq!(extract_summary(&path), Some("My test session".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_extract_summary_from_user_message() {
        let dir = std::env::temp_dir().join("cc2obsidian_test_discover2");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"file-history-snapshot","snapshot":{}}
{"type":"user","message":{"role":"user","content":"Fix the parser bug"},"timestamp":"2026-03-12T10:00:00Z"}
"#,
        )
        .unwrap();
        assert_eq!(
            extract_summary(&path),
            Some("Fix the parser bug".to_string())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_extract_summary_skips_compact_summary() {
        let dir = std::env::temp_dir().join("cc2obsidian_test_discover3");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.jsonl");
        std::fs::write(
            &path,
            r#"{"type":"user","isCompactSummary":true,"message":{"role":"user","content":"This is a continuation..."},"timestamp":"2026-03-12T10:00:00Z"}
{"type":"user","message":{"role":"user","content":"Real first message"},"timestamp":"2026-03-12T10:01:00Z"}
"#,
        )
        .unwrap();
        assert_eq!(
            extract_summary(&path),
            Some("Real first message".to_string())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
