use clap::Parser;
use omnipal_core::config::Cli;

fn main() -> anyhow::Result<()> {
    // A malformed .env must never pass silently: one bad line aborts the whole
    // file, and defaults would then scatter data dirs relative to the CWD.
    if let Err(e) = dotenvy::dotenv() {
        eprintln!("warning: failed to load .env ({e}); using defaults and process environment");
    }
    let cli = Cli::parse();
    omnipal_api::server_proc::run_standalone(cli)
}
