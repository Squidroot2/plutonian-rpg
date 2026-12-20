//! Shared compact capture gate for desktop capture drivers (#846).
//!
//! Resizes one panel `Node` to a compact pixel size in-driver,
//! settles for re-layout, and asserts the computed layout size
//! before the caller captures.
//! It does not resize the OS window or viewport:
//! a capture through it proves panel layout at the compact size,
//! not small-window behaviour.
//! Each driver keeps its own capture primitive and output naming;
//! only the resize, settle-gate and layout-assertion steps live here.

use bevy::prelude::*;

/// Layout tolerance in pixels for matching the intended compact size.
const LAYOUT_TOLERANCE_PX: f32 = 1.0;

/// The compact size one panel is resized to and asserted at.
///
/// `height_px` is `None` for panels whose height is automatic
/// and only the width is constrained.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CompactSize {
    width_px: f32,
    height_px: Option<f32>,
}

impl CompactSize {
    pub(crate) const fn new(width_px: f32, height_px: Option<f32>) -> Self {
        Self {
            width_px,
            height_px,
        }
    }

    /// Whether `computed` laid out at this size within tolerance.
    pub(crate) fn layout_matches(&self, computed: &ComputedNode) -> bool {
        layout_matches_px(laid_out_size_px(computed), *self)
    }
}

/// One compact capture's resize, settle countdown and layout assertion.
///
/// The caller resizes its panel node once, advances the settle by
/// one frame per driver tick, and asserts the layout only after
/// [`CompactCapture::tick_settle`] reports settled,
/// immediately before capturing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CompactCapture {
    size: CompactSize,
    settle_frames: u8,
}

impl CompactCapture {
    pub(crate) const fn new(size: CompactSize, settle_frames: u8) -> Self {
        Self {
            size,
            settle_frames,
        }
    }

    /// Resize `node` to the intended compact size.
    ///
    /// The height is left untouched when the size has none.
    /// Caller-specific anchoring stays with the caller.
    pub(crate) fn resize_node(&self, node: &mut Node) {
        node.width = px(self.size.width_px);
        if let Some(height_px) = self.size.height_px {
            node.height = px(height_px);
        }
    }

    /// Settle frames remaining before layout may be asserted.
    pub(crate) fn remaining_settle_frames(&self) -> u8 {
        self.settle_frames
    }

    /// Advance the settle by one frame.
    ///
    /// Returns `true` once the settle has elapsed and layout may
    /// be asserted: a capture created with `settle_frames: n`
    /// returns `false` on the first `n` calls
    /// and `true` from the next call on.
    /// Drivers that act while settling read
    /// [`CompactCapture::remaining_settle_frames`] before ticking.
    pub(crate) fn tick_settle(&mut self) -> bool {
        if self.settle_frames > 0 {
            self.settle_frames -= 1;
            false
        } else {
            true
        }
    }

    /// Assert `computed` laid out at the intended compact size.
    ///
    /// Panics naming `panel` otherwise,
    /// so a missing-at-assert-time or wrongly laid out panel
    /// fails before any screenshot is taken.
    /// Callers obtain `computed` from their panel query,
    /// so a missing panel fails there first.
    pub(crate) fn assert_layout(&self, computed: &ComputedNode, panel: &str) {
        let laid_out = laid_out_size_px(computed);
        let width_px = self.size.width_px;
        match self.size.height_px {
            Some(height_px) => assert!(
                self.size.layout_matches(computed),
                "{panel} must lay out at {width_px}x{height_px}, got {laid_out}"
            ),
            None => assert!(
                self.size.layout_matches(computed),
                "{panel} must lay out at {width_px}px, got {}",
                laid_out.x
            ),
        }
    }
}

/// Computed layout size in window pixels, undoing UI scale.
fn laid_out_size_px(computed: &ComputedNode) -> Vec2 {
    computed.size() * computed.inverse_scale_factor()
}

fn layout_matches_px(laid_out: Vec2, size: CompactSize) -> bool {
    (laid_out.x - size.width_px).abs() <= LAYOUT_TOLERANCE_PX
        && size
            .height_px
            .is_none_or(|height_px| (laid_out.y - height_px).abs() <= LAYOUT_TOLERANCE_PX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computed(size: Vec2, inverse_scale_factor: f32) -> ComputedNode {
        ComputedNode {
            size,
            inverse_scale_factor,
            ..default()
        }
    }

    #[test]
    fn resize_node_leaves_unconstrained_height_untouched() {
        // The constrained-height write is covered end to end by the
        // sleep allocation shots, whose layout assertion fails if
        // the height is not written; only the untouched-height
        // contract needs a unit pin.
        let capture = CompactCapture::new(CompactSize::new(640.0, None), 0);
        let mut node = Node::default();

        capture.resize_node(&mut node);

        assert_eq!(node.width, px(640.0));
        assert_eq!(
            node.height,
            Val::Auto,
            "an unconstrained height must stay automatic"
        );
    }

    #[test]
    fn settle_gate_reports_settled_only_after_countdown_elapses() {
        let mut capture = CompactCapture::new(CompactSize::new(640.0, None), 2);

        assert!(!capture.tick_settle());
        assert!(!capture.tick_settle());
        assert!(capture.tick_settle());
        assert!(capture.tick_settle(), "settled stays settled");
    }

    #[test]
    fn layout_matches_checks_only_the_constrained_dimensions() {
        let both = CompactSize::new(640.0, Some(704.0));
        let width_only = CompactSize::new(640.0, None);
        // Boundary rows derive from the tolerance so retuning it
        // does not break this test.
        let tolerance = LAYOUT_TOLERANCE_PX;
        let beyond = tolerance + 0.5;
        for (size, laid_out, expected) in [
            (both, Vec2::new(640.0, 704.0), true),
            (both, Vec2::new(640.0 + tolerance, 704.0 - tolerance), true),
            (both, Vec2::new(640.0, 704.0 + beyond), false),
            (both, Vec2::new(640.0 + beyond, 704.0), false),
            (width_only, Vec2::new(640.0, 12.0), true),
            (width_only, Vec2::new(640.0 - tolerance, 0.0), true),
            (width_only, Vec2::new(640.0 - beyond, 0.0), false),
        ] {
            assert_eq!(
                size.layout_matches(&computed(laid_out, 1.0)),
                expected,
                "{size:?} against laid-out {laid_out}"
            );
        }
        // UI scale is undone before comparing.
        assert!(
            both.layout_matches(&computed(Vec2::new(320.0, 352.0), 2.0)),
            "scaled layout must compare in window pixels"
        );
    }
}
