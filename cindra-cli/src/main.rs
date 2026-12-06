//! The `cindra` command.
//!
//! ```text
//! cindra check [MARKUP]... [--src DIR]   compile screens and print their errors
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "cindra", version, about = "Tools for Cindra apps")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compile screens and print their errors as `file:line:column: message`
    Check {
        /// The HTML files
        #[arg(default_value = "ui/index.html")]
        markup: Vec<PathBuf>,
        /// The folder with the Rust source that declares the app's state
        #[arg(long, default_value = "src")]
        src: PathBuf,
    },
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Check { markup, src } => check(&markup, &src),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// Checks every file, so one run shows all the mistakes.
fn check(files: &[PathBuf], src: &Path) -> Result<(), String> {
    let (table, _) = cindra_compiler::table_from_project(None, src)
        .map_err(|error| format!("{}: {error}", src.display()))?;
    let mut failed = 0;
    for file in files {
        let result = fs::read_to_string(file)
            .map_err(|error| format!("cannot read {}: {error}", file.display()))
            .and_then(|text| {
                cindra_compiler::compile(&text, &table)
                    .map_err(|error| format!("{}:{error}", file.display()))
            });
        match result {
            Ok(_) => println!("{}: ok", file.display()),
            Err(message) => {
                eprintln!("{message}");
                failed += 1;
            }
        }
    }
    match failed {
        0 => Ok(()),
        1 => Err("1 screen failed".into()),
        n => Err(format!("{n} screens failed")),
    }
}
