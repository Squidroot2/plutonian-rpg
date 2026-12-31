use super::InteractionPlugin;
use crate::{
    GameState,
    controls::Keybinds,
    dialogue::{self, Dialogue, DialogueClick},
    player::Player,
    player_menu::PlayerMenu,
    storage::StoragePlugin,
};
use avian3d::prelude::*;
use bevy::{
    asset::AssetPlugin, input::mouse::AccumulatedMouseScroll, mesh::MeshPlugin, prelude::*,
    state::app::StatesPlugin, time::TimeUpdateStrategy, transform::TransformPlugin,
};
use std::time::Duration;

pub fn interaction_app_with(configure: impl FnOnce(&mut App)) -> App {
    let mut app = App::new();
    app.insert_resource(crate::content::test_items().clone());
    app.insert_resource(crate::content::test_areas());
    app.insert_resource(
        crate::content::starter_stock(
            crate::content::test_placements(),
            crate::content::test_items(),
        )
        .expect("starter stock"),
    );
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        TransformPlugin,
        AssetPlugin::default(),
        MeshPlugin,
        PhysicsPlugins::default(),
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 60.0,
    )))
    .init_state::<GameState>()
    .insert_resource(crate::quest::test_journal())
    .init_resource::<Dialogue>()
    .init_resource::<Keybinds>()
    .init_resource::<PlayerMenu>()
    .init_resource::<ButtonInput<KeyCode>>()
    .init_resource::<ButtonInput<MouseButton>>()
    .init_resource::<AccumulatedMouseScroll>()
    .add_plugins((InteractionPlugin, StoragePlugin));
    configure(&mut app);
    app.insert_resource(dialogue::test_catalog());
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    app.world_mut()
        .spawn((Player::default(), Transform::default()));
    app
}

pub fn press_interact(app: &mut App) {
    press_key(app, KeyCode::KeyE);
}

pub fn press_pointer(app: &mut App) {
    let mut input = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    input.reset_all();
    input.press(MouseButton::Middle);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .reset_all();
    app.update();
}

pub fn settle(app: &mut App) {
    for _ in 0..3 {
        app.update();
    }
}

pub fn press_key(app: &mut App, key: KeyCode) {
    let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    input.reset_all();
    input.press(key);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
}

pub fn choose_topic(app: &mut App, id: &str) {
    let revision = app.world().resource::<Dialogue>().revision();
    app.world_mut().resource_mut::<DialogueClick>().0 =
        Some((revision, dialogue::Choice::Topic(id.into())));
    app.update();
}

pub fn leave_modal(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    app.update();
}
