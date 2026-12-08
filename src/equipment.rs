#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use std::collections::{BTreeMap, BTreeSet};

use bevy::{gltf::Gltf, prelude::*, world_serialization::WorldInstanceReady};
use strum::VariantArray;

use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::{CombatSystems, Dead},
    content::Items,
    inventory::{Inventory, InventoryKey, InventoryNotice, ItemKind},
    loading::{GameAssets, PendingScene, scene_ready},
    player::Player,
    ranged::RangedCycle,
    ui::menu_ui::{MenuTab, PlayerMenu},
    weapon::{Hand, WeaponAttack, WeaponStance},
};

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    VariantArray,
    bitcode::Encode,
    bitcode::Decode,
    serde::Deserialize,
    serde::Serialize,
    schemars::JsonSchema,
)]
pub enum EquipmentSlot {
    Body,
    Helmet,
    MainHand,
    OffHand,
}
impl EquipmentSlot {
    pub const HANDS: [Self; 2] = [Self::MainHand, Self::OffHand];

    pub fn name(self) -> &'static str {
        match self {
            Self::Body => "Body armor",
            Self::Helmet => "Helmet",
            Self::MainHand => "Main hand",
            Self::OffHand => "Off hand",
        }
    }

    fn is_hand(self) -> bool {
        Self::HANDS.contains(&self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handedness {
    OneHanded,
    TwoHanded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
pub enum WeaponKind {
    Spear,
    Staff,
    Shortsword,
    Musket,
    Pistol,
}

impl WeaponKind {
    pub fn handedness(self) -> Handedness {
        match self {
            Self::Spear | Self::Staff | Self::Musket => Handedness::TwoHanded,
            Self::Shortsword | Self::Pistol => Handedness::OneHanded,
        }
    }
}

#[derive(
    Component,
    Clone,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub struct Equipment<I = ItemKind> {
    pub(crate) slots: BTreeMap<EquipmentSlot, I>,
    /// Hand slots holding a loaded ranged weapon; firing empties the slot.
    pub(crate) loaded: BTreeSet<EquipmentSlot>,
}
impl<I> Default for Equipment<I> {
    fn default() -> Self {
        Self {
            slots: BTreeMap::new(),
            loaded: BTreeSet::new(),
        }
    }
}

impl Equipment {
    pub(crate) fn valid_slots(&self, items: &Items) -> bool {
        !(self.off_hand_reserved(items) && self.get(EquipmentSlot::OffHand).is_some())
            && self
                .slots
                .iter()
                .all(|(&slot, &item)| items[item].fits_slot(slot))
            && self.loaded.iter().all(|slot| {
                self.get(*slot)
                    .is_some_and(|item| items[item].ranged().is_some())
            })
    }

    pub fn get(&self, slot: EquipmentSlot) -> Option<ItemKind> {
        self.slots.get(&slot).copied()
    }

    /// Whether the equipped slot holds a loaded ranged weapon.
    pub fn is_loaded(&self, slot: EquipmentSlot) -> bool {
        self.loaded.contains(&slot)
    }

    pub(crate) fn set_loaded(&mut self, slot: EquipmentSlot, loaded: bool) {
        if loaded {
            self.loaded.insert(slot);
        } else {
            self.loaded.remove(&slot);
        }
    }
    pub fn weapon(&self, hand: EquipmentSlot, items: &Items) -> Option<WeaponKind> {
        self.get(hand).and_then(|item| items[item].weapon())
    }

    pub fn off_hand_reserved(&self, items: &Items) -> bool {
        self.weapon(EquipmentSlot::MainHand, items)
            .is_some_and(|weapon| weapon.handedness() == Handedness::TwoHanded)
    }

    /// Whether the off-hand slot holds non-weapon gear (a shield).
    pub fn has_shield(&self, items: &Items) -> bool {
        self.get(EquipmentSlot::OffHand)
            .is_some_and(|item| items[item].weapon().is_none() && items[item].gear().is_some())
    }

    #[cfg(test)]
    pub fn count(&self, item: ItemKind) -> u32 {
        self.slots
            .values()
            .filter(|&&equipped| equipped == item)
            .count()
            .try_into()
            .expect("equipment slot count fits in u32")
    }
    pub(crate) fn weight_hg(&self, items: &Items) -> u64 {
        self.slots
            .values()
            .map(|item| items[*item].weight_hg())
            .fold(0, u64::saturating_add)
    }

    /// Total defense from worn armor, counting off-hand gear only while blocking.
    pub fn total_defense(&self, items: &Items, blocking: bool) -> u16 {
        self.slots
            .iter()
            .filter(|&(&slot, _)| blocking || slot != EquipmentSlot::OffHand)
            .filter_map(|(_, &item)| items[item].gear())
            .map(|gear| gear.defense)
            .fold(0, u16::saturating_add)
    }
    #[cfg(any(test, feature = "smoke"))]
    pub fn equip(
        &mut self,
        bag: &mut Inventory,
        item: ItemKind,
        strength: u8,
        marksmanship: u8,
        items: &Items,
    ) -> Result<bool, &'static str> {
        let slot = self
            .quick_slot(items, item)
            .ok_or("This item cannot be equipped.")?;
        self.equip_in(bag, slot, item, strength, marksmanship, items)
    }

    pub(crate) fn quick_slot(&self, items: &Items, item: ItemKind) -> Option<EquipmentSlot> {
        let gear = items[item].gear()?;
        Some(
            if items[item].fits_slot(EquipmentSlot::OffHand)
                && self
                    .weapon(EquipmentSlot::MainHand, items)
                    .is_some_and(|weapon| weapon.handedness() == Handedness::OneHanded)
                && self.get(EquipmentSlot::OffHand).is_none()
            {
                EquipmentSlot::OffHand
            } else {
                gear.slot
            },
        )
    }

    pub fn equip_in(
        &mut self,
        bag: &mut Inventory,
        slot: EquipmentSlot,
        item: ItemKind,
        strength: u8,
        marksmanship: u8,
        items: &Items,
    ) -> Result<bool, &'static str> {
        self.equip_from_bag(bag, slot, item, strength, marksmanship, items, None)
    }

    fn equip_from_bag(
        &mut self,
        bag: &mut Inventory,
        slot: EquipmentSlot,
        item: ItemKind,
        strength: u8,
        marksmanship: u8,
        items: &Items,
        key: Option<InventoryKey>,
    ) -> Result<bool, &'static str> {
        if !items[item].fits_slot(slot) {
            return Err("This item cannot be equipped in that slot.");
        }
        if !items[item].meets_requirements(strength, marksmanship) {
            if items[item]
                .ranged_minimum()
                .is_some_and(|minimum| marksmanship < minimum)
            {
                return Err("Marksmanship is too low to equip this item.");
            }
            return Err("Strength is too low to equip this item.");
        }
        if slot == EquipmentSlot::OffHand && self.off_hand_reserved(items) {
            return Err("The main-hand weapon uses both hands.");
        }
        if key.is_none() && self.get(slot) == Some(item) {
            return Ok(false);
        }
        // Slots cleared by this equip and the loaded flags they carry home.
        let mut displaced: Vec<(EquipmentSlot, ItemKind, bool)> = Vec::new();
        if let Some(previous) = self.get(slot) {
            displaced.push((slot, previous, self.loaded.contains(&slot)));
        }
        let reserves_off_hand = items[item]
            .weapon()
            .is_some_and(|weapon| weapon.handedness() == Handedness::TwoHanded);
        if reserves_off_hand && let Some(previous) = self.get(EquipmentSlot::OffHand) {
            displaced.push((
                EquipmentSlot::OffHand,
                previous,
                self.loaded.contains(&EquipmentSlot::OffHand),
            ));
        }
        let mut updated_bag = bag.clone();
        let drawn_loaded = match key {
            Some(key) => updated_bag
                .take_entry(key, 1)
                .map(|entry| u32::from(entry.loaded())),
            None => updated_bag.take(item, 1),
        };
        let Some(drawn_loaded) = drawn_loaded else {
            return Err("This item is no longer in the bag.");
        };
        for &(_, old, was_loaded) in &displaced {
            if !updated_bag.deposit(old, 1, u32::from(was_loaded), items) {
                return Err("The bag cannot accept the displaced equipment.");
            }
        }
        *bag = updated_bag;
        for (old_slot, _, _) in displaced {
            self.loaded.remove(&old_slot);
        }
        if reserves_off_hand {
            self.slots.remove(&EquipmentSlot::OffHand);
        }
        self.slots.insert(slot, item);
        self.set_loaded(slot, drawn_loaded > 0);
        Ok(true)
    }
    pub fn unequip(
        &mut self,
        bag: &mut Inventory,
        slot: EquipmentSlot,
        items: &Items,
    ) -> Result<bool, &'static str> {
        let Some(item) = self.get(slot) else {
            return Ok(false);
        };
        let loaded = u32::from(self.is_loaded(slot));
        if !bag.deposit(item, 1, loaded, items) {
            return Err("The bag cannot accept the equipped item.");
        }
        self.loaded.remove(&slot);
        self.slots.remove(&slot);
        Ok(true)
    }
}
#[derive(Event)]
pub struct EquipRequest {
    pub key: InventoryKey,
    pub slot: Option<EquipmentSlot>,
}
#[derive(Event)]
pub struct UnequipRequest(pub EquipmentSlot);
#[derive(Component, Clone, Copy, Debug)]
pub struct WornEquipment {
    #[cfg_attr(
        not(feature = "smoke"),
        expect(
            dead_code,
            reason = "Read by the smoke scenarios when asserting on worn gear."
        )
    )]
    pub slot: EquipmentSlot,
    pub item: ItemKind,
}

pub struct EquipmentPlugin;
impl Plugin for EquipmentPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(equip).add_observer(unequip).add_systems(
            Update,
            sync_worn
                .after(CombatSystems::Detect)
                .run_if(resource_exists::<GameAssets>),
        );
    }
}
fn equip(
    request: On<EquipRequest>,
    items: Res<Items>,
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    mut players: Query<
        (
            &AttributeRanks,
            &mut WeaponAttack,
            &mut Equipment,
            &mut Inventory,
            Option<&mut RangedCycle>,
        ),
        (With<Player>, Without<Dead>),
    >,
    mut notice: ResMut<InventoryNotice>,
    assets: Option<Res<AssetServer>>,
    mut commands: Commands,
) {
    if *state.get() != GameState::Playing
        || !(menu.accepts(MenuTab::Inventory) || menu.accepts(MenuTab::Equipment))
    {
        return;
    }
    let Ok((ranks, mut attack, mut equipment, mut bag, ranged)) = players.single_mut() else {
        return;
    };
    let Some(entry) = bag.entry(request.key) else {
        notice.0 = "This item is no longer in the bag.".into();
        return;
    };
    let item = entry.item;
    let Some(slot) = request.slot.or_else(|| equipment.quick_slot(&items, item)) else {
        notice.0 = "This item cannot be equipped.".into();
        return;
    };
    let strength = ranks.rank(AttributeId::Strength);
    let marksmanship = ranks.rank(AttributeId::Marksmanship);
    let had_off_hand = equipment.get(EquipmentSlot::OffHand).is_some();
    let result = equipment.equip_from_bag(
        &mut bag,
        slot,
        item,
        strength,
        marksmanship,
        &items,
        Some(request.key),
    );
    notice.0 = match result {
        Ok(true) => {
            if items[item].weapon().is_some() {
                attack.cancel();
            }
            if let Some(mut ranged) = ranged {
                for &hand in Hand::VARIANTS {
                    if hand.slot() == slot
                        || (hand == Hand::Off
                            && had_off_hand
                            && equipment.get(EquipmentSlot::OffHand).is_none())
                    {
                        ranged.cancel_hand(hand);
                    }
                }
            }
            if let Some(assets) = assets {
                commands.spawn((
                    AudioPlayer::new(assets.load("sounds/cloth4.ogg")),
                    PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(0.2)),
                ));
            }
            format!("Equipped {}", items[item].name())
        }
        Ok(false) => "Already equipped.".into(),
        Err(error) => error.into(),
    };
}
fn unequip(
    request: On<UnequipRequest>,
    items: Res<Items>,
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    mut players: Query<
        (
            &mut WeaponAttack,
            &mut Equipment,
            &mut Inventory,
            Option<&mut RangedCycle>,
        ),
        (With<Player>, Without<Dead>),
    >,
    mut notice: ResMut<InventoryNotice>,
    assets: Option<Res<AssetServer>>,
    mut commands: Commands,
) {
    if *state.get() != GameState::Playing
        || (!menu.accepts(MenuTab::Equipment) && !menu.accepts(MenuTab::Inventory))
    {
        return;
    }
    let Ok((mut attack, mut equipment, mut bag, ranged)) = players.single_mut() else {
        return;
    };
    notice.0 = match equipment.unequip(&mut bag, request.0, &items) {
        Ok(true) => {
            if request.0.is_hand() {
                attack.cancel();
            }
            if let Some(mut ranged) = ranged
                && let Some(&hand) = Hand::VARIANTS.iter().find(|hand| hand.slot() == request.0)
            {
                ranged.cancel_hand(hand);
            }
            if let Some(assets) = assets {
                commands.spawn((
                    AudioPlayer::new(assets.load("sounds/cloth3.ogg")),
                    PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(0.2)),
                ));
            }
            format!("Unequipped {}", request.0.name())
        }
        Ok(false) => "That slot is empty.".into(),
        Err(error) => error.into(),
    };
}
#[derive(Component)]
struct EquipmentAttachment {
    owner: Entity,
    slot: EquipmentSlot,
    handedness: Option<Handedness>,
    profile: Option<WeaponKind>,
    holster: Option<Entity>,
    gear_holster: Option<Entity>,
    profile_holsters: Vec<(WeaponKind, Entity)>,
    worn: Option<Entity>,
}

/// One character-model socket that can display equipped gear. A `profile`
/// routes one weapon profile to its authored grip; `None` accepts any gear
/// whose handedness matches. A `holster_bone` names the authored node for
/// the holstered pose, `gear_holster_bone`
/// overrides that for non-weapon off-hand gear, and `profile_holsters`
/// overrides the weapon holster for specific weapon profiles sharing a grip.
#[derive(Clone, Copy)]
pub(crate) struct SocketDef {
    pub bone: &'static str,
    pub slot: EquipmentSlot,
    pub hands: Option<Handedness>,
    pub profile: Option<WeaponKind>,
    pub holster_bone: Option<&'static str>,
    pub gear_holster_bone: Option<&'static str>,
    pub profile_holsters: &'static [(WeaponKind, &'static str)],
}

pub(crate) const SPINE_BONE: &str = "spine";
pub(crate) const MUSKET_GRIP: &str = "musket_grip";
pub(crate) const RIGHT_SWORD_GRIP: &str = "sword_grip_right";
pub(crate) const LEFT_SWORD_GRIP: &str = "sword_grip_left";
pub(crate) const SHIELD_HOLSTER_BONE: &str = "shield_holster";
pub(crate) const STAFF_HOLSTER_BONE: &str = "staff_holster";
pub(crate) const MUSKET_HOLSTER_BONE: &str = "musket_holster";
pub(crate) const POLEARM_HOLSTER_BONE: &str = "polearm_holster";
pub(crate) const RIGHT_HIP_HOLSTER_BONE: &str = "right_hip_holster";
pub(crate) const LEFT_HIP_HOLSTER_BONE: &str = "left_hip_holster";
pub(crate) const PISTOL_HOLSTER_RIGHT_BONE: &str = "pistol_holster_right";
pub(crate) const PISTOL_HOLSTER_LEFT_BONE: &str = "pistol_holster_left";
pub(crate) const HOLSTER_ROOT_BONE: &str = "root";
/// Shared unnormalized spine-plane direction used by back-slung holsters, matching `scripts/blender/assets.py`.
pub(crate) const BACK_SLING_DIRECTION: Vec3 = Vec3::new(0.62, 0.78, 0.0);
pub(crate) const EQUIPMENT_SOCKETS: [SocketDef; 6] = [
    SocketDef {
        bone: SPINE_BONE,
        slot: EquipmentSlot::Body,
        hands: None,
        profile: None,
        holster_bone: None,
        gear_holster_bone: None,
        profile_holsters: &[],
    },
    SocketDef {
        bone: "head",
        slot: EquipmentSlot::Helmet,
        hands: None,
        profile: None,
        holster_bone: None,
        gear_holster_bone: None,
        profile_holsters: &[],
    },
    SocketDef {
        bone: "spear_grip",
        slot: EquipmentSlot::MainHand,
        hands: Some(Handedness::TwoHanded),
        profile: Some(WeaponKind::Spear),
        holster_bone: Some(POLEARM_HOLSTER_BONE),
        gear_holster_bone: None,
        profile_holsters: &[(WeaponKind::Staff, STAFF_HOLSTER_BONE)],
    },
    SocketDef {
        bone: MUSKET_GRIP,
        slot: EquipmentSlot::MainHand,
        hands: Some(Handedness::TwoHanded),
        profile: Some(WeaponKind::Musket),
        holster_bone: Some(MUSKET_HOLSTER_BONE),
        gear_holster_bone: None,
        profile_holsters: &[],
    },
    SocketDef {
        bone: RIGHT_SWORD_GRIP,
        slot: EquipmentSlot::MainHand,
        hands: Some(Handedness::OneHanded),
        profile: None,
        holster_bone: Some(RIGHT_HIP_HOLSTER_BONE),
        gear_holster_bone: None,
        profile_holsters: &[(WeaponKind::Pistol, PISTOL_HOLSTER_RIGHT_BONE)],
    },
    SocketDef {
        bone: LEFT_SWORD_GRIP,
        slot: EquipmentSlot::OffHand,
        hands: Some(Handedness::OneHanded),
        profile: None,
        holster_bone: Some(LEFT_HIP_HOLSTER_BONE),
        gear_holster_bone: Some(SHIELD_HOLSTER_BONE),
        profile_holsters: &[(WeaponKind::Pistol, PISTOL_HOLSTER_LEFT_BONE)],
    },
];

pub(crate) fn bind_equipment_attachments(
    event: On<WorldInstanceReady>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut commands: Commands,
) {
    let Ok(owner) = parents.get(event.entity).map(ChildOf::parent) else {
        return;
    };
    let bones = equipment_bones(event.entity, &children, &names);
    for socket in EQUIPMENT_SOCKETS {
        let Some(&bone) = bones.get(socket.bone) else {
            continue;
        };
        let holster = socket
            .holster_bone
            .and_then(|name| bones.get(name).copied());
        let gear_holster = socket
            .gear_holster_bone
            .and_then(|name| bones.get(name).copied());
        let profile_holsters = socket
            .profile_holsters
            .iter()
            .filter_map(|&(kind, name)| bones.get(name).copied().map(|entity| (kind, entity)))
            .collect();
        commands.entity(bone).insert(EquipmentAttachment {
            owner,
            slot: socket.slot,
            handedness: socket.hands,
            profile: socket.profile,
            holster,
            gear_holster,
            profile_holsters,
            worn: None,
        });
    }
}

fn equipment_bones<'a>(
    scene: Entity,
    children: &Query<&Children>,
    names: &'a Query<&Name>,
) -> BTreeMap<&'a str, Entity> {
    children
        .iter_descendants(scene)
        .filter_map(|entity| names.get(entity).ok().map(|name| (name.as_str(), entity)))
        .collect()
}

fn sync_worn(
    items: Res<Items>,
    mut commands: Commands,
    actors: Query<(Ref<Equipment>, Ref<WeaponStance>)>,
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
    mut attachments: Query<(Entity, &mut EquipmentAttachment)>,
    worn: Query<(&WornEquipment, &ChildOf)>,
) {
    for (bone, mut attachment) in &mut attachments {
        let Ok((equipment, stance)) = actors.get(attachment.owner) else {
            continue;
        };
        if !equipment.is_changed() && !stance.is_changed() && !attachment.is_added() {
            continue;
        }
        let holstered = *stance == WeaponStance::Holstered;
        let slot = attachment.slot;
        let desired = equipment.get(slot).filter(|item| {
            let item_def = &items[*item];
            let matches_weapon = item_def.weapon().map(WeaponKind::handedness)
                == attachment.handedness
                && attachment.profile.is_none_or(|profile| {
                    item_def.weapon().map(crate::player::grip_profile) == Some(profile)
                });
            let matches_off_hand_gear = slot == EquipmentSlot::OffHand
                && attachment.profile.is_none()
                && item_def.weapon().is_none()
                && item_def.gear().is_some();
            matches_weapon || matches_off_hand_gear
        });
        let holster = desired
            .and_then(|item| match items[item].weapon() {
                Some(kind) => attachment
                    .profile_holsters
                    .iter()
                    .find_map(|&(profile, entity)| (profile == kind).then_some(entity)),
                None => attachment.gear_holster,
            })
            .or(attachment.holster);
        let mount = holster.filter(|_| holstered).unwrap_or(bone);
        let existing = attachment.worn.and_then(|entity| {
            worn.get(entity)
                .ok()
                .map(|(piece, parent)| (entity, piece.item, parent.parent()))
        });
        if let Some((entity, item, parent)) = existing {
            if Some(item) == desired {
                if parent != mount {
                    commands.entity(entity).insert(ChildOf(mount));
                }
                continue;
            }
            commands.entity(entity).despawn();
        }
        attachment.worn = desired
            .map(|item| spawn_worn(&items, &mut commands, &assets, &gltfs, slot, item, mount));
    }
}

fn spawn_worn(
    items: &Items,
    commands: &mut Commands,
    assets: &GameAssets,
    gltfs: &Assets<Gltf>,
    slot: EquipmentSlot,
    item: ItemKind,
    mount: Entity,
) -> Entity {
    let scene = gltfs
        .get(&assets.worn[&item])
        .expect("worn equipment models must remain loaded after asset validation")
        .scenes[0]
        .clone();
    commands
        .spawn((
            Name::new(format!("Worn {}", items[item].name())),
            WornEquipment { slot, item },
            PendingScene,
            WorldAssetRoot(scene),
            Transform::default(),
            ChildOf(mount),
        ))
        .observe(scene_ready)
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{attributes::MAX_RANK, content::test_items};
    #[test]
    fn insufficient_strength_leaves_both_hands_and_inventory_intact() {
        use EquipmentSlot::{MainHand, OffHand};

        let items = test_items();
        let strength = items[ItemKind::Trident]
            .gear()
            .expect("trident must be equippable")
            .minimum_strength;
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Shortsword, 2, items));
        assert!(bag.add(ItemKind::Trident, 1, items));
        let mut gear = Equipment::default();
        assert_eq!(
            gear.equip(&mut bag, ItemKind::Shortsword, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(
            gear.equip(&mut bag, ItemKind::Shortsword, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        for attempt in [
            gear.equip(&mut bag, ItemKind::Trident, strength - 1, MAX_RANK, items),
            gear.equip_in(
                &mut bag,
                MainHand,
                ItemKind::Trident,
                strength - 1,
                MAX_RANK,
                items,
            ),
        ] {
            assert_eq!(attempt, Err("Strength is too low to equip this item."));
        }
        assert_eq!(gear.get(MainHand), Some(ItemKind::Shortsword));
        assert_eq!(gear.get(OffHand), Some(ItemKind::Shortsword));
        assert_eq!(bag.count(ItemKind::Trident), 1);

        assert_eq!(
            gear.equip(&mut bag, ItemKind::Trident, strength, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(gear.get(MainHand), Some(ItemKind::Trident));
        assert_eq!(gear.get(OffHand), None);
        assert_eq!(bag.count(ItemKind::Shortsword), 2);
    }

    #[test]
    fn marksmanship_gates_the_musket_like_strength_gates_melee() {
        let items = test_items();
        let marksmanship = items[ItemKind::MethaneMusket]
            .ranged_minimum()
            .expect("musket must have a Marksmanship requirement");
        let strength = items[ItemKind::Trident]
            .gear()
            .expect("trident must be equippable")
            .minimum_strength;
        let mut bag = Inventory::default();
        let mut gear = Equipment::default();
        assert!(bag.add(ItemKind::MethaneMusket, 1, items));
        assert_eq!(
            gear.equip(
                &mut bag,
                ItemKind::MethaneMusket,
                MAX_RANK,
                marksmanship - 1,
                items
            ),
            Err("Marksmanship is too low to equip this item.")
        );
        assert_eq!(gear.get(EquipmentSlot::MainHand), None);
        assert_eq!(bag.count(ItemKind::MethaneMusket), 1);
        assert_eq!(
            gear.equip(
                &mut bag,
                ItemKind::MethaneMusket,
                MAX_RANK,
                marksmanship,
                items
            ),
            Ok(true)
        );
        assert_eq!(
            gear.get(EquipmentSlot::MainHand),
            Some(ItemKind::MethaneMusket)
        );
        assert!(bag.add(ItemKind::Trident, 1, items));
        assert_eq!(
            gear.equip(&mut bag, ItemKind::Trident, strength - 1, MAX_RANK, items),
            Err("Strength is too low to equip this item.")
        );
    }

    #[test]
    fn drawing_from_a_mixed_stack_takes_a_loaded_weapon_first() {
        let items = test_items();
        let mut bag = Inventory::default();
        let mut gear = Equipment::default();
        assert!(bag.deposit(ItemKind::MethaneMusket, 2, 1, items));
        gear.equip(&mut bag, ItemKind::MethaneMusket, MAX_RANK, MAX_RANK, items)
            .expect("the loaded musket equips");
        assert!(gear.is_loaded(EquipmentSlot::MainHand));
        assert_eq!(bag.count(ItemKind::MethaneMusket), 1);
        assert_eq!(bag.loaded_count(ItemKind::MethaneMusket), 0);
        gear.unequip(&mut bag, EquipmentSlot::MainHand, items)
            .expect("the bag accepts the unequipped musket");
        assert!(!gear.is_loaded(EquipmentSlot::MainHand));
        assert_eq!(bag.loaded_count(ItemKind::MethaneMusket), 1);
        // Re-equipping draws loaded first again, preserving the remainder.
        assert!(bag.deposit(ItemKind::MethaneMusket, 2, 1, items));
        gear.equip(&mut bag, ItemKind::MethaneMusket, MAX_RANK, MAX_RANK, items)
            .expect("re-equip draws loaded first");
        assert!(gear.is_loaded(EquipmentSlot::MainHand));
        assert_eq!(bag.count(ItemKind::MethaneMusket), 3);
        assert_eq!(bag.loaded_count(ItemKind::MethaneMusket), 1);
        // Swapping to another weapon returns the loaded musket to the bag.
        assert!(bag.add(ItemKind::Shortsword, 1, items));
        gear.equip(&mut bag, ItemKind::Shortsword, MAX_RANK, MAX_RANK, items)
            .expect("the shortsword displaces the musket");
        assert_eq!(
            gear.get(EquipmentSlot::MainHand),
            Some(ItemKind::Shortsword)
        );
        assert!(!gear.is_loaded(EquipmentSlot::MainHand));
        assert_eq!(bag.count(ItemKind::MethaneMusket), 4);
        assert_eq!(bag.loaded_count(ItemKind::MethaneMusket), 2);
    }

    #[test]
    fn equip_swap_unequip_conserve_items_and_update_defense() {
        let items = test_items();
        let field_armor = items[ItemKind::FieldArmor].gear().expect("field armor");
        let reinforced_armor = items[ItemKind::ReinforcedArmor]
            .gear()
            .expect("reinforced armor");
        let helmet = items[ItemKind::FieldHelmet].gear().expect("field helmet");
        let mut bag = Inventory::default();
        let mut gear = Equipment::default();
        assert!(bag.add(ItemKind::FieldArmor, 2, items));
        assert!(bag.add(ItemKind::ReinforcedArmor, 1, items));
        assert!(bag.add(ItemKind::FieldHelmet, 1, items));
        assert_eq!(
            gear.equip(&mut bag, ItemKind::FieldArmor, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(
            gear.equip(&mut bag, ItemKind::FieldHelmet, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(
            gear.total_defense(items, false),
            field_armor.defense.saturating_add(helmet.defense)
        );
        assert_eq!(bag.count(ItemKind::FieldArmor), 1);
        assert_eq!(
            gear.equip(
                &mut bag,
                ItemKind::ReinforcedArmor,
                MAX_RANK,
                MAX_RANK,
                items
            ),
            Ok(true)
        );
        assert_eq!(
            gear.total_defense(items, false),
            reinforced_armor.defense.saturating_add(helmet.defense)
        );
        assert_eq!(bag.count(ItemKind::FieldArmor), 2);
        assert_eq!(bag.count(ItemKind::ReinforcedArmor), 0);
        assert_eq!(gear.unequip(&mut bag, EquipmentSlot::Body, items), Ok(true));
        assert_eq!(gear.total_defense(items, false), helmet.defense);
        assert_eq!(bag.count(ItemKind::ReinforcedArmor), 1);
    }
    #[test]
    fn invalid_and_repeated_operations_preserve_ownership() {
        let items = test_items();
        let mut bag = Inventory::default();
        let mut gear = Equipment::default();
        assert!(
            gear.equip(&mut bag, ItemKind::FieldArmor, MAX_RANK, MAX_RANK, items)
                .is_err()
        );
        bag.add(ItemKind::Battery, 1, items);
        assert!(
            gear.equip(&mut bag, ItemKind::Battery, MAX_RANK, MAX_RANK, items)
                .is_err()
        );
        bag.add(ItemKind::FieldHelmet, 2, items);
        gear.equip(&mut bag, ItemKind::FieldHelmet, MAX_RANK, MAX_RANK, items)
            .expect("the owned field helmet must equip into the empty helmet slot");
        assert_eq!(
            gear.equip(&mut bag, ItemKind::FieldHelmet, MAX_RANK, MAX_RANK, items),
            Ok(false)
        );
        assert_eq!(bag.count(ItemKind::FieldHelmet), 1);
        assert_eq!(
            gear.unequip(&mut bag, EquipmentSlot::Body, items),
            Ok(false)
        );
        gear.unequip(&mut bag, EquipmentSlot::Helmet, items)
            .expect("the bag must accept the unequipped helmet");
        assert_eq!(bag.count(ItemKind::FieldHelmet), 2);
        assert_eq!(gear.total_defense(items, false), 0);
    }
    #[test]
    fn failed_swap_or_unequip_does_not_lose_equipment() {
        let items = test_items();
        let mut bag = Inventory::default();
        let mut gear = Equipment::default();
        bag.add(ItemKind::FieldArmor, 1, items);
        gear.equip(&mut bag, ItemKind::FieldArmor, MAX_RANK, MAX_RANK, items)
            .expect("the owned field armor must equip into the empty body slot");
        assert!(bag.add(ItemKind::ReinforcedArmor, 1, items));
        bag.next_key = u32::MAX;
        let before = bag.clone();
        assert!(
            gear.equip(
                &mut bag,
                ItemKind::ReinforcedArmor,
                MAX_RANK,
                MAX_RANK,
                items
            )
            .is_err()
        );
        assert!(gear.unequip(&mut bag, EquipmentSlot::Body, items).is_err());
        assert_eq!(gear.get(EquipmentSlot::Body), Some(ItemKind::FieldArmor));
        assert!(!gear.is_loaded(EquipmentSlot::Body));
        assert_eq!(bag, before);
    }
    #[test]
    fn dropping_bag_copies_does_not_remove_worn_items() {
        let mut bag = Inventory::default();
        let mut gear = Equipment::default();
        bag.add(ItemKind::FieldArmor, 2, test_items());
        gear.equip(
            &mut bag,
            ItemKind::FieldArmor,
            MAX_RANK,
            MAX_RANK,
            test_items(),
        )
        .expect("one of the two owned armor pieces must equip");
        let key = bag.entries().next().expect("bag armor").key;
        assert!(bag.drop_entry(key, 1, Some(Vec3::ZERO)).is_some());
        assert!(bag.drop_entry(key, 1, Some(Vec3::ZERO)).is_none());
        assert_eq!(gear.get(EquipmentSlot::Body), Some(ItemKind::FieldArmor));
        gear.unequip(&mut bag, EquipmentSlot::Body, test_items())
            .expect("the empty bag must accept the equipped armor");
        let key = bag.entries().next().expect("unequipped armor").key;
        assert!(bag.drop_entry(key, 1, Some(Vec3::ZERO)).is_some());
    }

    #[test]
    fn dual_wielding_conserves_weight_and_a_two_handed_swap_returns_both_swords() {
        use EquipmentSlot::{MainHand, OffHand};

        let items = test_items();
        let mut bag = Inventory::default();
        let mut equipment = Equipment::default();
        assert!(bag.add(ItemKind::Shortsword, 2, items));
        let sword_key = bag.entries().next().expect("first sword").key;
        assert!(bag.add(ItemKind::FieldSpear, 1, items));
        let weight_hg =
            items[ItemKind::Shortsword].weight_hg() * 2 + items[ItemKind::FieldSpear].weight_hg();
        assert_eq!(bag.carried_weight_hg(&equipment, items), weight_hg);
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::Shortsword, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::Shortsword, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(equipment.get(MainHand), Some(ItemKind::Shortsword));
        assert_eq!(equipment.get(OffHand), Some(ItemKind::Shortsword));
        assert_eq!(equipment.count(ItemKind::Shortsword), 2);
        assert_eq!(bag.carried_weight_hg(&equipment, items), weight_hg);
        assert!(bag.drop_entry(sword_key, 1, Some(Vec3::ZERO)).is_none());
        assert!(
            equipment
                .equip_in(
                    &mut bag,
                    OffHand,
                    ItemKind::FieldSpear,
                    MAX_RANK,
                    MAX_RANK,
                    items
                )
                .is_err()
        );

        assert_eq!(
            equipment.equip(&mut bag, ItemKind::FieldSpear, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(equipment.get(MainHand), Some(ItemKind::FieldSpear));
        assert_eq!(equipment.get(OffHand), None);
        assert!(equipment.off_hand_reserved(items));
        assert_eq!(bag.count(ItemKind::Shortsword), 2);
        assert_eq!(bag.carried_weight_hg(&equipment, items), weight_hg);
        assert!(
            equipment
                .equip_in(
                    &mut bag,
                    OffHand,
                    ItemKind::Shortsword,
                    MAX_RANK,
                    MAX_RANK,
                    items
                )
                .is_err()
        );
        assert!(equipment.valid_slots(items));

        assert_eq!(equipment.unequip(&mut bag, MainHand, items), Ok(true));
        assert_eq!(bag.carried_weight_hg(&equipment, items), weight_hg);
        assert_eq!(
            equipment.equip_in(
                &mut bag,
                OffHand,
                ItemKind::Shortsword,
                MAX_RANK,
                MAX_RANK,
                items
            ),
            Ok(true)
        );
        assert_eq!(equipment.get(MainHand), None);
        assert_eq!(equipment.get(OffHand), Some(ItemKind::Shortsword));
    }

    #[test]
    fn a_swap_that_cannot_store_both_displaced_weapons_preserves_bag_and_hands() {
        let items = test_items();
        let mut bag = Inventory::default();
        let mut equipment = Equipment::default();
        assert!(bag.add(ItemKind::Shortsword, 2, items));
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::Shortsword, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::Shortsword, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert!(bag.add(ItemKind::Trident, 1, items));
        // The first displaced weapon fits, but the second has no available key.
        bag.next_key = u32::MAX - 1;

        let before = equipment.clone();
        let carried = bag.clone();
        assert!(
            equipment
                .equip(&mut bag, ItemKind::Trident, MAX_RANK, MAX_RANK, items)
                .is_err()
        );
        assert_eq!(equipment, before);
        assert_eq!(bag, carried);
    }

    #[test]
    fn equipment_requests_require_an_inventory_or_equipment_menu_tab() {
        use bevy::state::app::StatesPlugin;
        let mut app = App::new();
        app.insert_resource(test_items().clone());
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<GameState>()
            .init_resource::<InventoryNotice>()
            .init_resource::<PlayerMenu>()
            .add_observer(equip)
            .add_observer(unequip);
        app.finish();
        app.cleanup();
        app.world_mut().spawn((
            Player::default(),
            AttributeRanks::default().with_rank(AttributeId::Strength, MAX_RANK),
        ));
        app.world_mut()
            .actor_data_mut::<Inventory>()
            .add(ItemKind::FieldArmor, 1, test_items());
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        let request = |world: &World| EquipRequest {
            key: world
                .actor_data::<Inventory>()
                .entries_of(ItemKind::FieldArmor)
                .next()
                .expect("bag armor")
                .key,
            slot: None,
        };
        let world = app.world_mut();
        world.trigger(request(world));
        assert_eq!(
            app.world()
                .actor_data::<Equipment>()
                .get(EquipmentSlot::Body),
            None
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::FieldArmor),
            1
        );
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Equipment);
        let world = app.world_mut();
        world.trigger(request(world));
        assert_eq!(
            app.world()
                .actor_data::<Equipment>()
                .get(EquipmentSlot::Body),
            Some(ItemKind::FieldArmor)
        );
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Inventory);
        app.world_mut().trigger(UnequipRequest(EquipmentSlot::Body));
        assert_eq!(
            app.world()
                .actor_data::<Equipment>()
                .get(EquipmentSlot::Body),
            None
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::FieldArmor),
            1
        );
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Equipment);
        let world = app.world_mut();
        world.trigger(request(world));
        assert_eq!(
            app.world()
                .actor_data::<Equipment>()
                .get(EquipmentSlot::Body),
            Some(ItemKind::FieldArmor)
        );
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Inventory);
        app.world_mut().trigger(UnequipRequest(EquipmentSlot::Body));
        assert_eq!(
            app.world()
                .actor_data::<Equipment>()
                .get(EquipmentSlot::Body),
            None
        );
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::FieldArmor),
            1
        );
    }

    #[test]
    fn background_weapons_enforce_catalog_strength_and_use_existing_combat_profiles() {
        let items = test_items();
        for (id, profile) in [
            ("dagger", WeaponKind::Shortsword),
            ("longsword", WeaponKind::Shortsword),
            ("halberd", WeaponKind::Spear),
            ("pickaxe", WeaponKind::Shortsword),
        ] {
            let item = ItemKind::parse(id).expect("valid item ID");
            let strength = items[item]
                .gear()
                .expect("background weapon")
                .minimum_strength;
            let mut bag = Inventory::default();
            let mut gear = Equipment::default();
            assert!(bag.add(item, 1, items));
            assert_eq!(
                gear.equip(&mut bag, item, strength - 1, MAX_RANK, items),
                Err("Strength is too low to equip this item."),
                "{id}"
            );
            assert_eq!(bag.count(item), 1);
            assert_eq!(
                gear.equip(&mut bag, item, strength, MAX_RANK, items),
                Ok(true)
            );
            assert_eq!(gear.get(EquipmentSlot::MainHand), Some(item));
            let (actual_profile, _) = items[item].attack().expect("melee weapon");
            assert_eq!(actual_profile, profile);
            assert_eq!(gear.off_hand_reserved(items), profile == WeaponKind::Spear);
        }
    }

    #[test]
    fn background_shields_require_strength_and_defend_only_while_blocking() {
        let items = test_items();
        for id in ["heavy_shield", "light_shield"] {
            let item = ItemKind::parse(id).expect("valid item ID");
            let shield = items[item].gear().expect("background shield");
            let mut bag = Inventory::default();
            let mut gear = Equipment::default();
            assert!(bag.add(item, 1, items));
            assert_eq!(
                gear.equip(&mut bag, item, shield.minimum_strength - 1, MAX_RANK, items),
                Err("Strength is too low to equip this item."),
                "{id}"
            );
            assert_eq!(bag.count(item), 1);
            assert_eq!(
                gear.equip(&mut bag, item, shield.minimum_strength, MAX_RANK, items),
                Ok(true)
            );
            assert_eq!(gear.get(EquipmentSlot::OffHand), Some(item));
            assert!(gear.has_shield(items));
            assert_eq!(gear.total_defense(items, false), 0);
            assert_eq!(gear.total_defense(items, true), shield.defense);
        }
    }

    #[test]
    fn carapace_shield_enforces_strength_slot_pairing_and_conditional_defense() {
        let items = test_items();
        let shield = items[ItemKind::CarapaceShield]
            .gear()
            .expect("carapace shield");
        let armor = items[ItemKind::FieldArmor].gear().expect("field armor");
        let helmet = items[ItemKind::FieldHelmet].gear().expect("field helmet");
        let passive_defense = armor.defense.saturating_add(helmet.defense);
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::CarapaceShield, 1, items));
        assert!(bag.add(ItemKind::FieldArmor, 1, items));
        assert!(bag.add(ItemKind::FieldHelmet, 1, items));
        assert!(bag.add(ItemKind::Shortsword, 2, items));
        assert!(bag.add(ItemKind::FieldSpear, 1, items));

        let mut gear = Equipment::default();
        assert_eq!(
            gear.equip(
                &mut bag,
                ItemKind::CarapaceShield,
                shield.minimum_strength - 1,
                MAX_RANK,
                items
            ),
            Err("Strength is too low to equip this item.")
        );
        assert_eq!(gear.get(EquipmentSlot::OffHand), None);

        assert_eq!(
            gear.equip(&mut bag, ItemKind::FieldArmor, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(
            gear.equip(&mut bag, ItemKind::FieldHelmet, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(
            gear.equip(
                &mut bag,
                ItemKind::CarapaceShield,
                shield.minimum_strength,
                MAX_RANK,
                items
            ),
            Ok(true)
        );
        assert_eq!(
            gear.get(EquipmentSlot::OffHand),
            Some(ItemKind::CarapaceShield)
        );
        assert!(gear.has_shield(items));
        assert_eq!(gear.total_defense(items, false), passive_defense);
        assert_eq!(
            gear.total_defense(items, true),
            passive_defense.saturating_add(shield.defense)
        );

        // Equipping a two-handed weapon displaces the shield back to the bag.
        assert_eq!(
            gear.equip(&mut bag, ItemKind::FieldSpear, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(gear.get(EquipmentSlot::OffHand), None);
        assert_eq!(bag.count(ItemKind::CarapaceShield), 1);
        assert_eq!(
            gear.equip_in(
                &mut bag,
                EquipmentSlot::OffHand,
                ItemKind::CarapaceShield,
                MAX_RANK,
                MAX_RANK,
                items
            ),
            Err("The main-hand weapon uses both hands.")
        );

        // Equipping an off-hand weapon displaces the shield, and vice versa.
        assert_eq!(
            gear.equip(&mut bag, ItemKind::Shortsword, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(
            gear.equip(&mut bag, ItemKind::Shortsword, MAX_RANK, MAX_RANK, items),
            Ok(true)
        );
        assert_eq!(gear.get(EquipmentSlot::OffHand), Some(ItemKind::Shortsword));
        assert_eq!(
            gear.equip(
                &mut bag,
                ItemKind::CarapaceShield,
                MAX_RANK,
                MAX_RANK,
                items
            ),
            Ok(true)
        );
        assert_eq!(
            gear.get(EquipmentSlot::OffHand),
            Some(ItemKind::CarapaceShield)
        );
        assert_eq!(bag.count(ItemKind::Shortsword), 1);
    }

    #[test]
    fn background_armor_sets_equip_gate_strength_and_apply_defense() {
        let items = test_items();
        let pieces = [
            ("heavy_armor", EquipmentSlot::Body, 5_u16, 10_u8),
            ("heavy_helmet", EquipmentSlot::Helmet, 3, 7),
            ("mining_gear", EquipmentSlot::Body, 3, 5),
            ("miner_helmet", EquipmentSlot::Helmet, 2, 4),
            ("guard_armor", EquipmentSlot::Body, 4, 6),
            ("guard_helmet", EquipmentSlot::Helmet, 2, 4),
            ("common_clothes", EquipmentSlot::Body, 2, 1),
            ("explorer_hat", EquipmentSlot::Helmet, 1, 1),
            ("robes", EquipmentSlot::Body, 1, 1),
            ("fine_clothes", EquipmentSlot::Body, 1, 1),
        ];

        for (id, slot, defense, min_strength) in pieces {
            let item = ItemKind::parse(id).expect("valid roster armor id");
            items
                .require(item)
                .expect("roster armor item must exist in catalog");
            let mut bag = Inventory::default();
            assert!(bag.add(item, 1, items));
            let mut gear = Equipment::default();

            if min_strength > 1 {
                assert_eq!(
                    gear.equip(&mut bag, item, min_strength - 1, 1, items),
                    Err("Strength is too low to equip this item."),
                    "{id} should reject strength below {min_strength}"
                );
                assert_eq!(gear.get(slot), None);
            }

            assert_eq!(
                gear.equip(&mut bag, item, min_strength, 1, items),
                Ok(true),
                "{id} should equip at strength {min_strength}"
            );
            assert_eq!(gear.get(slot), Some(item));
            assert_eq!(gear.total_defense(items, false), defense);
        }

        // Paired background sets stack body + helmet defense cleanly at their roster Strengths.
        let paired_sets = [
            ("heavy_armor", "heavy_helmet", 17_u8, 8_u16),
            ("mining_gear", "miner_helmet", 12, 5),
            ("guard_armor", "guard_helmet", 10, 6),
            ("common_clothes", "explorer_hat", 10, 3),
        ];
        for (body_id, helmet_id, strength, total) in paired_sets {
            let body = ItemKind::parse(body_id).expect("valid body id");
            let helmet = ItemKind::parse(helmet_id).expect("valid helmet id");
            let mut bag = Inventory::default();
            assert!(bag.add(body, 1, items));
            assert!(bag.add(helmet, 1, items));
            let mut gear = Equipment::default();
            assert_eq!(gear.equip(&mut bag, body, strength, 1, items), Ok(true));
            assert_eq!(gear.equip(&mut bag, helmet, strength, 1, items), Ok(true));
            assert_eq!(gear.total_defense(items, false), total);
        }
    }
}
