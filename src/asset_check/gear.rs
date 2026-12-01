//! Data-driven gear expectations for the asset validator.
//!
//! Art lands before gameplay in this project's issue splits, so a piece of
//! gear can reach the validator before it has an item catalog entry. These
//! expectations give those checks a home that survives the follow-on
//! integration: one entry per piece of gear, keyed by the item's catalog id,
//! stating the pickup and worn model paths, any clips the item adds to the
//! character model with their frame counts, the nodes required on the
//! character and item models, and the pickup clearance box. The generic
//! checks below iterate the entries instead of per-item constants. Genuinely
//! bespoke geometry (grip articulation, muzzle orientation, mirrored poses)
//! stays in the per-item rig modules, which receive their entry.

use super::{
    Failures, Model, check_duration,
    expectations::POSITION_TOLERANCE_M,
    inventory::{check_equipment_pair, check_pickup_bounds},
    require_node,
};
use crate::{
    content::{ItemKind, Items, is_model_path, positive},
    loading::CHARACTER_MODEL,
    weapon::ATTACK_CLIP_FPS,
};
use bevy::math::Vec3;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

pub(super) const PATH: &str = "data/gear/catalog.gear.ron";

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GearExpectation {
    pub(super) id: ItemKind,
    pub(super) pickup_model: String,
    pub(super) worn_model: String,
    pub(super) pickup_clearance_m: [f32; 3],
    pub(super) clips: Vec<(String, u16)>,
    pub(super) character_nodes: Vec<String>,
    pub(super) worn_nodes: Vec<String>,
    pub(super) pickup_nodes: Vec<String>,
}

#[derive(Clone, Default)]
pub(super) struct GearExpectations {
    ordered: Vec<GearExpectation>,
}

impl GearExpectations {
    pub(super) fn entry(&self, id: ItemKind) -> Option<&GearExpectation> {
        self.ordered.iter().find(|entry| entry.id == id)
    }

    fn clip_names(&self) -> impl Iterator<Item = &str> {
        self.ordered
            .iter()
            .flat_map(|entry| entry.clips.iter().map(|(name, _)| name.as_str()))
    }

    pub(super) fn expected_clips<'a>(
        &'a self,
        character_clips: impl IntoIterator<Item = &'a str>,
    ) -> BTreeSet<&'a str> {
        character_clips
            .into_iter()
            .chain(self.clip_names())
            .collect()
    }

    pub(super) fn model_paths(&self) -> impl Iterator<Item = &str> {
        self.ordered
            .iter()
            .flat_map(|entry| [entry.pickup_model.as_str(), entry.worn_model.as_str()].into_iter())
    }

    fn validate(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for entry in &self.ordered {
            if !seen.insert(entry.id) {
                return Err(format!(
                    "{PATH}: duplicate gear expectations for {0}",
                    entry.id
                ));
            }
            entry
                .validate()
                .map_err(|error| format!("{PATH} entry {0}: {error}", entry.id))?;
        }
        Ok(())
    }

    /// Drives the per-item checks that ran as constants before: clip
    /// durations, node presence, pickup bounds, and the pickup/worn pair.
    pub(super) fn check_gear(
        &self,
        character: &Model,
        models: &BTreeMap<String, Model>,
        failures: &mut Failures,
    ) {
        for entry in &self.ordered {
            check_clips(character, entry, failures);
            check_character_nodes(character, entry, failures);
            check_models(entry, models, failures);
        }
    }

    /// Fails when an item exists in both the expectations and the item
    /// catalog but the two disagree on the model paths. An entry with no
    /// catalog counterpart yet — the art-first case — stands alone.
    pub(super) fn check_consistency(&self, items: &Items, failures: &mut Failures) {
        for entry in &self.ordered {
            if items.require(entry.id).is_err() {
                continue;
            }
            let definition = &items[entry.id];
            failures.require(
                definition.pickup_model == entry.pickup_model,
                PATH,
                format!(
                    "gear {}: catalog pickup {} disagrees with expectations {}",
                    entry.id, definition.pickup_model, entry.pickup_model
                ),
            );
            failures.require(
                definition.worn_model() == Some(entry.worn_model.as_str()),
                PATH,
                format!(
                    "gear {}: catalog worn {} disagrees with expectations {}",
                    entry.id,
                    definition.worn_model().unwrap_or("<none>"),
                    entry.worn_model
                ),
            );
        }
    }
}

pub(super) fn load(root: &Path, failures: &mut Failures) -> Option<GearExpectations> {
    let result = fs::read(root.join(PATH))
        .map_err(|error| error.to_string())
        .and_then(|bytes| {
            ron::de::from_bytes::<Vec<GearExpectation>>(&bytes).map_err(|error| error.to_string())
        })
        .and_then(|ordered| {
            let expectations = GearExpectations { ordered };
            expectations.validate().map(|()| expectations)
        });
    match result {
        Ok(expectations) => Some(expectations),
        Err(error) => {
            failures.add(PATH, error);
            None
        }
    }
}

impl GearExpectation {
    fn validate(&self) -> Result<(), &'static str> {
        if !is_model_path(&self.pickup_model) || !is_model_path(&self.worn_model) {
            return Err("model paths must be GLBs relative to assets/models");
        }
        if !self.pickup_clearance_m.into_iter().all(positive) {
            return Err("pickup clearance dimensions must be finite and positive");
        }
        let mut clips = BTreeSet::new();
        for (name, frames) in &self.clips {
            if name.trim().is_empty() || *frames == 0 || !clips.insert(name) {
                return Err("clips need distinct names with nonzero frame counts");
            }
        }
        if self
            .character_nodes
            .iter()
            .chain(&self.worn_nodes)
            .chain(&self.pickup_nodes)
            .any(|name| name.trim().is_empty())
        {
            return Err("required node names must not be blank");
        }
        Ok(())
    }
}

fn check_clips(character: &Model, entry: &GearExpectation, failures: &mut Failures) {
    for (name, frames) in &entry.clips {
        check_duration(
            CHARACTER_MODEL,
            character,
            name,
            f32::from(*frames) / ATTACK_CLIP_FPS,
            failures,
        );
    }
}

fn check_character_nodes(character: &Model, entry: &GearExpectation, failures: &mut Failures) {
    for name in &entry.character_nodes {
        require_node(character, CHARACTER_MODEL, name, failures);
    }
}

fn check_models(
    entry: &GearExpectation,
    models: &BTreeMap<String, Model>,
    failures: &mut Failures,
) {
    let Some(pickup) = models.get(entry.pickup_model.as_str()) else {
        // The inventory reports models that are missing or unreadable.
        return;
    };
    check_pickup_bounds(
        &entry.pickup_model,
        pickup,
        Vec3::from_array(entry.pickup_clearance_m),
        POSITION_TOLERANCE_M,
        failures,
    );
    for name in &entry.pickup_nodes {
        require_node(pickup, &entry.pickup_model, name, failures);
    }
    if let Some(worn) = models.get(entry.worn_model.as_str()) {
        check_equipment_pair(
            (&entry.pickup_model, pickup),
            (&entry.worn_model, worn),
            failures,
        );
        for name in &entry.worn_nodes {
            require_node(worn, &entry.worn_model, name, failures);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset_check::{Animation, Node, Transform};

    #[test]
    fn shipped_expectations_parse_and_validate() {
        let ordered =
            ron::from_str::<Vec<GearExpectation>>(include_str!("../../data/gear/catalog.gear.ron"))
                .expect("shipped gear expectations must parse");
        let expectations = GearExpectations { ordered };
        expectations
            .validate()
            .expect("shipped gear expectations must validate");
        for id in [
            "hushcap_staff",
            "dagger",
            "longsword",
            "halberd",
            "pickaxe",
            "heavy_shield",
            "light_shield",
            "heavy_armor",
            "heavy_helmet",
            "mining_gear",
            "miner_helmet",
            "guard_armor",
            "guard_helmet",
            "common_clothes",
            "explorer_hat",
            "robes",
            "fine_clothes",
        ] {
            assert!(
                expectations
                    .entry(ItemKind::parse(id).expect("valid gear id"))
                    .is_some(),
                "expected gear expectation for {id}"
            );
        }
        let items = crate::content::test_items();
        assert!(items.require(ItemKind::MethaneMusket).is_ok());
        assert!(items.require(ItemKind::ScatterPistol).is_ok());
        assert!(items.require(ItemKind::CarapaceShield).is_ok());
    }

    #[test]
    fn gear_reusing_shared_clips_validates_without_new_clips() {
        let mut shared = musket_entry();
        shared.clips.clear();
        let expectations = GearExpectations {
            ordered: vec![shared],
        };
        expectations
            .validate()
            .expect("gear reusing shared actor clips must validate");
    }

    #[test]
    fn consistency_catches_model_path_drift() {
        let items = crate::content::test_items();
        let matching = GearExpectations {
            ordered: vec![musket_entry()],
        };
        let mut failures = Failures::default();
        matching.check_consistency(items, &mut failures);
        assert!(failures.0.is_empty());

        let mut drifted = musket_entry();
        drifted.pickup_model = "models/scatter_pistol.glb".into();
        let drifted = GearExpectations {
            ordered: vec![drifted],
        };
        let mut failures = Failures::default();
        drifted.check_consistency(items, &mut failures);
        assert_eq!(failures.0.len(), 1);
        assert!(failures.0[0].contains("methane_musket") && failures.0[0].contains("disagrees"));
    }

    #[test]
    fn gear_checks_follow_edited_frame_counts() {
        let character = character_with_clip("TestClip", 0.5);
        let mut matching = musket_entry();
        matching.clips = vec![("TestClip".into(), 12)];
        let matching = GearExpectations {
            ordered: vec![matching],
        };
        let mut failures = Failures::default();
        matching.check_gear(&character, &BTreeMap::new(), &mut failures);
        assert!(failures.0.is_empty());

        let mut edited = musket_entry();
        edited.clips = vec![("TestClip".into(), 13)];
        let edited = GearExpectations {
            ordered: vec![edited],
        };
        let mut failures = Failures::default();
        edited.check_gear(&character, &BTreeMap::new(), &mut failures);
        assert_eq!(failures.0.len(), 1);
        assert!(failures.0[0].contains("TestClip"));
    }

    #[test]
    fn gear_checks_require_data_nodes() {
        let character = character_with_clip("TestClip", 0.5);
        let mut entry = musket_entry();
        entry.clips = vec![("TestClip".into(), 12)];
        entry.character_nodes = vec!["missing_socket".into()];
        let expectations = GearExpectations {
            ordered: vec![entry],
        };
        let mut failures = Failures::default();
        expectations.check_gear(&character, &BTreeMap::new(), &mut failures);
        assert_eq!(failures.0.len(), 1);
        assert!(failures.0[0].contains("missing_socket"));
    }

    #[test]
    fn duplicate_ids_and_bad_paths_fail_validation() {
        let duplicated = GearExpectations {
            ordered: vec![musket_entry(), musket_entry()],
        };
        assert!(duplicated.validate().is_err());
        let mut bad_path = musket_entry();
        bad_path.worn_model = "worn.glb".into();
        let bad_path = GearExpectations {
            ordered: vec![bad_path],
        };
        assert!(bad_path.validate().is_err());
    }

    fn musket_entry() -> GearExpectation {
        let items = crate::content::test_items();
        let definition = &items[ItemKind::MethaneMusket];
        GearExpectation {
            id: ItemKind::MethaneMusket,
            pickup_model: definition.pickup_model.clone(),
            worn_model: definition
                .worn_model()
                .expect("catalog musket has a worn model")
                .to_owned(),
            pickup_clearance_m: [0.22, 0.38, 1.46],
            clips: vec![("TestClip".into(), 12)],
            character_nodes: vec![],
            worn_nodes: vec![],
            pickup_nodes: vec![],
        }
    }

    fn character_with_clip(name: &str, duration_s: f32) -> Model {
        Model {
            scenes: vec![vec![]],
            meshes: vec![],
            nodes: vec![Node {
                name: Some("root".into()),
                transform: Transform::Trs {
                    translation: [0.0; 3],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0; 3],
                },
                mesh: None,
                children: vec![],
            }],
            has_skin: true,
            has_external_images: false,
            has_external_buffers: false,
            animations: vec![Animation {
                name: name.into(),
                duration_s: Some(duration_s),
                tracks: vec![],
            }],
            decode_failures: vec![],
        }
    }
}
