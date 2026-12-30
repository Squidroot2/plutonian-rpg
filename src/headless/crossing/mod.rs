//! Exercise the Crossing on the shipped map with the runtime systems and controller.
use crate::content::ContentId;

mod crossing;
mod flee_home;
mod geometry;
mod ilo_camp;
mod ilo_rounds;
mod ilos_lantern;
mod inn;
mod petting;
mod walk_home;
mod waystone_quest;
mod waystones;

pub(super) const ILO_CAMP_BED: ContentId = ContentId::new("ilo_camp_bed");

use crossing::*;
pub(super) use crossing::{assert_profile_pieces, descendants};
pub(super) use flee_home::capsule_radius_m;
