//! Small profiling and environment helpers shared by the desktop drivers.

use std::env::{self, VarError};

/// The directional shadow preset selected for this smoke or shots run, if any.
/// Smoke and shots runs load an isolated config, so a saved quality never
/// reaches them; this environment variable selects the preset instead.
pub(crate) fn directional_shadows_env_override() -> Option<crate::config::DirectionalShadowQuality>
{
    const VARIABLE: &str = "PLUTONIAN_DIRECTIONAL_SHADOWS";
    match env::var(VARIABLE) {
        Ok(value) => Some(
            crate::config::DirectionalShadowQuality::from_config_value(&value)
                .expect("PLUTONIAN_DIRECTIONAL_SHADOWS must be 'off', 'low', or 'high'"),
        ),
        Err(VarError::NotPresent) => None,
        Err(VarError::NotUnicode(_)) => {
            panic!("{VARIABLE} must be 'off', 'low', or 'high'")
        }
    }
}

pub(crate) fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    use az::CheckedAs;
    if sorted.is_empty() {
        return 0.0;
    }
    let max_index = sorted.len() - 1;
    let count_f64 = u32::try_from(sorted.len())
        .map(f64::from)
        .expect("smoke frame count fits in u32");
    let index = (count_f64 * fraction)
        .floor()
        .max(0.0)
        .checked_as::<usize>()
        .expect("clamped percentile index fits in usize")
        .min(max_index);
    sorted[index]
}
