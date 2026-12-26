use std::{path::PathBuf, process::ExitCode};

use plutonian_rpg::golden_capture;

const USAGE: &str = "Usage: plutonian-golden-capture <scenario> [--output <path>]\n\
     \n\
     Run a scripted headless scenario, save at a checkpoint bed, and write the\n\
     inspected JSON fixture to golden-saves/<scenario>/<scenario>.json (or --output).\n\
     Use --list to print available scenarios.";

fn main() -> ExitCode {
    match parse_args().and_then(|command| match command {
        Command::List => {
            for name in golden_capture::scenario_names() {
                println!("{name}");
            }
            Ok(())
        }
        Command::Capture { scenario, output } => {
            let written = golden_capture::capture(&scenario, output.as_deref())?;
            println!("Captured {}", written.display());
            Ok(())
        }
    }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("plutonian-golden-capture: {error}");
            ExitCode::FAILURE
        }
    }
}

enum Command {
    List,
    Capture {
        scenario: String,
        output: Option<PathBuf>,
    },
}

fn parse_args() -> Result<Command, String> {
    let mut scenario: Option<String> = None;
    let mut output: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "--list" => {
                return Ok(Command::List);
            }
            "--output" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--output needs a file path".to_owned())?;
                output = Some(PathBuf::from(value));
            }
            _ if argument.starts_with('-') => {
                return Err(format!("unknown flag {argument:?}\n{USAGE}"));
            }
            _ => {
                if scenario.is_some() {
                    return Err(format!("unexpected argument {argument:?}\n{USAGE}"));
                }
                scenario = Some(argument);
            }
        }
    }
    let scenario = scenario.ok_or_else(|| format!("missing <scenario>\n{USAGE}"))?;
    Ok(Command::Capture { scenario, output })
}
