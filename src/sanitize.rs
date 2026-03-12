use regex::Regex;
use std::sync::LazyLock;

static ANSI_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*[a-zA-Z]").unwrap());

/// Remove ANSI escape sequences from text.
pub fn strip_ansi(s: &str) -> String {
    ANSI_RE.replace_all(s, "").into_owned()
}

/// Remove control characters except \n and \t.
pub fn strip_control_chars(s: &str) -> String {
    s.chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

/// Convert text to a URL/filename-safe slug.
/// Lowercase, non-alphanumeric → `-`, collapse runs, trim dashes, max 60 chars.
pub fn slugify(s: &str) -> String {
    let s: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    // Collapse consecutive dashes
    let mut result = String::new();
    let mut prev_dash = false;
    for c in s.chars() {
        if c == '-' {
            if !prev_dash {
                result.push('-');
            }
            prev_dash = true;
        } else {
            result.push(c);
            prev_dash = false;
        }
    }
    let trimmed = result.trim_matches('-');
    if trimmed.chars().count() > 60 {
        // Find a clean break point
        let truncated: String = trimmed.chars().take(60).collect();
        truncated.trim_end_matches('-').to_string()
    } else {
        trimmed.to_string()
    }
}

/// Truncate a line to max_chars, appending a source reference.
pub fn truncate_line(line: &str, max_chars: usize, file: &str, row: usize, col: usize) -> String {
    if line.chars().count() <= max_chars {
        line.to_string()
    } else {
        let truncated: String = line.chars().take(max_chars).collect();
        format!(
            "{truncated}... (truncated — see {file}:{row}:{col})",
        )
    }
}

/// Decode base64 image data and write to the specified path. Creates parent dirs.
pub fn save_image(
    base64_data: &str,
    output_path: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    use base64::Engine;
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let decoded = base64::engine::general_purpose::STANDARD.decode(base64_data)?;
    std::fs::write(output_path, decoded)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_ansi() {
        assert_eq!(strip_ansi("\x1b[31mhello\x1b[0m"), "hello");
        assert_eq!(strip_ansi("no escapes here"), "no escapes here");
        assert_eq!(strip_ansi("\x1b[1;32mgreen\x1b[0m"), "green");
        assert_eq!(strip_ansi(""), "");
    }

    #[test]
    fn test_strip_control_chars() {
        assert_eq!(strip_control_chars("hello\x00world"), "helloworld");
        assert_eq!(strip_control_chars("keep\nnewlines\tand\ttabs"), "keep\nnewlines\tand\ttabs");
        assert_eq!(strip_control_chars("\x01\x02\x03"), "");
        assert_eq!(strip_control_chars("clean"), "clean");
    }

    #[test]
    fn test_slugify() {
        assert_eq!(slugify("Hello World"), "hello-world");
        assert_eq!(slugify("  spaces  "), "spaces");
        assert_eq!(slugify("foo--bar"), "foo-bar");
        assert_eq!(slugify("CamelCase Test!"), "camelcase-test");
        assert_eq!(slugify(""), "");
        // Max 60 chars
        let long = "a".repeat(80);
        assert!(slugify(&long).chars().count() <= 60);
        // Unicode: CJK chars are alphanumeric, should not panic
        let cjk = "社字的解释".repeat(20);
        assert!(slugify(&cjk).chars().count() <= 60);
    }

    #[test]
    fn test_truncate_line() {
        assert_eq!(
            truncate_line("short", 500, "file.rs", 1, 0),
            "short"
        );
        let long = "x".repeat(600);
        let result = truncate_line(&long, 500, "file.rs", 10, 5);
        assert!(result.contains("... (truncated — see file.rs:10:5)"));
        assert!(result.starts_with(&"x".repeat(500)));
        // Unicode: Devanagari chars (3 bytes each), should not panic
        let devanagari = "देवनागरी".repeat(100);
        let result = truncate_line(&devanagari, 20, "file.rs", 1, 0);
        assert_eq!(result.chars().take_while(|&c| c != '.').count(), 20);
        assert!(result.contains("... (truncated"));
    }

    #[test]
    fn test_save_image() {
        let dir = std::env::temp_dir().join("cc2obsidian_test_images");
        let path = dir.join("test.png");
        // base64 of "PNG_DATA"
        let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b"PNG_DATA");
        save_image(&b64, &path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"PNG_DATA");
        // cleanup
        let _ = std::fs::remove_dir_all(&dir);
    }
}
