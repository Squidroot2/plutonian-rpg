//! Contracts between authored assets and the code that loads or checks them,
//! shared by gameplay and `plutonian-assets`.
//!
//! The crate is engine-free: it depends only on `glam` and `plutonian-content`,
//! never on gameplay or Bevy.
//! Neither `plutonian-content` nor the catalog validator may depend on it.
//! Loading systems, asset handles and scene readiness stay in gameplay.
//!
//! The asset checker finds shipped models by scanning this `src` directory for GLB literals.

pub mod animation;
pub mod crossing;
pub mod enemy;
pub mod geometry;
pub mod models;
pub mod rig;
pub mod timing;
