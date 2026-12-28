use clap::Parser;
use std::{path::PathBuf, process::ExitCode};

/// Validate authored gameplay catalogs without starting the game.
#[derive(Parser)]
#[command(name = "plutonian-validate", version)]
struct Cli {
    /// Directory containing the items, shops, enemies, placements, NPCs, powers, recipes, locations, backgrounds, skills, statuses, dialogue, quests, and facts catalogs.
    #[arg(long, default_value = "data")]
    data_root: PathBuf,
}

fn main() -> ExitCode {
    use plutonian_game::runtime::content::{CatalogSelection, load_catalogs_with_report};
    match load_catalogs_with_report(&Cli::parse().data_root, CatalogSelection::ALL, |path| {
        println!("Validated {path}");
    }) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
