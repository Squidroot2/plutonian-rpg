//! Opt-in, reproducible actor population workloads run by the real game.
//!
//! The headless runner counts the simulation work and times each fixed tick;
//! `--smoke-population` times desktop frames of the same workloads.
//! `scripts/population_bench.py` runs both.
//! See `docs/contributing/profiling.md`.

#[cfg(feature = "headless")]
mod cli;
mod driver;
#[cfg(any(test, feature = "headless"))]
mod headless;
mod placement;
mod spawn;
#[cfg(test)]
mod tests;
mod workload;

#[cfg(feature = "headless")]
pub(crate) use cli::run_cli;
#[cfg(feature = "smoke")]
pub(crate) use driver::PopulationPlugin;
