//! The Nivalis beacon's light, core socket and lens, and the visuals that
//! follow the quest journal's result.

use super::{SessionEntity, WorldLayout, WorldSite};
use crate::{
    GameState,
    content::Areas,
    interaction::{InteractionSystems, Target},
    quest::{QuestJournal, QuestRestoreSystems},
};
use bevy::prelude::*;

/// The beacon's light and lens, which ground onto the scene's spindle together.
#[derive(Component)]
pub struct Beacon;
#[derive(Component)]
struct BeaconLens;

pub(super) fn install(app: &mut App) {
    app.add_systems(
        OnTransition {
            exited: GameState::Loading,
            entered: GameState::Playing,
        },
        initialize.after(QuestRestoreSystems),
    )
    .add_systems(
        Update,
        refresh
            .run_if(in_state(GameState::Playing))
            .after(InteractionSystems),
    );
}

/// Spawns one surface instance's beacon, already showing `powered`.
pub(super) fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    layout: WorldLayout,
    areas: &Areas,
    powered: bool,
) {
    let position = layout.spawn_point(areas, WorldSite::Beacon);
    commands.spawn((
        SessionEntity,
        Beacon,
        PointLight {
            color: Color::srgb(0.2, 0.85, 1.0),
            intensity: intensity(powered),
            range: 45.0,
            ..default()
        },
        Transform::from_translation(position),
    ));
    commands
        .spawn((
            SessionEntity,
            Name::new("Beacon core socket"),
            Target::BeaconSocket,
            Transform::from_translation(layout.spawn_point(areas, WorldSite::BeaconSocket)),
            Mesh3d(meshes.add(Cuboid::new(0.65, 0.60, 0.50))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgb(0.14, 0.22, 0.27),
                metallic: 0.7,
                ..default()
            })),
        ))
        .with_child((
            Mesh3d(meshes.add(Torus::new(0.12, 0.20))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgb(0.18, 0.62, 0.68),
                emissive: LinearRgba::rgb(0.02, 0.30, 0.38),
                ..default()
            })),
            Transform::from_xyz(0.0, 0.31, 0.0),
        ));
    commands.spawn((
        SessionEntity,
        BeaconLens,
        Beacon,
        Mesh3d(meshes.add(Sphere::new(0.65))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.04, 0.1, 0.13),
            emissive: emissive(powered),
            ..default()
        })),
        Transform::from_translation(position),
    ));
}

fn intensity(powered: bool) -> f32 {
    if powered { 450_000.0 } else { 0.0 }
}

fn emissive(powered: bool) -> LinearRgba {
    if powered {
        LinearRgba::rgb(3.0, 15.0, 20.0)
    } else {
        LinearRgba::BLACK
    }
}

/// Applies the restored journal on entering play.
/// It ignores revisions: a newly loaded journal can repeat the previous one's.
fn initialize(
    quest: Res<QuestJournal>,
    mut lights: Query<&mut PointLight, With<Beacon>>,
    lenses: Query<&MeshMaterial3d<StandardMaterial>, With<BeaconLens>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    apply(quest.beacon_powered(), &mut lights, &lenses, &mut materials);
}

fn refresh(
    quest: Res<QuestJournal>,
    mut lights: Query<&mut PointLight, With<Beacon>>,
    lenses: Query<&MeshMaterial3d<StandardMaterial>, With<BeaconLens>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut seen_revision: Local<Option<u64>>,
) {
    if *seen_revision == Some(quest.revision()) {
        return;
    }
    apply(quest.beacon_powered(), &mut lights, &lenses, &mut materials);
    *seen_revision = Some(quest.revision());
}

fn apply(
    powered: bool,
    lights: &mut Query<&mut PointLight, With<Beacon>>,
    lenses: &Query<&MeshMaterial3d<StandardMaterial>, With<BeaconLens>>,
    materials: &mut Assets<StandardMaterial>,
) {
    for mut light in lights {
        light.intensity = intensity(powered);
    }
    for handle in lenses {
        if let Some(mut material) = materials.get_mut(&handle.0) {
            material.emissive = emissive(powered);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::ActorDefeated;
    use crate::quest::*;

    fn light_and_emissive(app: &mut App) -> (f32, LinearRgba) {
        let world = app.world_mut();
        let intensity = world
            .query_filtered::<&PointLight, With<Beacon>>()
            .single(world)
            .expect("one beacon light")
            .intensity;
        let lens = world
            .query_filtered::<&MeshMaterial3d<StandardMaterial>, With<BeaconLens>>()
            .single(world)
            .expect("one beacon lens")
            .0
            .clone();
        let emissive = world
            .resource::<Assets<StandardMaterial>>()
            .get(&lens)
            .expect("lens material")
            .emissive;
        (intensity, emissive)
    }

    #[test]
    fn beacon_effects_track_the_journal_revision() {
        let mut app = App::new();
        app.add_message::<ActorDefeated>();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            QuestPlugin,
            install,
        ))
        .insert_state(GameState::Playing)
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .insert_resource(crate::content::test_npcs())
        .insert_resource(crate::content::test_areas())
        .insert_resource(test_journal());
        app.world_mut()
            .run_system_cached(
                |mut commands: Commands,
                 mut meshes: ResMut<Assets<Mesh>>,
                 mut materials: ResMut<Assets<StandardMaterial>>,
                 areas: Res<Areas>,
                 journal: Res<QuestJournal>| {
                    spawn(
                        &mut commands,
                        &mut meshes,
                        &mut materials,
                        WorldLayout::Campaign,
                        &areas,
                        journal.beacon_powered(),
                    );
                },
            )
            .expect("the beacon spawns");
        app.update();

        // Drift introduced without a journal change is left alone.
        app.world_mut()
            .query::<&mut PointLight>()
            .single_mut(app.world_mut())
            .expect("one beacon light")
            .intensity = 999.0;
        app.update();
        assert_eq!(
            light_and_emissive(&mut app).0,
            999.0,
            "an unchanged revision must not rerun the beacon effects"
        );

        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        journal.record_fact(TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record_fact(FactId::new("returned_beacon_core"));
        app.update();
        assert!(app.world().resource::<QuestJournal>().beacon_powered());
        assert_eq!(
            light_and_emissive(&mut app),
            (intensity(true), emissive(true)),
            "a revision bump must rerun the beacon effects"
        );
    }
}
