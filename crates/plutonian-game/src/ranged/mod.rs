//! Player ranged combat: aiming, the firing cycle, and projectiles.
//!
//! The firing cycle follows the ranged-weapons design: firing requires the
//! weapon drawn and loaded, firing empties the weapon, and pressing the
//! hand's attack control or the Reload control while empty starts a reload
//! that consumes one methane pouch from the bag on completion. Dodging, blocking, holstering,
//! or swapping the hand's weapon away cancels a reload and leaves the weapon empty.
//! Reload and post-fire recovery scale
//! with the Agility weapon-speed multiplier, and every shot scales with the
//! shooter's `RangedDamageMultiplier`.
//!
//! Each hand runs its own cycle phase, so dual-wielded pistols fire and
//! reload independently while sharing one pouch supply. Aiming is a property
//! of the player's hands: it is available only while the off hand holds no
//! second weapon, so the musket and a lone pistol aim but dual-wielded hands
//! always hip-fire through their own controls.
mod handling;
mod ranged;
#[cfg(any(test, feature = "test-support"))]
pub use ranged::test_support as ranged_tests;
pub use ranged::*;
