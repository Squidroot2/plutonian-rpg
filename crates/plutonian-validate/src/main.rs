use clap::Parser;
use plutonian_content::{CatalogDiagnostic, CatalogSelection, load_catalogs_with_report};
use std::{path::PathBuf, process::ExitCode};

/// Validate authored gameplay catalogs without starting the game.
#[derive(Parser)]
#[command(name = "plutonian-validate", version)]
struct Cli {
    /// Directory containing the items, shops, enemies, placements, NPCs, powers, recipes, locations, backgrounds, skills, statuses, dialogue, quests, and facts catalogs.
    #[arg(long, default_value = "data")]
    data_root: PathBuf,
    /// Emit one controlled warning diagnostic before validating.
    /// Test-harness hook for exercising the non-fatal warning path;
    /// no shipped validation rule emits warnings yet.
    #[arg(long, hide = true)]
    test_warning: bool,
}

fn report(diagnostic: &CatalogDiagnostic) {
    eprintln!("{diagnostic}");
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.test_warning {
        report(&CatalogDiagnostic::warning("controlled test diagnostic"));
    }
    match load_catalogs_with_report(
        &cli.data_root,
        CatalogSelection::ALL,
        |path| println!("Validated {path}"),
        report,
    ) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            report(&error);
            ExitCode::FAILURE
        }
    }
}
