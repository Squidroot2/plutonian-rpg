//! Ilo's belt lantern: restoration with a single battery, toggleable warm pool light,
//! and belt visual mount bound directly to the player's `lantern_belt` rig bone.

use bevy::{gltf::Gltf, prelude::*, world_serialization::WorldInstanceReady};

use crate::{
    GameState,
    audio_mix::{AudioCategory, EffectsVolume, categorized},
    combat::Dead,
    controls::{Control, Keybinds},
    enemy::no_dialogue,
    inventory::{Inventory, InventoryNotice, ItemKind},
    loading::{GameAssets, PendingScene, scene_ready},
    player::Player,
    player_menu::PlayerMenu,
};

pub const LANTERN_WORN_MODEL: &str = "models/ilos_lantern_worn.glb";
pub const LANTERN_BELT_BONE: &str = "lantern_belt";
pub const LANTERN_GLASS_NODE: &str = "Lantern glass";
/// Starting pool range (meters): reveals footing and nearby shapes while leaving distant walls dark.
pub const LANTERN_LIGHT_RANGE_M: f32 = 8.0;
pub const LANTERN_LIGHT_COLOR: Color = Color::srgb(1.0, 0.58, 0.24);
pub const LANTERN_LIGHT_INTENSITY: f32 = 24_000.0;

const LIT_GLASS_COLOR: Color = Color::srgb(1.0, 0.68, 0.30);
const LIT_GLASS_EMISSIVE: LinearRgba = LinearRgba::new(3.6, 1.55, 0.32, 1.0);
/// Offset from the belt mount down to the lantern glass core (in bone-local Bevy Y-down).
const LIGHT_LOCAL_OFFSET: Vec3 = Vec3::new(0.0, -0.12, 0.0);

/// Saved and live state of Ilo's belt lantern on the player.
#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub struct LanternState {
    pub owned: bool,
    pub restored: bool,
    pub ever_lit: bool,
    pub lit: bool,
}

impl LanternState {
    pub fn is_valid(&self) -> bool {
        (!self.restored || self.owned)
            && (!self.ever_lit || self.restored)
            && (!self.lit || self.ever_lit)
    }

    /// Toggle the lantern when owned and restored; does nothing while unowned or dead.
    pub fn toggle(&mut self) -> bool {
        if !self.owned || !self.restored {
            return false;
        }
        self.lit = !self.lit;
        if self.lit {
            self.ever_lit = true;
        }
        true
    }
}

/// Request restoring Ilo's dead lantern using one carried battery.
#[derive(Event)]
pub struct RestoreLantern;

#[derive(Component)]
pub struct LanternAttachment {
    owner: Entity,
    spawned: Option<Entity>,
}

/// Marker on the spawned belt lantern scene entity.
#[derive(Component)]
pub struct WornLantern {
    pub owner: Entity,
}

/// Marker on the lantern's `PointLight` child so tests and capture tools can inspect it.
#[derive(Component)]
pub struct LanternLight;

#[derive(Component)]
struct LanternGlass {
    surface: Entity,
    dark: Handle<StandardMaterial>,
    lit: Handle<StandardMaterial>,
}

pub struct LanternPlugin;

impl Plugin for LanternPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(restore_lantern)
            .add_systems(
                PreUpdate,
                toggle_lantern
                    .after(crate::pause::PauseInputSystems)
                    .run_if(crate::world::transfer::input_unlocked)
                    .run_if(in_state(GameState::Playing))
                    .run_if(no_dialogue),
            )
            .add_systems(
                Update,
                (
                    sync_lantern_ownership.run_if(in_state(GameState::Playing)),
                    (
                        sync_lantern_mount.run_if(resource_exists::<GameAssets>),
                        bind_lantern_glass.run_if(resource_exists::<Assets<StandardMaterial>>),
                        sync_lantern_illumination,
                    )
                        .chain(),
                ),
            );
    }
}

fn sync_lantern_ownership(mut players: Query<(Ref<Inventory>, &mut LanternState), With<Player>>) {
    let Ok((inventory, mut lantern)) = players.single_mut() else {
        return;
    };
    if !inventory.is_changed() && !lantern.is_added() {
        return;
    }
    if inventory.count(ItemKind::IlosLantern) > 0 && !lantern.owned {
        lantern.owned = true;
    }
}

fn restore_lantern(
    _request: On<RestoreLantern>,
    state: Res<State<GameState>>,
    mut players: Query<(&mut Inventory, &mut LanternState), (With<Player>, Without<Dead>)>,
    mut notice: ResMut<InventoryNotice>,
    assets: Option<Res<GameAssets>>,
    effects: Option<Res<EffectsVolume>>,
    mut commands: Commands,
) {
    if *state.get() != GameState::Playing {
        return;
    }
    let Ok((mut bag, mut lantern)) = players.single_mut() else {
        return;
    };
    if bag.count(ItemKind::IlosLantern) == 0 {
        notice.0 = "You do not have Ilo's lantern.".into();
        return;
    }
    lantern.owned = true;
    if lantern.restored {
        notice.0 = "Ilo's lantern is already restored.".into();
        return;
    }
    if !bag.remove(ItemKind::Battery, 1) {
        notice.0 = "Needs a battery to restore.".into();
        return;
    }
    lantern.restored = true;
    // Stay off on restoration so lighting it for the first time is the player's own action.
    lantern.lit = false;
    notice.0 = "Restored Ilo's lantern.".into();
    if let Some(assets) = assets {
        let effects_level = effects.as_deref().map_or(1.0, |volume| volume.0);
        commands.spawn((
            AudioPlayer::new(assets.equip_sound.clone()),
            categorized(
                AudioCategory::Effects,
                PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(0.25)),
                effects_level,
            ),
        ));
    }
}

fn toggle_lantern(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    bindings: Res<Keybinds>,
    menu: Option<Res<PlayerMenu>>,
    mut players: Query<&mut LanternState, (With<Player>, Without<Dead>)>,
) {
    if menu.is_some_and(|menu| menu.is_open()) {
        return;
    }
    if !bindings.just_pressed_any(Control::Lantern, &keys, &mouse) {
        return;
    }
    let Ok(mut lantern) = players.single_mut() else {
        return;
    };
    lantern.toggle();
}

/// Attach [`LanternAttachment`] to the player rig's `lantern_belt` bone once its scene spawns.
pub fn bind_lantern_attachment(
    event: On<WorldInstanceReady>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    names: Query<&Name>,
    bound: Query<&LanternAttachment>,
    mut commands: Commands,
) {
    let Ok(owner) = parents.get(event.entity).map(ChildOf::parent) else {
        return;
    };
    let Some(bone) = children.iter_descendants(event.entity).find(|&entity| {
        names
            .get(entity)
            .is_ok_and(|name| name.as_str() == LANTERN_BELT_BONE)
    }) else {
        return;
    };
    commands.entity(bone).insert(LanternAttachment {
        owner,
        spawned: bound.get(bone).ok().and_then(|existing| existing.spawned),
    });
}

fn sync_lantern_mount(
    assets: Res<GameAssets>,
    gltfs: Res<Assets<Gltf>>,
    owners: Query<Ref<LanternState>>,
    mut mounts: Query<(Entity, &mut LanternAttachment)>,
    mut commands: Commands,
) {
    for (bone, mut mount) in &mut mounts {
        let Ok(lantern) = owners.get(mount.owner) else {
            continue;
        };
        if !lantern.is_changed() && !mount.is_added() {
            continue;
        }
        if lantern.owned {
            if mount.spawned.is_some() {
                continue;
            }
            let Some(scene) = gltfs
                .get(&assets.lantern_worn)
                .and_then(|gltf| gltf.scenes.first())
                .cloned()
            else {
                continue;
            };
            let entity = commands
                .spawn((
                    Name::new("Worn Ilo's lantern"),
                    WornLantern { owner: mount.owner },
                    PendingScene,
                    WorldAssetRoot(scene),
                    Transform::default(),
                    ChildOf(bone),
                ))
                .observe(scene_ready)
                .id();
            mount.spawned = Some(entity);
        } else if let Some(entity) = mount.spawned.take() {
            commands.entity(entity).despawn();
        }
    }
}

fn bind_lantern_glass(
    surfaces: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>, &ChildOf),
        Added<MeshMaterial3d<StandardMaterial>>,
    >,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    worn: Query<&WornLantern>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    for (surface, material, parent) in &surfaces {
        let node = parent.parent();
        if !names
            .get(node)
            .is_ok_and(|name| name.as_str() == LANTERN_GLASS_NODE)
        {
            continue;
        }
        // Only bind glasses mounted inside a worn belt lantern, never floor pickups.
        let mut cursor = node;
        let mut under_worn = false;
        while let Ok(up) = parents.get(cursor) {
            cursor = up.parent();
            if worn.contains(cursor) {
                under_worn = true;
                break;
            }
        }
        if !under_worn {
            continue;
        }
        let lit = StandardMaterial {
            base_color: LIT_GLASS_COLOR,
            emissive: LIT_GLASS_EMISSIVE,
            ..materials.get(&material.0).cloned().unwrap_or_default()
        };
        commands.entity(node).insert(LanternGlass {
            surface,
            dark: material.0.clone(),
            lit: materials.add(lit),
        });
    }
}

fn sync_lantern_illumination(
    owners: Query<Ref<LanternState>>,
    worn: Query<(Entity, Ref<WornLantern>, Option<&Children>)>,
    lights: Query<(), With<LanternLight>>,
    glasses: Query<(Ref<LanternGlass>, &ChildOf)>,
    parents: Query<&ChildOf>,
    mut commands: Commands,
) {
    for (entity, lantern_worn, children) in &worn {
        let Ok(state) = owners.get(lantern_worn.owner) else {
            continue;
        };
        if !state.is_changed() && !lantern_worn.is_added() {
            continue;
        }
        let existing_light = children
            .into_iter()
            .flatten()
            .find(|&&child| lights.contains(child));
        if state.lit {
            if existing_light.is_none() {
                commands.spawn((
                    Name::new("Ilo's lantern light"),
                    LanternLight,
                    PointLight {
                        color: LANTERN_LIGHT_COLOR,
                        intensity: LANTERN_LIGHT_INTENSITY,
                        range: LANTERN_LIGHT_RANGE_M,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_translation(LIGHT_LOCAL_OFFSET),
                    ChildOf(entity),
                ));
            }
        } else if let Some(&light) = existing_light {
            commands.entity(light).despawn();
        }
    }

    for (glass, parent) in &glasses {
        let mut cursor = parent.parent();
        let mut owner = None;
        loop {
            if let Ok((_, worn_lantern, _)) = worn.get(cursor) {
                owner = Some(worn_lantern.owner);
                break;
            }
            let Ok(up) = parents.get(cursor) else {
                break;
            };
            cursor = up.parent();
        }
        let Some(owner) = owner else {
            continue;
        };
        let Ok(state) = owners.get(owner) else {
            continue;
        };
        if !state.is_changed() && !glass.is_added() {
            continue;
        }
        let material = if state.lit { &glass.lit } else { &glass.dark };
        commands
            .entity(glass.surface)
            .insert(MeshMaterial3d(material.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{content::test_items, player::PlayerWorldExt};
    use bevy::state::app::StatesPlugin;

    fn lantern_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, LanternPlugin))
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<Keybinds>()
            .init_resource::<crate::dialogue::Dialogue>()
            .init_resource::<InventoryNotice>()
            .insert_resource(test_items().clone());
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.world_mut().spawn(Player::default());
        app.update();
        app
    }

    #[test]
    fn restore_spends_exactly_one_battery_once_and_keeps_lantern_off_until_toggled() {
        let mut app = lantern_app();
        let items = test_items();

        // Unowned lantern cannot be toggled or restored.
        assert!(!app.world_mut().actor_data_mut::<LanternState>().toggle());
        app.world_mut().trigger(RestoreLantern);
        app.update();
        assert_eq!(
            *app.world().actor_data::<LanternState>(),
            LanternState::default()
        );

        // Pick up lantern with no battery: owned, still dead, cannot toggle or restore.
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .add(ItemKind::IlosLantern, 1, items)
        );
        app.update();
        assert!(app.world().actor_data::<LanternState>().owned);
        assert!(!app.world().actor_data::<LanternState>().restored);
        assert!(!app.world_mut().actor_data_mut::<LanternState>().toggle());
        app.world_mut().trigger(RestoreLantern);
        app.update();
        assert!(!app.world().actor_data::<LanternState>().restored);

        // Add two batteries and restore: spends exactly one, stays dark until toggled.
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .add(ItemKind::Battery, 2, items)
        );
        app.world_mut().trigger(RestoreLantern);
        app.update();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            1
        );
        assert_eq!(
            *app.world().actor_data::<LanternState>(),
            LanternState {
                owned: true,
                restored: true,
                ever_lit: false,
                lit: false,
            }
        );

        // Second restore attempt spends nothing.
        app.world_mut().trigger(RestoreLantern);
        app.update();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(ItemKind::Battery),
            1
        );

        // Toggle on, then off.
        assert!(app.world_mut().actor_data_mut::<LanternState>().toggle());
        assert_eq!(
            *app.world().actor_data::<LanternState>(),
            LanternState {
                owned: true,
                restored: true,
                ever_lit: true,
                lit: true,
            }
        );
        assert!(app.world_mut().actor_data_mut::<LanternState>().toggle());
        assert_eq!(
            *app.world().actor_data::<LanternState>(),
            LanternState {
                owned: true,
                restored: true,
                ever_lit: true,
                lit: false,
            }
        );
    }

    #[test]
    fn lantern_state_validation_rejects_impossible_combinations() {
        assert!(LanternState::default().is_valid());
        assert!(
            LanternState {
                owned: true,
                restored: true,
                ever_lit: true,
                lit: true,
            }
            .is_valid()
        );
        assert!(
            !LanternState {
                owned: false,
                restored: true,
                ever_lit: false,
                lit: false,
            }
            .is_valid()
        );
        assert!(
            !LanternState {
                owned: true,
                restored: false,
                ever_lit: true,
                lit: false,
            }
            .is_valid()
        );
        assert!(
            !LanternState {
                owned: true,
                restored: true,
                ever_lit: false,
                lit: true,
            }
            .is_valid()
        );
    }
}
