//! Conversations and world notices.
//!
//! `dialogue` owns the authored catalog, the open conversation, and its input.
//! `rules` owns the conditions and effects topics are authored with.
mod dialogue;
mod rules;
pub(crate) use dialogue::*;
