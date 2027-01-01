mod combat;
mod profiles;
mod progression;
mod report;
mod travel;

use plutonian_game::travel::TravelCandidate;
use report::SimOptions;
use std::{path::PathBuf, process::ExitCode};

const USAGE: &str = concat!(
    "Usage: plutonian-sim [--data-root <dir>] [--ranks <rank>[,<rank>...]] ",
    "[--travel-<setting> <value> ...]\n",
    "\n",
    "Print deterministic combat balance tables from the authored catalogs.\n",
    "The baseline rank profile is always included; --ranks replaces the\n",
    "default all-ranks profiles (10, 25, 50, 100).\n",
    "\n",
    "The report ends with a sustained-travel comparison swept over every\n",
    "Endurance rank. With no --travel-* flags it prints the shipped\n",
    "baseline and the three reference trials from #187. Any --travel-*\n",
    "flag adds a custom candidate starting from the shipped values, so\n",
    "one factor can be varied at a time without recompiling:\n",
    "  --travel-walk-speed-mps <m/s>\n",
    "  --travel-run-speed-mps <m/s>\n",
    "  --travel-sprint-speed-mps <m/s>\n",
    "  --travel-stamina-base <stamina>\n",
    "  --travel-stamina-per-rank <stamina per rank>\n",
    "  --travel-sprint-drain-per-second <stamina/s>\n",
    "  --travel-sprint-drain-endurance-fraction <0..=1>\n",
    "  --travel-sprint-drain-exponent <exponent>\n",
    "  --travel-walk-refill-seconds <seconds>\n",
    "  --travel-standing-refill-seconds <seconds>",
);

fn main() -> ExitCode {
    match parse_args().and_then(|options| report::run(&options)) {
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
                let value = next_value(&mut args, "--data-root needs a directory")?;
                options.data_root = PathBuf::from(value);
            }
            "--ranks" => {
                let value = next_value(&mut args, "--ranks needs a comma-separated list")?;
                options.rank_values = parse_ranks(&value)?;
            }
            "--travel-walk-speed-mps" => {
                travel_candidate(&mut options).walk_speed_mps = parse_number(&argument, &mut args)?;
            }
            "--travel-run-speed-mps" => {
                travel_candidate(&mut options).run_speed_mps = parse_number(&argument, &mut args)?;
            }
            "--travel-sprint-speed-mps" => {
                travel_candidate(&mut options).sprint_speed_mps =
                    parse_number(&argument, &mut args)?;
            }
            "--travel-stamina-base" => {
                travel_candidate(&mut options).stamina_base = parse_number(&argument, &mut args)?;
            }
            "--travel-stamina-per-rank" => {
                travel_candidate(&mut options).stamina_per_endurance_rank =
                    parse_number(&argument, &mut args)?;
            }
            "--travel-sprint-drain-per-second" => {
                travel_candidate(&mut options).sprint_drain_per_second =
                    parse_number(&argument, &mut args)?;
            }
            "--travel-sprint-drain-endurance-fraction" => {
                travel_candidate(&mut options).sprint_drain_endurance_fraction =
                    parse_number(&argument, &mut args)?;
            }
            "--travel-sprint-drain-exponent" => {
                travel_candidate(&mut options).sprint_drain_exponent =
                    parse_number(&argument, &mut args)?;
            }
            "--travel-walk-refill-seconds" => {
                travel_candidate(&mut options).walk_refill_seconds =
                    parse_number(&argument, &mut args)?;
            }
            "--travel-standing-refill-seconds" => {
                travel_candidate(&mut options).standing_refill_seconds =
                    parse_number(&argument, &mut args)?;
            }
            _ => {
                return Err(format!("unknown argument {argument:?}\n{USAGE}"));
            }
        }
    }
    Ok(options)
}

fn travel_candidate(options: &mut SimOptions) -> &mut TravelCandidate {
    options
        .travel_candidate
        .get_or_insert_with(TravelCandidate::shipped)
}

fn next_value(args: &mut impl Iterator<Item = String>, error: &str) -> Result<String, String> {
    args.next().ok_or_else(|| error.to_owned())
}

fn parse_number(flag: &str, args: &mut impl Iterator<Item = String>) -> Result<f64, String> {
    let value = next_value(args, &format!("{flag} needs a numeric value"))?;
    value
        .parse::<f64>()
        .map_err(|_| format!("invalid numeric value {value:?} for {flag}"))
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
