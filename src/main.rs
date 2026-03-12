mod discover;
mod render;
mod sanitize;
mod session;

use clap::Parser;
use std::io::{self, Read as IoRead};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "cc2obsidian", about = "Convert Claude Code sessions to Obsidian notes")]
struct Cli {
    /// Path to .jsonl session file. Omit for interactive picker. Use '-' for stdin.
    file: Option<String>,

    /// Vault directory
    #[arg(short, long, env = "OBSIDIAN_VAULT_DIR")]
    output_dir: Option<PathBuf>,

    /// Output filename (without .md)
    #[arg(short, long)]
    name: Option<String>,

    /// Print markdown to stdout instead of writing
    #[arg(long)]
    dry_run: bool,

    /// Max sessions in picker
    #[arg(long, default_value = "15")]
    limit: usize,

    /// Suppress non-error output
    #[arg(short, long)]
    quiet: bool,
}

fn default_vault_dir() -> PathBuf {
    dirs::home_dir()
        .expect("Cannot determine home directory")
        .join("Documents")
        .join("Ekuro")
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let vault_dir = cli.output_dir.unwrap_or_else(default_vault_dir);

    let jsonl_content = match cli.file.as_deref() {
        Some("-") => {
            let mut buf = String::new();
            io::stdin().read_to_string(&mut buf)?;
            buf
        }
        Some(path) => std::fs::read_to_string(path)?,
        None => {
            let sessions = discover::discover_sessions(cli.limit)?;
            if sessions.is_empty() {
                return Err("No sessions found".into());
            }
            let selected = discover::pick_session(&sessions)?;
            if !cli.quiet {
                eprintln!("Selected: {}", selected.path.display());
            }
            std::fs::read_to_string(&selected.path)?
        }
    };

    let session = session::parse_session(&jsonl_content);

    let article_name = cli.name.unwrap_or_else(|| render::output_filename(&session));
    let markdown = render::render_session(&session, &article_name, &vault_dir);

    if cli.dry_run {
        print!("{markdown}");
    } else {
        let out_path = vault_dir.join(format!("{article_name}.md"));
        std::fs::write(&out_path, &markdown)?;
        if !cli.quiet {
            eprintln!("Wrote {}", out_path.display());
        }
    }

    Ok(())
}
