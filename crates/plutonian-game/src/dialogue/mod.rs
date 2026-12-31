//! Conversations and world notices.
//!
//! `dialogue` owns topic selection, the open conversation, and its input.
//! `rules` evaluates and applies the authored conditions and effects,
//! whose definitions live in `plutonian-content`.
mod dialogue;
mod rules;
pub use dialogue::*;
