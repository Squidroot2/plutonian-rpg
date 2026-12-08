use super::*;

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

pub(crate) fn data_path() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/share"))
        })
        .map(|data| data.join("plutonian-rpg"))
}

pub(super) fn unique_suffix() -> String {
    // The timestamp alone is not a uniqueness guarantee: parallel tests (and
    // concurrent saves) can observe the same clock value, and two callers
    // sharing a suffix share the path built from it — one caller's cleanup
    // can then delete the other's directory mid-write. The counter makes
    // every suffix in this process distinct.
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{}-{}", std::process::id(), now.as_nanos(), count)
}

pub(crate) fn read_save(path: &Path) -> io::Result<Snapshot> {
    let max_save_bytes = u64::try_from(MAX_SAVE_BYTES).expect("save limit fits in u64");
    let mut file = File::open(path)?.take(max_save_bytes + 1);
    let mut data = Vec::new();
    file.read_to_end(&mut data)?;
    if data.len() > MAX_SAVE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Save file is too large",
        ));
    }
    let Some(payload) = data.strip_prefix(HEADER) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid or unsupported save header",
        ));
    };
    let (base, npcs): (Vec<u8>, BTreeMap<String, SavedNpc>) =
        bitcode::decode(payload).map_err(invalid_save)?;
    let mut snapshot = content_ids::decode(&base)?;
    snapshot.npcs = parse_npcs(npcs)?;
    snapshot
        .is_valid()
        .then_some(snapshot)
        .ok_or_else(|| invalid_save("Invalid save contents"))
}

fn parse_npcs(npcs: BTreeMap<String, SavedNpc>) -> io::Result<BTreeMap<NpcId, SavedNpc>> {
    npcs.into_iter()
        .map(|(key, actor)| {
            NpcId::persistent_id(&key)
                .map(|id| (id, actor))
                .ok_or_else(|| invalid_save(format!("Unknown persistent NPC {key}")))
        })
        .collect()
}

#[derive(serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[schemars(deny_unknown_fields)]
struct InspectorDocument {
    format_version: u16,
    #[serde(flatten)]
    snapshot: content_ids::WireSnapshot,
    collected_pickups: BTreeSet<String>,
    cavern_defeats: BTreeSet<String>,
    npcs: BTreeMap<String, SavedNpc>,
}

pub(crate) fn inspection_data(snapshot: &Snapshot) -> io::Result<serde_json::Value> {
    let document = InspectorDocument {
        format_version: SAVE_FORMAT_VERSION,
        snapshot: content_ids::wire_snapshot(snapshot),
        collected_pickups: snapshot
            .collected_pickups
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        cavern_defeats: snapshot
            .journal
            .cavern_defeats
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        npcs: snapshot
            .npcs
            .iter()
            .map(|(id, actor)| (id.key().to_owned(), actor.clone()))
            .collect(),
    };
    serde_json::to_value(document).map_err(io::Error::other)
}

pub(crate) fn inspection_schema() -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(&schemars::schema_for!(InspectorDocument))
}

pub(crate) fn create_from_json(input: &Path, output: &Path) -> io::Result<()> {
    use crate::{content, quest::QuestCatalog, world::WorldLayout};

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
    let mut snapshot = content_ids::into_snapshot(
        document.snapshot,
        document.cavern_defeats,
        document.collected_pickups,
    )?;
    snapshot.npcs = parse_npcs(document.npcs)?;
    if !snapshot.is_valid() {
        return Err(invalid_save("Invalid save contents"));
    }

    let data = bevy::asset::io::file::FileAssetReader::get_base_path().join("data");
    let (items, placements, powers, recipes) = content::read_save_catalogs(&data)?;
    validate_fixture_placements(&snapshot, &placements)?;
    // Loading can move gear to the bag. Validate those changes on a copy so the
    // written save still describes the state provided by the fixture.
    snapshot
        .clone()
        .apply_catalogs(&items, &placements, &powers, &recipes)
        .map_err(invalid_save)?;
    let quests: QuestCatalog = content::read_ron(data.join(QuestCatalog::PATH))?;
    quests.validate().map_err(invalid_save)?;
    QuestJournal::from_snapshot(quests, WorldLayout::Campaign, &snapshot.journal)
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
    Ok(())
}

pub(super) fn invalid_save(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

pub(super) fn set_cavern_defeats(
    journal: &mut SavedJournal,
    defeats: BTreeSet<ContentId>,
) -> io::Result<()> {
    if defeats.len() > crate::quest::CAVERN_HUSHCAP_GOAL
        || defeats
            .iter()
            .any(|id| !crate::quest::CAVERN_HUSHCAP_IDS.contains(id))
    {
        return Err(invalid_save("Invalid credited cavern defeats"));
    }
    journal.cavern_defeats = defeats;
    Ok(())
}

pub(super) fn write_save(path: &Path, snapshot: &Snapshot) -> io::Result<()> {
    if !snapshot.is_valid() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid save contents",
        ));
    }
    let npcs: BTreeMap<_, _> = snapshot
        .npcs
        .iter()
        .map(|(id, actor)| (id.key(), actor.clone()))
        .collect();
    let bytes = bitcode::encode(&(content_ids::encode(snapshot), npcs));
    if HEADER.len() + bytes.len() > MAX_SAVE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Save file is too large",
        ));
    }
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
        .write_all(HEADER)
        .and_then(|()| file.write_all(&bytes))
        .and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
