mod asset_check;
mod decode;
mod references;

use crate::asset_check::check_repository;
use std::{path::Path, process::ExitCode};

fn main() -> ExitCode {
    let failures = check_repository(Path::new("."));
    if failures.is_empty() {
        println!("Asset checks passed");
        ExitCode::SUCCESS
    } else {
        for failure in failures {
            eprintln!("{failure}");
        }
        ExitCode::FAILURE
    }
}
