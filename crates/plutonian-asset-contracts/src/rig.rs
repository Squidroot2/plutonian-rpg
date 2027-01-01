//! Character rig names that gameplay binds to and the asset checker verifies on shipped GLBs.

use glam::Vec3;
use plutonian_content::{EquipmentSlot, Handedness, WeaponKind};

/// One character-model socket that can display equipped gear. A `profile`
/// routes one weapon profile to its authored grip; `None` accepts any gear
/// whose handedness matches. A `holster_bone` names the authored node for
/// the holstered pose, `gear_holster_bone`
/// overrides that for non-weapon off-hand gear, and `profile_holsters`
/// overrides the weapon holster for specific weapon profiles sharing a grip.
#[derive(Clone, Copy)]
pub struct SocketDef {
    pub bone: &'static str,
    pub slot: EquipmentSlot,
    pub hands: Option<Handedness>,
    pub profile: Option<WeaponKind>,
    pub holster_bone: Option<&'static str>,
    pub gear_holster_bone: Option<&'static str>,
    pub profile_holsters: &'static [(WeaponKind, &'static str)],
}

pub const SPINE_BONE: &str = "spine";
/// Mounts helmets and head growths.
pub const HEAD_BONE: &str = "head";
pub const MUSKET_GRIP: &str = "musket_grip";
pub const RIGHT_SWORD_GRIP: &str = "sword_grip_right";
pub const LEFT_SWORD_GRIP: &str = "sword_grip_left";
pub const SHIELD_HOLSTER_BONE: &str = "shield_holster";
pub const STAFF_HOLSTER_BONE: &str = "staff_holster";
pub const MUSKET_HOLSTER_BONE: &str = "musket_holster";
pub const POLEARM_HOLSTER_BONE: &str = "polearm_holster";
pub const RIGHT_HIP_HOLSTER_BONE: &str = "right_hip_holster";
pub const LEFT_HIP_HOLSTER_BONE: &str = "left_hip_holster";
pub const PISTOL_HOLSTER_RIGHT_BONE: &str = "pistol_holster_right";
pub const PISTOL_HOLSTER_LEFT_BONE: &str = "pistol_holster_left";
pub const HOLSTER_ROOT_BONE: &str = "root";
/// Shared unnormalized spine-plane direction used by back-slung holsters, matching `scripts/blender/assets.py`.
pub const BACK_SLING_DIRECTION: Vec3 = Vec3::new(0.62, 0.78, 0.0);
pub const EQUIPMENT_SOCKETS: [SocketDef; 6] = [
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
        bone: HEAD_BONE,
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

/// Upper arm and forearm, in main-hand then off-hand order.
pub const WEAPON_ARM_BONES: [[&str; 2]; 2] = [["arm-1", "forearm-1"], ["arm1", "forearm1"]];

pub const LANTERN_WORN_MODEL: &str = "models/ilos_lantern_worn.glb";
pub const LANTERN_BELT_BONE: &str = "lantern_belt";
pub const LANTERN_GLASS_NODE: &str = "Lantern glass";
