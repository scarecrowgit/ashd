//! `cargo xtask <task>` — verification tooling (owner: verification).
//!
//! - `nested [-- cmd…]`: start the headless sway → niri session
//!   (`xtask/scripts/nested-session.sh`), run rice-shell in it.
//! - `shot-check <page>`: screenshot the nested session and compare regions against the
//!   reference geometry in docs/design/pages.
//!
//! M0: stub.

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "xtask")]
struct Args {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Run a command in the headless nested niri session.
    Nested {
        #[arg(trailing_var_arg = true)]
        cmd: Vec<String>,
    },
    /// Compare a nested-session screenshot with a design page.
    ShotCheck { page: String },
}

fn main() -> anyhow::Result<()> {
    match Args::parse().task {
        Task::Nested { cmd } => anyhow::bail!("xtask nested {cmd:?}: not implemented yet; use xtask/scripts/nested-session.sh"),
        Task::ShotCheck { page } => anyhow::bail!("xtask shot-check {page}: not implemented yet"),
    }
}
