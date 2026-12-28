use clap::Parser;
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

fn main() -> ExitCode {
    use plutonian_game::runtime::content::{
        CatalogDiagnostic, CatalogSelection, load_catalogs_with_report,
    };
    let cli = Cli::parse();
    if cli.test_warning {
        eprintln!(
            "{}",
            CatalogDiagnostic::warning("controlled test diagnostic")
        );
    }
    match load_catalogs_with_report(
        &cli.data_root,
        CatalogSelection::ALL,
        |path| {
            println!("Validated {path}");
        },
        |diagnostic| {
            eprintln!("{diagnostic}");
        },
    ) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
