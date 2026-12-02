use plutonian_rpg::sim::{self, SimOptions};
use std::{path::PathBuf, process::ExitCode};

const USAGE: &str = "Usage: plutonian-sim [--data-root <dir>] [--ranks <rank>[,<rank>...]]\n\
     \n\
     Print deterministic combat balance tables from the authored catalogs.\n\
     The starting rank profile is always included; --ranks replaces the\n\
     default all-ranks profiles (10, 25, 50, 100).";

fn main() -> ExitCode {
    match parse_args().and_then(|options| sim::run(&options)) {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("plutonian-sim: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args() -> Result<SimOptions, String> {
    let mut options = SimOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--data-root" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--data-root needs a directory".to_owned())?;
                options.data_root = PathBuf::from(value);
            }
            "--ranks" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--ranks needs a comma-separated list".to_owned())?;
                options.rank_values = parse_ranks(&value)?;
            }
            _ => {
                return Err(format!("unknown argument {argument:?}\n{USAGE}"));
            }
        }
    }
    Ok(options)
}

fn parse_ranks(value: &str) -> Result<Vec<u8>, String> {
    let mut ranks = Vec::new();
    for part in value.split(',') {
        let rank = part
            .trim()
            .parse::<u8>()
            .map_err(|_| format!("invalid rank {part:?}"))?;
        if !ranks.contains(&rank) {
            ranks.push(rank);
        }
    }
    if ranks.is_empty() {
        return Err("--ranks needs at least one rank".to_owned());
    }
    Ok(ranks)
}
