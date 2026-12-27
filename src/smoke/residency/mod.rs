//! Real-time world loading, memory and residency benchmark (`--smoke-residency`).
//!
//! `scripts/residency_bench.py` runs it and summarizes what it writes.
//! See `docs/contributing/profiling.md`.

mod fixture;
mod probe;
mod residency;
mod route;

pub(crate) use residency::ResidencyPlugin;
