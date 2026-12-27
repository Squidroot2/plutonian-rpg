//! The `plutonian-population` command line.

use super::{
    driver::PopulationConfig,
    headless::measure,
    workload::{self, Scenario},
};
use std::{path::PathBuf, process::ExitCode};

const USAGE: &str = "Usage: plutonian-population --list
       plutonian-population <workload> --out <dir> [--seed <n>] [--timing]

Run one population workload headless and write its results to <dir>.
The default run is single-threaded and counts work per tick.
--timing runs the game's multi-threaded schedules and only times them.";

/// Run one workload headless, or list them.
pub fn run_cli(args: impl IntoIterator<Item = String>) -> ExitCode {
    let mut args = args.into_iter();
    let mut name = None;
    let mut out: Option<PathBuf> = None;
    let mut seed = 1;
    let mut counting = true;
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--list" => {
                for workload in workload::WORKLOADS {
                    match workload.scenario {
                        Scenario::Unavailable(reason) => {
                            println!("{} (unavailable: {reason})", workload.name);
                        }
                        _ => println!("{}", workload.name),
                    }
                }
                return ExitCode::SUCCESS;
            }
            "--out" => out = args.next().map(PathBuf::from),
            "--seed" => match args.next().and_then(|value| value.parse().ok()) {
                Some(value) => seed = value,
                None => {
                    eprintln!("--seed needs a number\n{USAGE}");
                    return ExitCode::from(2);
                }
            },
            "--timing" => counting = false,
            other if name.is_none() && !other.starts_with('-') => name = Some(other.to_owned()),
            other => {
                eprintln!("unexpected argument {other:?}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let (Some(name), Some(out)) = (name, out) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let Some(workload) = workload::find(&name) else {
        eprintln!("unknown workload {name:?}; see --list");
        return ExitCode::from(2);
    };
    if let Scenario::Unavailable(reason) = workload.scenario {
        eprintln!("{name} is unavailable: {reason}");
        return ExitCode::from(2);
    }
    let mut config = PopulationConfig::new(workload, seed, Some(out));
    config.counting = counting;
    // The headless app has no logger, so report failures here.
    let failures = measure(config).failures;
    for failure in &failures {
        eprintln!("{name}: {failure}");
    }
    if failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
