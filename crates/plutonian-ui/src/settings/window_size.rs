//! Which windowed sizes the current monitor can hold.
use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    window::{Monitor, OnMonitor, PrimaryMonitor},
};
use plutonian_game::config::WindowSize;
use strum::VariantArray;

/// The monitors the operating system has reported.
#[derive(SystemParam)]
pub(super) struct Monitors<'w, 's> {
    all: Query<'w, 's, &'static Monitor>,
    primary: Query<'w, 's, &'static Monitor, With<PrimaryMonitor>>,
}

impl Monitors<'_, '_> {
    /// The largest window the monitor showing `window` can hold,
    /// in logical pixels, or `None` while no monitor is known.
    pub(super) fn bounds(&self, window: &Window, on_monitor: Option<&OnMonitor>) -> Option<UVec2> {
        let monitor = on_monitor
            .and_then(|on_monitor| self.all.get(on_monitor.0).ok())
            .or_else(|| self.primary.iter().next())
            .or_else(|| self.all.iter().next())?;
        // The window's scale factor, not the monitor's:
        // Wayland reports a fractional monitor scale rounded up.
        Some((monitor.physical_size().as_vec2() / window.scale_factor()).as_uvec2())
    }
}

fn fits(size: WindowSize, bounds: Option<UVec2>) -> bool {
    bounds.is_none_or(|bounds| size.size().cmple(bounds).all())
}

/// The listed size used for a saved preference: itself when it fits,
/// else the largest that does.
fn offered_size(saved: WindowSize, bounds: Option<UVec2>) -> Option<WindowSize> {
    if fits(saved, bounds) {
        return Some(saved);
    }
    WindowSize::VARIANTS
        .iter()
        .rev()
        .copied()
        .find(|&size| fits(size, bounds))
}

/// The windowed size to use for a saved preference.
/// A monitor smaller than every listed size is filled.
pub(super) fn effective_size(saved: WindowSize, bounds: Option<UVec2>) -> UVec2 {
    offered_size(saved, bounds)
        .map(WindowSize::size)
        .or(bounds)
        .unwrap_or_else(|| saved.size())
}

/// The size after the one in use, cycling through those that fit.
/// `None` when no other size fits, so the saved choice is left as it is.
pub(super) fn next_size(saved: WindowSize, bounds: Option<UVec2>) -> Option<WindowSize> {
    let current = offered_size(saved, bounds)?;
    let index = WindowSize::VARIANTS
        .iter()
        .position(|&size| size == current)?;
    let (before, after) = WindowSize::VARIANTS.split_at(index);
    after
        .iter()
        .skip(1)
        .chain(before)
        .copied()
        .find(|&size| fits(size, bounds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_size_too_large_for_the_monitor_falls_back_to_one_that_fits() {
        let bounds = Some(UVec2::new(1680, 1050));
        for &saved in WindowSize::VARIANTS {
            assert!(
                effective_size(saved, bounds)
                    .cmple(UVec2::new(1680, 1050))
                    .all()
            );
        }
    }

    #[test]
    fn a_monitor_smaller_than_every_size_is_filled_and_keeps_the_saved_choice() {
        let bounds = Some(UVec2::new(1024, 600));
        assert_eq!(
            effective_size(WindowSize::default(), bounds),
            UVec2::new(1024, 600)
        );
        assert_eq!(next_size(WindowSize::default(), bounds), None);
    }

    #[test]
    fn cycling_visits_only_the_sizes_that_fit_and_returns_to_the_start() {
        let bounds = UVec2::new(1920, 1080);
        let mut size = WindowSize::default();
        let mut visited = Vec::new();
        loop {
            size = next_size(size, Some(bounds)).expect("several sizes fit");
            assert!(size.size().cmple(bounds).all());
            visited.push(size);
            if size == WindowSize::default() {
                break;
            }
            assert!(
                visited.len() <= WindowSize::VARIANTS.len(),
                "the cycle closes"
            );
        }
        let fitting = WindowSize::VARIANTS
            .iter()
            .filter(|size| size.size().cmple(bounds).all());
        assert_eq!(visited.len(), fitting.count());
    }
}
