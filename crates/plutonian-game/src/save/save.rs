use super::{clock, plugin, rest, save_io, slot, snapshot, systems, types};

#[cfg(any(test, feature = "test-support"))]
pub use crate::content::TEST_WORM_NEST_BED;
pub use clock::{PlutonianDate, RenewArea, RenewPickup, RespawnClock, Weekday};
pub(crate) use plugin::SAVE_NOTICE_DURATION_SECONDS;
pub use plugin::{SaveNotice, SavePlugin};
pub(crate) use rest::coordinate_rest;
pub use rest::{
    EligibleBed, PreparedNight, RestAllocationInputs, RestMode, RestPreview, RestPreviews,
    RestRequest, check_bed_eligibility, preview_rest,
};
#[cfg(any(test, feature = "test-support"))]
pub use save_io::create_from_json_with_areas;
pub use save_io::{InspectorDocument, create_from_json, data_path, read_document};
pub use slot::SaveEntry;
pub use slot::{RunSave, SaveSlot};
pub use snapshot::Snapshot;
pub use systems::{
    SessionReset, SleepCommitted, bed_area, inn_bed_refuses_sleep, project_rest, reset_session,
};
pub use types::{
    ActiveBed, Bed, BedSaveSet, CLARA_ABBEY_BED, CROSSING_INN_BED, CheckpointBed, EncounterId,
    ILO_CAMP_BED, STARTING_TENT_BED, SaveAtBed, SleepFadeSet, SleepWithoutSaving, TRAPPER_CAMP_BED,
    checkpoint_origin,
};
pub(crate) use types::{
    CheckpointOrigin, SavedCorpseLoot, SavedExperience, SavedNpc, SavedPickup, SleepEffectsSet,
    spawn_checkpoint_bed,
};

use crate::{content::ContentId, trading::RESTOCK_DAYS};

// Four magic bytes followed by the little-endian save schema version.
pub(super) const HEADER: &[u8; 8] = b"PLUT\x47\x00\x00\x00";
/// The whole file header, of which `HEADER` is the leading prefix.
pub(super) const FILE_HEADER_LEN: usize = 128;
pub const SAVE_FORMAT_VERSION: u32 =
    u32::from_le_bytes([HEADER[4], HEADER[5], HEADER[6], HEADER[7]]);
pub(super) const MAX_SAVE_BYTES: usize = 1024 * 1024;

pub(super) const OLD_RELAY: ContentId = ContentId::new("old_relay");
pub const RESPAWN_DAYS: u32 = RESTOCK_DAYS;
