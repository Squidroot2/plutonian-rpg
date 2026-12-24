use bevy::prelude::*;

/// The `PreUpdate` step that turns this frame's pause and menu shortcuts
/// into state. Input that has to respect them orders after this set, and
/// scripted input that has to reach them orders before it.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PauseInputSystems;
