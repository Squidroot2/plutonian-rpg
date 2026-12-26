//! Character creation on the real title screen, with the shipped models.
use super::{
    crossing::descendants,
    player_appearance::{assert_shows_on, assert_wears, load_newest_save, surfaces, title},
};
use crate::{
    GameState,
    appearance::MountedPiece,
    content::{AppearanceChoices, Npcs, SurfaceRole},
    headless_harness::{save_at_checkpoint_bed, step_until},
    loading::{GameAssets, PendingScene},
    player::{NewAppearance, PlayerAppearance},
    ui::title::{
        NameEntry,
        creation::{CharacterCreation, CreationAction, CreationButton, Row, finished, step},
        creation_preview::{CreationStage, CreationVisual, PreviewModels, PreviewState},
        profession::ProfessionPicker,
    },
};
use bevy::{
    camera::RenderTarget,
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
    render::render_resource::TextureUsages,
};

/// Press and release one key, with the text a keyboard would type.
fn tap(app: &mut App, key_code: KeyCode, logical_key: Key) {
    let text = match &logical_key {
        Key::Character(text) => Some(text.clone()),
        _ => None,
    };
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: logical_key.clone(),
            state,
            text: text.clone().filter(|_| state == ButtonState::Pressed),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
}

fn arrow(app: &mut App, key_code: KeyCode) {
    let logical_key = match key_code {
        KeyCode::ArrowUp => Key::ArrowUp,
        KeyCode::ArrowDown => Key::ArrowDown,
        KeyCode::ArrowLeft => Key::ArrowLeft,
        _ => Key::ArrowRight,
    };
    tap(app, key_code, logical_key);
}

fn creation(app: &App) -> &CharacterCreation {
    app.world().resource::<CharacterCreation>()
}

/// The preview's one character, once its models and every mounted piece
/// have finished loading.
fn settled_preview(app: &mut App) -> Entity {
    step_until(app, 20_000, |world| {
        let state = world
            .get_resource::<PreviewModels>()
            .map(PreviewModels::state);
        assert!(
            !matches!(state, Some(PreviewState::Failed(_))),
            "the preview failed: {state:?}"
        );
        let Some(visual) = preview_visual(world) else {
            return false;
        };
        descendants(world, visual).len() > 1
            && descendants(world, visual)
                .into_iter()
                .all(|part| world.get::<PendingScene>(part).is_none())
    });
    app.update();
    preview_visual(app.world()).expect("the preview shows a character")
}

fn preview_visual(world: &World) -> Option<Entity> {
    let mut visuals = world
        .try_query_filtered::<Entity, With<CreationVisual>>()?
        .iter(world)
        .collect::<Vec<_>>();
    assert!(
        visuals.len() <= 1,
        "one preview character, found {visuals:?}"
    );
    visuals.pop()
}

fn count<F: bevy::ecs::query::QueryFilter>(world: &mut World) -> usize {
    world.query_filtered::<(), F>().iter(world).count()
}

fn image_cameras(world: &mut World) -> usize {
    world
        .query::<&RenderTarget>()
        .iter(world)
        .filter(|target| matches!(target, RenderTarget::Image(_)))
        .count()
}

fn render_targets(world: &World) -> usize {
    world
        .resource::<Assets<Image>>()
        .iter()
        .filter(|(_, image)| {
            image
                .texture_descriptor
                .usage
                .contains(TextureUsages::RENDER_ATTACHMENT)
        })
        .count()
}

/// The preview wears the draft, through rapid changes and repeated
/// visits, without leaving a second character, piece, camera, or render
/// target behind, and without loading the world's assets.
#[test]
fn the_creation_preview_wears_each_change_and_leaves_nothing_behind() {
    let mut app = title();
    // Nobody else wears a growth or marking, so their loading is the screen's own.
    app.world_mut().resource_mut::<Npcs>().clear_appearances();
    let targets_before = render_targets(app.world());
    for visit in 0..3 {
        tap(&mut app, KeyCode::Enter, Key::Enter);
        assert!(creation(&app).is_open(), "visit {visit}: Start Game");
        let visual = settled_preview(&mut app);
        assert!(app.world().get_resource::<GameAssets>().is_none());
        let original = surfaces(app.world(), visual)
            .into_iter()
            .map(|(part, (_, material))| (part, material))
            .collect::<Vec<_>>();
        let mut colours = AppearanceChoices::default();
        for role in [SurfaceRole::Eyes, SurfaceRole::Nacre] {
            let row = Row::Colour(role);
            step(&mut colours, row, 1);
            app.world_mut()
                .resource_mut::<CharacterCreation>()
                .request(CreationAction::Step(row, 1));
            app.update();
            let look = PlayerAppearance::new(colours.clone()).expect("valid swatch");
            assert_shows_on(app.world(), visual, visual, look.profile(), role.key());
        }
        app.world_mut()
            .resource_mut::<CharacterCreation>()
            .request(CreationAction::Press(CreationButton::Reset));
        app.update();
        let restored = surfaces(app.world(), visual);
        for (part, material) in original {
            assert_eq!(
                restored[&part].1, material,
                "Reset restores {}",
                restored[&part].0
            );
        }
        // One change a frame, faster than any piece can load.
        let mut expected = creation(&app).draft().clone();
        for row in [
            Row::Growth,
            Row::Growth,
            Row::Growth,
            Row::Marking,
            Row::Height,
        ]
        .into_iter()
        .chain([Row::Build, Row::Colour(SurfaceRole::Skin), Row::Growth])
        .chain([Row::Colour(SurfaceRole::Growth)])
        {
            step(&mut expected, row, 1);
            app.world_mut()
                .resource_mut::<CharacterCreation>()
                .request(CreationAction::Step(row, 1));
            app.update();
        }
        assert_eq!(creation(&app).draft(), &expected, "visit {visit}");
        assert_eq!(
            settled_preview(&mut app),
            visual,
            "the same character changes"
        );
        let world = app.world_mut();
        let profile = PlayerAppearance::new(finished(&expected))
            .expect("a valid look")
            .profile()
            .clone();
        assert_shows_on(world, visual, visual, &profile, "the preview");
        assert_eq!(image_cameras(world), 1, "visit {visit}: one preview camera");
        assert_eq!(count::<With<CreationStage>>(world), 1);
        assert_eq!(render_targets(world), targets_before + 1);

        tap(&mut app, KeyCode::Escape, Key::Escape);
        app.update();
        let world = app.world_mut();
        assert!(!world.resource::<CharacterCreation>().is_open());
        assert_eq!(count::<With<CreationStage>>(world), 0);
        assert_eq!(count::<With<CreationVisual>>(world), 0);
        assert_eq!(count::<With<MountedPiece>>(world), 0);
        assert_eq!(image_cameras(world), 0, "visit {visit}: no camera left");
        assert_eq!(render_targets(world), targets_before, "no target left");
        assert!(world.get_resource::<PreviewModels>().is_none());
    }
}

/// Start Game, change several traits with the keyboard, confirm, name,
/// choose a profession, and play as the look that was chosen.
#[test]
fn a_new_player_is_spawned_wearing_the_look_chosen_at_creation() {
    let mut app = title();
    tap(&mut app, KeyCode::Enter, Key::Enter);
    assert!(creation(&app).is_open());
    settled_preview(&mut app);
    let mut expected = AppearanceChoices::default();
    // Rows top to bottom: Height, Build, Skin, Phosphor, Eyes, Nacre, Cloak, Growth,
    // and the growth's colour once it has one.
    let route = [
        (KeyCode::ArrowRight, Some(Row::Height)),
        (KeyCode::ArrowDown, None),
        (KeyCode::ArrowLeft, Some(Row::Build)),
        (KeyCode::ArrowDown, None),
        (KeyCode::ArrowDown, None),
        (
            KeyCode::ArrowRight,
            Some(Row::Colour(SurfaceRole::Phosphor)),
        ),
        (KeyCode::ArrowDown, None),
        (KeyCode::ArrowRight, Some(Row::Colour(SurfaceRole::Eyes))),
        (KeyCode::ArrowDown, None),
        (KeyCode::ArrowRight, Some(Row::Colour(SurfaceRole::Nacre))),
        (KeyCode::ArrowDown, None),
        (KeyCode::ArrowDown, None),
        (KeyCode::ArrowRight, Some(Row::Growth)),
        (KeyCode::ArrowDown, None),
        (KeyCode::ArrowRight, Some(Row::Colour(SurfaceRole::Growth))),
    ];
    for (key, changes) in route {
        arrow(&mut app, key);
        if let Some(row) = changes {
            step(
                &mut expected,
                row,
                if key == KeyCode::ArrowLeft { -1 } else { 1 },
            );
        }
    }
    assert_eq!(creation(&app).draft(), &expected);
    let preview = settled_preview(&mut app);
    // Retrace the rows, then wrap from Height to Confirm.
    for _ in route.iter().filter(|(key, _)| *key == KeyCode::ArrowDown) {
        arrow(&mut app, KeyCode::ArrowUp);
    }
    arrow(&mut app, KeyCode::ArrowUp);
    tap(&mut app, KeyCode::Enter, Key::Enter);
    assert!(app.world().resource::<NameEntry>().is_open());
    assert!(
        app.world().get_entity(preview).is_err(),
        "the preview closes with the screen"
    );
    tap(&mut app, KeyCode::KeyR, Key::Character("Rowan".into()));
    tap(&mut app, KeyCode::Enter, Key::Enter);
    assert!(app.world().resource::<ProfessionPicker>().is_open());
    assert!(app.world().get_resource::<GameAssets>().is_none());
    tap(&mut app, KeyCode::Enter, Key::Enter);
    step_until(&mut app, 20_000, |world| {
        let state = *world.resource::<State<GameState>>().get();
        assert_ne!(state, GameState::Failed);
        state == GameState::Playing
    });
    let look = PlayerAppearance::new(finished(&expected)).expect("a valid look");
    assert_eq!(app.world().resource::<NewAppearance>().0, look);
    assert_wears(&app, &look, "a new game");
    save_at_checkpoint_bed(&mut app);
    app.world_mut().resource_mut::<NewAppearance>().0 = PlayerAppearance::default();
    load_newest_save(&mut app);
    assert_wears(&app, &look, "loaded character");
}
