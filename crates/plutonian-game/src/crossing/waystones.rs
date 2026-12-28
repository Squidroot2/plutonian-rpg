//! The dead waystones on the road to the Crossing Inn, and their repair.
use crate::{
    content::{ContentId, ItemKind, Items},
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    inventory::Inventory,
    player::PlayerWrite,
    quest::{QuestAction, QuestJournal},
};
use bevy::prelude::*;
use std::collections::BTreeMap;

/// Every waystone that starts dead. Saves and the Listening Flats model both
/// use these IDs; `ROAD_WAYSTONES` in `scripts/blender/crossing.py` places them.
pub const REPAIRABLE_WAYSTONES: [ContentId; 4] = [
    ContentId::new("waystone_first_basin"),
    ContentId::new("waystone_past_cave"),
    ContentId::new("waystone_west_bend"),
    ContentId::new("waystone_inn_bend"),
];
/// Model nodes for a dead waystone's parts are named by prefix, then ID.
pub const DEAD_GLASS_PREFIX: &str = "Dead waystone glass ";
pub const SPENT_CELL_PREFIX: &str = "Spent cell ";

const SPENT_CELL_SCRAP: u32 = 1;
/// Aim just above the glass so the pillar below never blocks the sightline.
pub(crate) const INTERACTION_OFFSET_M: f32 = 0.1;
const DEAD_GLASS_COLOR: Color = Color::linear_rgb(0.018, 0.035, 0.042);

#[derive(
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
pub enum WaystoneState {
    /// Dead, with its spent cell still in the housing.
    #[default]
    Spent,
    /// Dead, with the cell pulled.
    Empty,
    Lit,
}

/// Repair progress for the whole road, kept while Nivalis Basin is absent.
/// A waystone with no entry has not been touched.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct WaystoneRepairs(pub(crate) BTreeMap<ContentId, WaystoneState>);

impl WaystoneRepairs {
    pub fn state(&self, id: ContentId) -> WaystoneState {
        self.0.get(&id).copied().unwrap_or_default()
    }

    pub fn all_lit(&self) -> bool {
        REPAIRABLE_WAYSTONES
            .iter()
            .all(|&id| self.state(id) == WaystoneState::Lit)
    }
}

/// Marks the glass of a waystone the player can repair.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepairableWaystone(pub ContentId);

#[derive(Component)]
struct WaystoneGlass {
    surface: Entity,
    /// The authored glass, shared with the working waystones.
    lit: Handle<StandardMaterial>,
    dead: Handle<StandardMaterial>,
}

#[derive(Component)]
struct SpentCell(ContentId);

/// Perform the repair step offered for a waystone in state `from`.
/// Nothing happens if the waystone has since left that state.
#[derive(Event)]
pub struct RepairWaystone {
    pub waystone: Entity,
    pub from: WaystoneState,
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<WaystoneRepairs>()
        .add_observer(repair)
        .add_systems(Update, (bind, show_repairs).chain());
}

fn repair(
    event: On<RepairWaystone>,
    waystones: Query<&RepairableWaystone>,
    mut repairs: ResMut<WaystoneRepairs>,
    mut inventory: PlayerWrite<Inventory>,
    items: Res<Items>,
    mut journal: ResMut<QuestJournal>,
    mut dialogue: ResMut<Dialogue>,
    catalog: Res<DialogueCatalog>,
    mut commands: Commands,
) {
    let Ok(&RepairableWaystone(id)) = waystones.get(event.waystone) else {
        return;
    };
    if repairs.state(id) != event.from {
        return;
    }
    match event.from {
        WaystoneState::Spent => {
            if inventory.add(ItemKind::Scrap, SPENT_CELL_SCRAP, &items) {
                repairs.0.insert(id, WaystoneState::Empty);
                commands.trigger(crate::combat_audio::ItemPickedUp);
            } else {
                dialogue.show_notice(&catalog, NoticeId::WaystoneScrapFull);
            }
        }
        WaystoneState::Empty => {
            if inventory.remove(ItemKind::Battery, 1) {
                repairs.0.insert(id, WaystoneState::Lit);
                if repairs.all_lit() {
                    journal.record(QuestAction::LitRoadWaystones);
                }
            } else {
                dialogue.show_notice(&catalog, NoticeId::WaystoneHousingEmpty);
            }
        }
        WaystoneState::Lit => {}
    }
}

fn repairable(name: &Name, prefix: &str) -> Option<ContentId> {
    let id = name.as_str().strip_prefix(prefix)?;
    REPAIRABLE_WAYSTONES
        .into_iter()
        .find(|waystone| waystone.as_str() == id)
}

/// Bind repair targets to the imported nodes so they follow placement edits
/// and despawn with Nivalis Basin.
fn bind(
    mut commands: Commands,
    surfaces: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>, &ChildOf),
        Added<MeshMaterial3d<StandardMaterial>>,
    >,
    names: Query<&Name>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (surface, material, parent) in &surfaces {
        let node = parent.parent();
        let Ok(name) = names.get(node) else {
            continue;
        };
        if let Some(id) = repairable(name, DEAD_GLASS_PREFIX) {
            let dead = StandardMaterial {
                base_color: DEAD_GLASS_COLOR,
                emissive: LinearRgba::BLACK,
                ..materials.get(&material.0).cloned().unwrap_or_default()
            };
            commands.entity(node).insert((
                RepairableWaystone(id),
                WaystoneGlass {
                    surface,
                    lit: material.0.clone(),
                    dead: materials.add(dead),
                },
            ));
        } else if let Some(id) = repairable(name, SPENT_CELL_PREFIX) {
            commands.entity(node).insert(SpentCell(id));
        }
    }
}

fn show_repairs(
    repairs: Res<WaystoneRepairs>,
    glasses: Query<(Entity, Ref<RepairableWaystone>, &WaystoneGlass)>,
    mut cells: Query<(Ref<SpentCell>, &mut Visibility)>,
    mut commands: Commands,
) {
    for (node, waystone, glass) in &glasses {
        if !repairs.is_changed() && !waystone.is_added() {
            continue;
        }
        let material = if repairs.state(waystone.0) == WaystoneState::Lit {
            commands
                .entity(node)
                .insert(crate::world::crossing_waystone_light());
            &glass.lit
        } else {
            commands.entity(node).remove::<PointLight>();
            &glass.dead
        };
        commands
            .entity(glass.surface)
            .insert(MeshMaterial3d(material.clone()));
    }
    for (cell, mut visibility) in &mut cells {
        if repairs.is_changed() || cell.is_added() {
            visibility.set_if_neq(if repairs.state(cell.0) == WaystoneState::Spent {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::test_items,
        player::{Player, PlayerWorldExt},
    };

    fn repair_world() -> (World, Vec<Entity>) {
        let mut world = World::new();
        world.init_resource::<WaystoneRepairs>();
        world.init_resource::<Dialogue>();
        world.insert_resource(crate::dialogue::test_catalog());
        world.insert_resource(test_items().clone());
        world.insert_resource(crate::quest::test_journal());
        world.add_observer(repair);
        world.spawn((Player::default(), Inventory::<ItemKind>::default()));
        let waystones = REPAIRABLE_WAYSTONES
            .map(|id| world.spawn(RepairableWaystone(id)).id())
            .into();
        (world, waystones)
    }

    fn give(world: &mut World, item: ItemKind, quantity: u32) {
        assert!(
            world
                .actor_data_mut::<Inventory>()
                .add(item, quantity, test_items())
        );
    }

    fn carried(world: &World) -> (u32, u32) {
        let bag = world.actor_data::<Inventory>();
        (bag.count(ItemKind::Scrap), bag.count(ItemKind::Battery))
    }

    /// Request the step that `from` offers, then report the resulting state
    /// and whether a notice explained a refusal.
    fn request(world: &mut World, waystone: Entity, from: WaystoneState) -> (WaystoneState, bool) {
        world.resource_mut::<Dialogue>().clear();
        world.trigger(RepairWaystone { waystone, from });
        let id = world
            .get::<RepairableWaystone>(waystone)
            .expect("bound waystone")
            .0;
        (
            world.resource::<WaystoneRepairs>().state(id),
            world.resource::<Dialogue>().is_open(),
        )
    }

    #[test]
    fn repeated_and_refused_steps_change_nothing() {
        use WaystoneState::{Empty, Lit, Spent};
        let (mut world, waystones) = repair_world();
        let stone = waystones[0];

        assert_eq!(request(&mut world, stone, Spent), (Empty, false));
        assert_eq!(carried(&world), (SPENT_CELL_SCRAP, 0));
        assert_eq!(request(&mut world, stone, Spent), (Empty, false));
        assert_eq!(request(&mut world, stone, Empty), (Empty, true));
        assert_eq!(carried(&world), (SPENT_CELL_SCRAP, 0));

        give(&mut world, ItemKind::Battery, 2);
        assert_eq!(request(&mut world, stone, Empty), (Lit, false));
        assert_eq!(request(&mut world, stone, Empty), (Lit, false));
        assert_eq!(request(&mut world, stone, Lit), (Lit, false));
        assert_eq!(carried(&world), (SPENT_CELL_SCRAP, 1));

        // A pack that cannot take the scrap leaves the cell for later.
        give(&mut world, ItemKind::Scrap, u32::MAX - SPENT_CELL_SCRAP);
        assert_eq!(request(&mut world, waystones[1], Spent), (Spent, true));
        assert_eq!(carried(&world), (u32::MAX, 1));
    }

    #[test]
    fn the_last_waystone_lit_records_the_road_in_any_order() {
        for order in [[0, 1, 2, 3], [3, 1, 0, 2], [2, 3, 1, 0]] {
            let (mut world, waystones) = repair_world();
            give(&mut world, ItemKind::Battery, 4);
            for (lit, index) in order.into_iter().enumerate() {
                assert!(
                    !world
                        .resource::<QuestJournal>()
                        .has_occurred(QuestAction::LitRoadWaystones),
                    "recorded after {lit} of {order:?}"
                );
                for from in [WaystoneState::Spent, WaystoneState::Empty] {
                    request(&mut world, waystones[index], from);
                }
            }
            let journal = world.resource::<QuestJournal>();
            assert!(journal.has_occurred(QuestAction::LitRoadWaystones));
            // Later requests must not record it again.
            let revision = journal.revision();
            request(&mut world, waystones[0], WaystoneState::Lit);
            assert_eq!(world.resource::<QuestJournal>().revision(), revision);
        }
    }
}
