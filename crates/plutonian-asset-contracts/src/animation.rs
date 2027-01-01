//! The character clip layout, the weapon profiles that slice it
//! and the `PetVellik` staging contract.

use glam::Vec3;
use plutonian_content::WeaponKind;

/// Clips in one locomotion block, in the gameplay `Gait` order.
pub const LOCOMOTION_LEN: usize = 11;
/// Offset of the first backward walk within a locomotion block;
/// every clip from here to the end of the block is a directional walk.
pub const DIRECTIONAL_WALK_START: usize = 4;
const SPEAR_LOCOMOTION_START: usize = LOCOMOTION_LEN;
pub const SWORD_LOCOMOTION_START: usize = LOCOMOTION_LEN * 2;
const SPEAR_THRUST_CLIP: usize = LOCOMOTION_LEN * 3;
const SWORD_MAIN_SLASH_CLIP: usize = SPEAR_THRUST_CLIP + 1;
const SWORD_OFF_SLASH_CLIP: usize = SWORD_MAIN_SLASH_CLIP + 1;
pub const SWORD_SLASH_CLIPS: [usize; 2] = [SWORD_MAIN_SLASH_CLIP, SWORD_OFF_SLASH_CLIP];
pub const ACTOR_DEATH_CLIP: usize = SWORD_OFF_SLASH_CLIP + 1;
pub const MUSKET_IDLE_CLIP: usize = ACTOR_DEATH_CLIP + 1;
pub const MUSKET_AIM_CLIP: usize = MUSKET_IDLE_CLIP + 1;
pub const MUSKET_FIRE_CLIP: usize = MUSKET_AIM_CLIP + 1;
pub const MUSKET_RELOAD_CLIP: usize = MUSKET_FIRE_CLIP + 1;
pub const PISTOL_IDLE_CLIP: usize = MUSKET_RELOAD_CLIP + 1;
pub const PISTOL_MAIN_AIM_CLIP: usize = PISTOL_IDLE_CLIP + 1;
pub const PISTOL_OFF_AIM_CLIP: usize = PISTOL_MAIN_AIM_CLIP + 1;
pub const PISTOL_MAIN_FIRE_CLIP: usize = PISTOL_OFF_AIM_CLIP + 1;
pub const PISTOL_OFF_FIRE_CLIP: usize = PISTOL_MAIN_FIRE_CLIP + 1;
pub const PISTOL_MAIN_RELOAD_CLIP: usize = PISTOL_OFF_FIRE_CLIP + 1;
pub const PISTOL_OFF_RELOAD_CLIP: usize = PISTOL_MAIN_RELOAD_CLIP + 1;
pub const SHIELD_RAISE_CLIP: usize = PISTOL_OFF_RELOAD_CLIP + 1;
pub const SHIELD_LOWER_CLIP: usize = SHIELD_RAISE_CLIP + 1;
pub const SHIELD_BLOCK_IDLE_CLIP: usize = SHIELD_LOWER_CLIP + 1;
pub const POWER_CAST_CLIP: usize = SHIELD_BLOCK_IDLE_CLIP + 1;
const STAFF_LOCOMOTION_START: usize = POWER_CAST_CLIP + 1;
const STAFF_SWEEP_CLIP: usize = STAFF_LOCOMOTION_START + LOCOMOTION_LEN;
pub const FIST_LOCOMOTION_START: usize = STAFF_SWEEP_CLIP + 1;
const FIST_MAIN_PUNCH_CLIP: usize = FIST_LOCOMOTION_START + LOCOMOTION_LEN;
const FIST_OFF_PUNCH_CLIP: usize = FIST_MAIN_PUNCH_CLIP + 1;
pub const FIST_PUNCH_CLIPS: [usize; 2] = [FIST_MAIN_PUNCH_CLIP, FIST_OFF_PUNCH_CLIP];
pub const PET_VELLIK_CLIP: usize = FIST_OFF_PUNCH_CLIP + 1;

pub const CLIPS: [&str; PET_VELLIK_CLIP + 1] = [
    "Idle",
    "Walk",
    "Run",
    "Jump",
    "WalkBack",
    "StrafeLeft",
    "StrafeRight",
    "WalkForwardLeft",
    "WalkForwardRight",
    "WalkBackLeft",
    "WalkBackRight",
    "SpearIdle",
    "SpearWalk",
    "SpearRun",
    "SpearJump",
    "SpearWalkBack",
    "SpearStrafeLeft",
    "SpearStrafeRight",
    "SpearWalkForwardLeft",
    "SpearWalkForwardRight",
    "SpearWalkBackLeft",
    "SpearWalkBackRight",
    "SwordIdle",
    "SwordWalk",
    "SwordRun",
    "SwordJump",
    "SwordWalkBack",
    "SwordStrafeLeft",
    "SwordStrafeRight",
    "SwordWalkForwardLeft",
    "SwordWalkForwardRight",
    "SwordWalkBackLeft",
    "SwordWalkBackRight",
    "SpearThrust",
    "SwordMainSlash",
    "SwordOffSlash",
    "PlutonianDeath",
    "MusketIdle",
    "MusketAim",
    "MusketFire",
    "MusketReload",
    "PistolIdle",
    "PistolMainAim",
    "PistolOffAim",
    "PistolMainFire",
    "PistolOffFire",
    "PistolMainReload",
    "PistolOffReload",
    "ShieldRaise",
    "ShieldLower",
    "ShieldBlockIdle",
    "PowerCast",
    "StaffIdle",
    "StaffWalk",
    "StaffRun",
    "StaffJump",
    "StaffWalkBack",
    "StaffStrafeLeft",
    "StaffStrafeRight",
    "StaffWalkForwardLeft",
    "StaffWalkForwardRight",
    "StaffWalkBackLeft",
    "StaffWalkBackRight",
    "StaffSweep",
    "FistIdle",
    "FistWalk",
    "FistRun",
    "FistJump",
    "FistWalkBack",
    "FistStrafeLeft",
    "FistStrafeRight",
    "FistWalkForwardLeft",
    "FistWalkForwardRight",
    "FistWalkBackLeft",
    "FistWalkBackRight",
    "FistMainPunch",
    "FistOffPunch",
    "PetVellik",
];

/// The attack clips a profile plays.
#[derive(Clone, Copy)]
pub enum AttackClips {
    /// Ranged profiles never swing.
    None,
    /// One clip drives the main-hand swing.
    Shared(usize),
    /// One clip per hand, main then off.
    PerHand([usize; 2]),
}

/// Where one weapon profile's clips sit in [`CLIPS`], and which grip carries
/// its worn model. A new profile is an entry here plus its clips.
pub struct ProfileClips {
    pub profile: WeaponKind,
    /// First clip of the profile's [`LOCOMOTION_LEN`]-clip carry block, when
    /// it has one; ranged carries are layered by `ranged_pose` instead.
    locomotion: Option<usize>,
    attack: AttackClips,
    /// The profile whose authored grip socket mounts the worn model.
    pub grip: WeaponKind,
}

impl ProfileClips {
    pub fn locomotion_start(&self) -> Option<usize> {
        self.locomotion
    }

    pub fn locomotion(&self) -> Option<std::ops::Range<usize>> {
        self.locomotion.map(|start| start..start + LOCOMOTION_LEN)
    }

    pub fn attack(&self) -> AttackClips {
        self.attack
    }

    pub fn attack_clips(&self) -> &[usize] {
        match &self.attack {
            AttackClips::None => &[],
            AttackClips::Shared(clip) => std::slice::from_ref(clip),
            AttackClips::PerHand(clips) => clips,
        }
    }
}

pub const PROFILE_CLIPS: [ProfileClips; 5] = [
    ProfileClips {
        profile: WeaponKind::Spear,
        locomotion: Some(SPEAR_LOCOMOTION_START),
        attack: AttackClips::Shared(SPEAR_THRUST_CLIP),
        grip: WeaponKind::Spear,
    },
    ProfileClips {
        profile: WeaponKind::Staff,
        locomotion: Some(STAFF_LOCOMOTION_START),
        attack: AttackClips::Shared(STAFF_SWEEP_CLIP),
        grip: WeaponKind::Spear,
    },
    ProfileClips {
        profile: WeaponKind::Shortsword,
        locomotion: Some(SWORD_LOCOMOTION_START),
        attack: AttackClips::PerHand(SWORD_SLASH_CLIPS),
        grip: WeaponKind::Shortsword,
    },
    ProfileClips {
        profile: WeaponKind::Musket,
        locomotion: None,
        attack: AttackClips::None,
        grip: WeaponKind::Musket,
    },
    ProfileClips {
        profile: WeaponKind::Pistol,
        locomotion: None,
        attack: AttackClips::None,
        grip: WeaponKind::Pistol,
    },
];

pub fn profile_clips(profile: WeaponKind) -> &'static ProfileClips {
    PROFILE_CLIPS
        .iter()
        .find(|clips| clips.profile == profile)
        .expect("every weapon profile declares its clip layout")
}

/// Directional walks are contiguous within the unarmed set and each
/// profile's locomotion set.
pub fn directional_walk_clips() -> impl Iterator<Item = &'static str> {
    std::iter::once(0)
        .chain(
            PROFILE_CLIPS
                .iter()
                .filter_map(ProfileClips::locomotion_start),
        )
        .chain(std::iter::once(FIST_LOCOMOTION_START))
        .flat_map(|start| &CLIPS[start + DIRECTIONAL_WALK_START..start + LOCOMOTION_LEN])
        .copied()
}

/// Shared timing and Vellik-relative staging contract for the `PetVellik` action.
/// Both `crates/plutonian-assets/src/asset_check` and runtime petting playback/reaction (#771) read this
/// data so validation and gameplay stay in lockstep.
#[derive(Clone, Copy, Debug)]
pub struct PetVellikContract {
    /// Player ground stance position relative to the Vellik root (Bevy meters, Y up, Vellik +Z forward).
    pub stance_offset_m: Vec3,
    /// Unit horizontal facing direction of the player relative to the Vellik (Bevy coordinates).
    pub facing_in_vellik: Vec3,
    /// Hand contact point on the front of the Vellik's head relative to the Vellik root (Bevy meters).
    pub contact_point_m: Vec3,
    /// Start of the gentle stroke across the Vellik's head, in seconds from clip start (24 fps).
    pub stroke_start_s: f32,
    /// End of the gentle stroke before withdrawal, in seconds from clip start (24 fps).
    pub stroke_end_s: f32,
    /// Full clip duration / recovery end back to relaxed idle, in seconds (24 fps).
    pub recovery_end_s: f32,
}

pub const PET_VELLIK: PetVellikContract = PetVellikContract {
    stance_offset_m: Vec3::new(0.0, 0.0, 2.25),
    facing_in_vellik: Vec3::NEG_Z,
    contact_point_m: Vec3::new(0.0, 1.24, 1.52),
    stroke_start_s: 0.625,
    stroke_end_s: 1.625,
    recovery_end_s: 2.25,
};
