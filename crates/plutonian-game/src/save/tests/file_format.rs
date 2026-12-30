use super::common::*;
use crate::inventory::InventoryEntry;
use std::io::Read;

/// Fails the test if more than the header is ever requested.
struct HeaderOnly<'a> {
    bytes: &'a [u8],
    allowed: usize,
}

impl Read for HeaderOnly<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        assert!(
            buffer.len() <= self.allowed,
            "discovery asked for payload bytes"
        );
        let read = self.bytes.read(buffer)?;
        self.allowed -= read;
        Ok(read)
    }
}

/// A bed save and its bytes.
fn bed_save(dir: &TestDirectory) -> (PathBuf, Vec<u8>) {
    let (mut world, bed, _, _) = bed_world(dir.path());
    interact_with(&mut world, bed);
    let path = dir.path();
    let bytes = fs::read(&path).expect("read bed save");
    (path, bytes)
}

/// Declare `len` as both payload lengths.
fn set_payload_len(bytes: &mut [u8], len: usize) {
    let len = u32::try_from(len)
        .expect("test payload fits u32")
        .to_le_bytes();
    bytes[14..18].copy_from_slice(&len);
    bytes[18..22].copy_from_slice(&len);
}

#[test]
fn discovery_reads_the_header_and_nothing_more() {
    let dir = TestDirectory::new();
    let (_, bytes) = bed_save(&dir);
    let mut reader = HeaderOnly {
        bytes: &bytes,
        allowed: FILE_HEADER_LEN,
    };
    let file_len = u64::try_from(bytes.len()).expect("test save fits u64");
    let header = FileHeader::read(&mut reader, file_len).expect("valid header");
    assert_eq!(header.name, "Test Player");
    assert_eq!(header.payload_len, bytes.len() - FILE_HEADER_LEN);
}

#[test]
fn listing_previews_saves_of_any_size_without_judging_payloads() {
    let dir = TestDirectory::new();
    let (small, mut bytes) = bed_save(&dir);
    // Four UTF-8 bytes per character fills the name field exactly.
    let name = "𝔸".repeat(crate::player::MAX_PLAYER_NAME_CHARS);
    let mut snapshot = read_save(&small).expect("valid checkpoint");
    snapshot.player.player_name = name.clone();
    let long_name = dir.0.join("long-name.save");
    write_save(&long_name, &snapshot).expect("write the longest name");
    assert_eq!(
        read_save(&long_name).expect("reload").player.player_name,
        name,
        "the name is stored whole"
    );

    let large = dir.0.join("large.save");
    bytes.resize(MAX_SAVE_BYTES, 0xFF);
    set_payload_len(&mut bytes, MAX_SAVE_BYTES - FILE_HEADER_LEN);
    fs::write(&large, &bytes).expect("write a large undecodable save");

    let slot = SaveSlot::open(Some(dir.0.clone()));
    let preview = |path: &Path| {
        let entry = slot.entries.iter().find(|entry| entry.path == path);
        let entry = entry.expect("listed save");
        (entry.name.clone(), entry.day)
    };
    assert_eq!(preview(&small), (Some("Test Player".into()), Some(1)));
    assert_eq!(preview(&large), (Some("Test Player".into()), Some(1)));
    assert_eq!(preview(&long_name), (Some(name), Some(1)));
    assert!(read_save(&large).is_err());
}

#[test]
fn malformed_headers_list_as_unreadable_and_can_be_deleted() {
    let dir = TestDirectory::new();
    let (path, valid) = bed_save(&dir);
    let payload_len = valid.len() - FILE_HEADER_LEN;
    let cases: [(&str, &dyn Fn(&mut Vec<u8>)); 15] = [
        ("previous version", &|bytes| {
            bytes[4..8].copy_from_slice(&(SAVE_FORMAT_VERSION - 1).to_le_bytes());
        }),
        ("unsupported codec", &|bytes| bytes[8] = 1),
        ("empty name", &|bytes| bytes[9] = 0),
        ("name longer than its field", &|bytes| bytes[9] = 97),
        ("invalid UTF-8 name", &|bytes| bytes[22] = 0xFF),
        ("nonzero name padding", &|bytes| bytes[117] = 1),
        ("nonzero reserved byte", &|bytes| bytes[127] = 1),
        ("unequal raw lengths", &|bytes| bytes[18] ^= 1),
        ("length unlike the file", &|bytes| {
            set_payload_len(bytes, payload_len + 1);
        }),
        ("empty payload", &|bytes| {
            bytes.truncate(FILE_HEADER_LEN);
            set_payload_len(bytes, 0);
        }),
        ("truncated payload", &|bytes| {
            bytes.truncate(bytes.len() - 1)
        }),
        ("trailing byte", &|bytes| bytes.push(0)),
        ("truncated header", &|bytes| {
            bytes.truncate(FILE_HEADER_LEN - 1);
        }),
        ("bare magic", &|bytes| bytes.truncate(HEADER.len())),
        ("oversized", &|bytes| {
            bytes.resize(MAX_SAVE_BYTES + 1, 0);
            set_payload_len(bytes, MAX_SAVE_BYTES + 1 - FILE_HEADER_LEN);
        }),
    ];
    for (label, corrupt) in cases {
        let mut bytes = valid.clone();
        corrupt(&mut bytes);
        fs::write(&path, bytes).expect("write malformed save");
        let slot = SaveSlot::open(Some(dir.0.clone()));
        let entry = &slot.entries[0];
        assert!(entry.name.is_none() && entry.day.is_none(), "{label}");
        assert!(read_save(&path).is_err(), "{label}");
    }
    let mut slot = SaveSlot::open(Some(dir.0.clone()));
    slot.delete(0).expect("an unreadable save can be deleted");
    assert!(!path.exists());
}

#[test]
fn inspect_and_create_preserve_a_bed_checkpoint_and_reject_unknown_content() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let (guard, _) = stage_corpses(&mut world);
    world
        .get_mut::<CorpseLoot>(guard)
        .expect("guard loot")
        .stacks
        .clear();
    let pickup = test_placements()
        .pickups()
        .next()
        .expect("an authored pickup")
        .id;
    world.resource_mut::<CollectedPickups>().0.insert(pickup);
    let mut bag = world.actor_data_mut::<Inventory>();
    assert!(bag.add(ItemKind::MethaneMusket, 1, test_items()));
    let key = bag
        .entries_of(ItemKind::MethaneMusket)
        .next()
        .expect("musket entry")
        .key;
    bag.set_loaded(key, true, test_items());
    interact_with(&mut world, bed);

    let document = crate::save::read_document(&dir.path()).expect("inspect bed save");
    assert_eq!(
        document["corpse_loot"][GuardPost::West.key().as_str()]["scrip"],
        30
    );
    assert_eq!(document["collected_pickups"][0], pickup.as_str());
    assert!(document["npcs"]["nemi"].is_object());
    let loaded = read_save(&dir.path()).expect("reload bed save");
    assert!(loaded.gear.inventory.entries().any(InventoryEntry::loaded));
    let input = dir.0.join("checkpoint.json");
    let output = dir.0.join("created.save");
    let create = |document: &serde_json::Value| {
        fs::write(&input, document.to_string()).expect("write fixture");
        crate::save::create_from_json(&input, &output)
    };
    create(&document).expect("create from an inspected save");
    assert_eq!(
        crate::save::read_document(&output).expect("inspect created save"),
        document
    );
    fs::remove_file(&output).expect("remove created save");

    for pointer in ["", "/world", "/npcs/nemi", "/appearance"] {
        let mut unknown = document.clone();
        unknown
            .pointer_mut(pointer)
            .and_then(serde_json::Value::as_object_mut)
            .expect("object at pointer")
            .insert("unexpected".into(), true.into());
        assert!(create(&unknown).is_err(), "unknown field at {pointer:?}");
    }
    let mut bad_id = document.clone();
    bad_id["collected_pickups"] = serde_json::json!(["Bad ID"]);
    assert!(create(&bad_id).is_err(), "invalid ID");
    assert!(!output.exists());
}
