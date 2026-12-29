use super::{sections::StoredCheckpoint, *};

pub(super) fn next_save_path(directory: &Path, name: &str, seconds: u64) -> PathBuf {
    let stem = format!("{name}-{seconds}");
    let mut path = directory.join(format!("{stem}.save"));
    let mut suffix = 2;
    while path.exists() {
        path = directory.join(format!("{stem}-{suffix}.save"));
        suffix += 1;
    }
    path
}

pub fn data_path() -> Option<PathBuf> {
    crate::paths::user_directory("XDG_DATA_HOME", ".local/share")
}

/// An opened save whose header has been read and checked against the file.
/// Listing stops here; only [`SaveFile::decode`] touches the payload.
pub(super) struct SaveFile {
    pub(super) header: FileHeader,
    file: File,
    #[cfg(any(test, feature = "test-support"))]
    path: PathBuf,
}

impl SaveFile {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let file_len = file.metadata()?.len();
        let header = FileHeader::read(&mut file, file_len)?;
        Ok(Self {
            header,
            file,
            #[cfg(any(test, feature = "test-support"))]
            path: path.to_owned(),
        })
    }

    /// Decode the payload once, check it against the preview,
    /// and validate its structure.
    pub(super) fn decode(self) -> io::Result<Snapshot> {
        let limit = u64::try_from(self.header.payload_len).map_err(invalid_save)?;
        let mut payload = Vec::with_capacity(self.header.payload_len);
        self.file.take(limit + 1).read_to_end(&mut payload)?;
        if payload.len() != self.header.payload_len {
            return Err(invalid_save("Save file length does not match its header"));
        }
        #[cfg(any(test, feature = "test-support"))]
        super::test_support::record_decode(&self.path);
        let stored: StoredCheckpoint = bitcode::decode(&payload).map_err(invalid_save)?;
        if stored.player.player_name != self.header.name
            || stored.world.world.day != self.header.day
        {
            return Err(invalid_save("Save header does not match its contents"));
        }
        let snapshot = content_ids::from_stored(stored)?;
        snapshot
            .is_valid()
            .then_some(snapshot)
            .ok_or_else(|| invalid_save("Invalid save contents"))
    }
}

pub(crate) fn read_save(path: &Path) -> io::Result<Snapshot> {
    SaveFile::open(path)?.decode()
}

#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct InspectorDocument {
    format_version: u32,
    #[serde(flatten)]
    checkpoint: StoredCheckpoint,
}

fn inspection_data(snapshot: &Snapshot) -> io::Result<serde_json::Value> {
    let document = InspectorDocument {
        format_version: SAVE_FORMAT_VERSION,
        checkpoint: content_ids::to_stored(snapshot),
    };
    serde_json::to_value(document).map_err(io::Error::other)
}

/// Decode exactly the stored state without applying catalog adjustments.
pub fn read_document(path: &Path) -> io::Result<serde_json::Value> {
    inspection_data(&read_save(path)?)
}

/// Validate a current-version fixture against the shipped catalogs before writing it atomically.
pub fn create_from_json(input: &Path, output: &Path) -> io::Result<()> {
    use crate::{
        content::{self, CatalogSelection},
        world::WorldLayout,
    };

    let source = fs::read(input)?;
    let json: serde_json::Value = serde_json::from_slice(&source).map_err(invalid_save)?;
    let version = json
        .get("format_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| invalid_save("Expected an integer format_version"))?;
    if version != u64::from(SAVE_FORMAT_VERSION) {
        return Err(invalid_save(format!(
            "Unsupported save format version {version}, expected {SAVE_FORMAT_VERSION}"
        )));
    }
    let document: InspectorDocument = serde_json::from_slice(&source).map_err(invalid_save)?;
    let snapshot = content_ids::from_stored(document.checkpoint)?;
    if !snapshot.is_valid() {
        return Err(invalid_save("Invalid save contents"));
    }

    let data = bevy::asset::io::file::FileAssetReader::get_base_path()
        .join(crate::paths::desktop_roots().1);
    let catalogs =
        content::load_catalogs(&data, CatalogSelection::FIXTURE).map_err(io::Error::other)?;
    validate_fixture_placements(&snapshot, &catalogs.placements)?;
    // Loading can move gear to the bag. Validate those changes on a copy so the
    // written save still describes the state provided by the fixture.
    snapshot
        .clone()
        .apply_catalogs(
            catalogs
                .save_catalogs()
                .expect("the fixture selection loads the skill graph"),
        )
        .map_err(invalid_save)?;
    QuestJournal::from_snapshot(
        catalogs.quests.expect("the fixture selection loads quests"),
        WorldLayout::Campaign,
        &snapshot.player.journal,
        &catalogs.npcs,
        &catalogs.facts.expect("the fixture selection loads facts"),
    )
    .map_err(invalid_save)?;
    if inspection_data(&snapshot)? != json {
        return Err(invalid_save(
            "Fixture differs from the inspect --json representation after decoding",
        ));
    }
    write_save(output, &snapshot)
}

pub(super) fn validate_fixture_placements(
    snapshot: &Snapshot,
    placements: &Placements,
) -> io::Result<()> {
    let classes: BTreeMap<_, _> = placements.encounter_classes().collect();
    for id in snapshot.encounters.keys() {
        if !classes.contains_key(id) {
            return Err(invalid_save(format!("Unknown encounter ID {}", id.key())));
        }
    }
    // Loading prunes these records; the authoring tool rejects them instead of
    // silently dropping state the fixture asked to persist.
    for id in snapshot.corpse_loot.keys() {
        if classes.get(id) != Some(&EncounterClass::Consequential) {
            return Err(invalid_save(format!(
                "Corpse loot for non-consequential encounter {}",
                id.key()
            )));
        }
    }
    for id in &snapshot.experience.encounter_contributions {
        if classes.get(id) != Some(&EncounterClass::Consequential) {
            return Err(invalid_save(format!(
                "XP contribution for non-consequential encounter {}",
                id.key()
            )));
        }
    }
    let authored_pickups: BTreeSet<_> = placements.pickups().map(|pickup| pickup.id).collect();
    if let Some(id) = snapshot
        .collected_pickups
        .difference(&authored_pickups)
        .next()
    {
        return Err(invalid_save(format!("Unknown collected pickup ID {id}")));
    }
    // Loading prunes cooldowns for placements that no longer renew; the
    // authoring tool rejects them instead of silently dropping state the
    // fixture asked to persist.
    for id in snapshot.world.gathered_pickup_days.keys() {
        if !placements.pickup(*id).is_some_and(|entry| entry.renews) {
            return Err(invalid_save(format!(
                "Gathered cooldown for unknown or non-renewing pickup {id}"
            )));
        }
    }
    Ok(())
}

pub(super) fn invalid_save(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

pub(super) fn write_save(path: &Path, snapshot: &Snapshot) -> io::Result<()> {
    if !snapshot.is_valid() {
        return Err(invalid_save("Invalid save contents"));
    }
    write_checkpoint(path, &content_ids::to_stored(snapshot))
}

/// Encode and atomically write a stored checkpoint without validating it.
/// Outside [`write_save`], only tests building invalid files call this.
pub(super) fn write_checkpoint(path: &Path, stored: &StoredCheckpoint) -> io::Result<()> {
    let payload = bitcode::encode(stored);
    let header = FileHeader {
        name: stored.player.player_name.clone(),
        day: stored.world.world.day,
        payload_len: payload.len(),
    }
    .encode()?;
    let parent = path
        .parent()
        .expect("save path must have a parent directory");
    fs::create_dir_all(parent)?;
    let temp = path.with_extension(format!("{}.tmp", unique_suffix()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = file
        .write_all(&header)
        .and_then(|()| file.write_all(&payload))
        .and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
