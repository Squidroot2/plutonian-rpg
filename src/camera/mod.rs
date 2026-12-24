//! The gameplay follow camera.
//!
//! `camera` owns the player's orbit, placement, and camera effects.
//! `conversation` temporarily frames the speaker during dialogue.
mod camera;
mod conversation;
pub use camera::*;
#[cfg(feature = "smoke")]
pub(crate) use conversation::ConversationFraming;
