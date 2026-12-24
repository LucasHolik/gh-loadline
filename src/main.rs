//! Loadline keeps the documents that AI coding agents rely on small, linked
//! and current.

use clap::Parser;

/// Keeps the documents that AI coding agents rely on small, linked and current.
#[derive(Parser)]
#[command(version)]
struct Cli {}

fn main() {
    Cli::parse();
}
