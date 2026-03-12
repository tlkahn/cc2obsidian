# cc2obsidian

Convert Claude Code session files (JSONL) into Obsidian-flavored Markdown notes.

## Install

```bash
cd cc2obsidian
cargo install --path .
```

Or run directly:

```bash
cargo run -- [OPTIONS] [FILE]
```

## Usage

```
cc2obsidian [OPTIONS] [FILE]

Arguments:
  [FILE]    Path to .jsonl session file. Omit for interactive picker. Use '-' for stdin.

Options:
  -o, --output-dir <DIR>   Vault directory [env: OBSIDIAN_VAULT_DIR] [default: ~/Documents/Ekuro]
  -n, --name <NAME>        Output filename (without .md)
  --dry-run                Print markdown to stdout instead of writing
  --limit <N>              Max sessions in picker [default: 15]
  -q, --quiet              Suppress non-error output
```

### Examples

```bash
# Interactive picker — browse recent sessions
cc2obsidian

# Convert a specific session
cc2obsidian ~/.claude/projects/-Users-me-myproject/abc123.jsonl

# Preview without writing
cc2obsidian --dry-run session.jsonl

# Pipe from stdin
cat session.jsonl | cc2obsidian -

# Custom output location and filename
cc2obsidian -o ~/my-vault -n "my-session" session.jsonl
```

## Output format

Each session becomes a single `.md` file with:

- **YAML frontmatter** — title, created date, tags (`session`, `claude-code`), project path, git branch
- **User messages** — `> [!user]` callouts with timestamp
- **Assistant text** — plain markdown with `---` separators
- **Thinking blocks** — `> [!thinking]` callouts (collapsed by default)
- **Tool calls** — `> [!tool]` callouts with syntax-highlighted code blocks
  - `Bash` — shows command in a bash code block
  - `Read` — shows just the file path
  - `Write` — shows file path and content
  - `Edit` — shows file path with old/new diffs
  - Other tools — shows JSON input
- **Tool results** — `> [!result]` callouts (or `> [!error]` for errors)
- **Images** — decoded from base64, saved to `<vault>/assets/images/<article>/`, embedded as `![[image-N.ext]]`

### Filename pattern

```
YYYY-MM-DD session-SLUG.md
```

Date comes from the first user message timestamp. Slug is derived from the session summary or first user message (max 60 chars).

## Session discovery

When run without a file argument, cc2obsidian walks `~/.claude/projects/**/*.jsonl` (skipping `agent-*` files), extracts a summary from each, sorts by modification time, and presents an interactive picker.

## Sanitization

- ANSI escape sequences are stripped from all output
- Control characters (except `\n`, `\t`) are removed
- Lines over 500 characters in code blocks are truncated with a source reference
- Tool results over 50 lines are truncated with a line count

## Development

```bash
cargo test          # run all 35 tests
cargo build         # debug build
cargo build -r      # release build
```
