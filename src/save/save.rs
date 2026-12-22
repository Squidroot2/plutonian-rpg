use super::{clock, plugin, save_io, slot, snapshot, systems, types};

pub(crate) use clock::{PlutonianDate, RenewArea, RespawnClock, Weekday};
pub(crate) use plugin::{SaveNotice, SavePlugin};
pub(crate) use save_io::{
    create_from_json, data_path, inspection_data, inspection_schema, read_save,
};
#[expect(
    unused_imports,
    reason = "Preserve the crate-level SaveEntry path even though callers infer the type"
)]
pub(crate) use slot::SaveEntry;
pub(crate) use slot::{RunSave, SaveSlot};
pub(crate) use snapshot::Snapshot;
pub(crate) use systems::{
    SleepCommitted, bed_area, inn_bed_refuses_sleep, project_rest, reset_session, save_at_bed,
};
#[cfg(test)]
pub(crate) use types::TEST_WORM_NEST_BED;
pub(crate) use types::{
    ActiveBed, Bed, BedSaveSet, CROSSING_INN_BED, CheckpointBed, CheckpointOrigin, EncounterId,
    STARTING_TENT_BED, SaveAtBed, SavedExperience, SavedNpc, SavedPickup, SleepEffectsSet,
    SleepWithoutSaving, checkpoint_origin,
};

use crate::{content::ContentId, trading::RESTOCK_DAYS};

// Four magic bytes followed by the little-endian save schema version.
pub(super) const HEADER: &[u8; 6] = b"PLUT\x2f\x00";
pub(crate) const SAVE_FORMAT_VERSION: u16 = u16::from_le_bytes([HEADER[4], HEADER[5]]);
pub(super) const MAX_SAVE_BYTES: usize = 1024 * 1024;

pub(super) const OLD_RELAY: ContentId = ContentId::new("old_relay");
pub(crate) const RESPAWN_DAYS: u32 = RESTOCK_DAYS;
