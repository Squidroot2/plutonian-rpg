//! Contracts between authored assets and the code that loads or checks them,
//! shared by gameplay and `plutonian-assets`.
//!
//! The crate is engine-free: it depends only on `glam` and `plutonian-content`,
//! never on gameplay or Bevy.
//! Neither `plutonian-content` nor the catalog validator may depend on it.
//! Loading systems, asset handles and scene readiness stay in gameplay.
//!
//! The asset checker finds shipped models by scanning this `src` directory for GLB literals.

// Declared ahead of the contracts that need them, so that adding one leaves the manifest alone.
use glam as _;
use plutonian_content as _;

pub mod enemy;
pub mod geometry;
pub mod models;
pub mod timing;
