use std::f32::consts::TAU;

use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    GameState,
    experience::{ExperienceUpdates, LevelGained},
    player::PLAYER_GROUND_OFFSET,
    ui::title::TITLE_FONT,
};

const BANNER_SECONDS: f32 = 3.4;
const BANNER_ENTER_SECONDS: f32 = 0.28;
const BANNER_EXIT_SECONDS: f32 = 0.55;
const BANNER_TRAVEL_PX: f32 = 18.0;
const BANNER_START_SCALE: f32 = 0.86;
const BANNER_TOP_PERCENT: f32 = 13.0;
// Above the player menu, below modal confirmations.
const BANNER_Z_INDEX: i32 = 46;
const GOLD: Color = Color::srgb(1.0, 0.79, 0.43);
const PANEL_COLOR: Color = Color::srgb(0.029, 0.043, 0.059);

const BURST_SECONDS: f32 = 1.25;
const BURST_COLOR: Color = Color::srgb(1.0, 0.68, 0.27);
const RING_HEIGHT_M: f32 = 0.12;
const RING_START_RADIUS_M: f32 = 0.42;
const RING_END_RADIUS_M: f32 = 1.38;
const SPARK_COUNT: u16 = 12;
const SPARK_TURN_RADIANS: f32 = 0.8;
const SPARK_TILT_RADIANS: f32 = -0.32;
const SPARK_INNER_RADIUS_M: f32 = 0.38;
const SPARK_OUTER_RADIUS_M: f32 = 0.92;
const SPARK_HEIGHT_M: f32 = 1.95;
const SPARK_HEIGHT_VARIATION_M: f32 = 0.38;

#[derive(Component)]
pub(crate) struct LevelBanner {
    elapsed: f32,
}

#[derive(Resource)]
struct BurstAssets {
    ring: Handle<Mesh>,
    spark: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

#[derive(Component)]
struct LevelBurst {
    elapsed: f32,
}

#[derive(Component)]
enum BurstPiece {
    Ring,
    Spark { angle: f32, height: f32 },
}

impl BurstPiece {
    fn pose(&self, progress: f32) -> Transform {
        let travel = 1.0 - (1.0 - progress).powi(2);
        match *self {
            Self::Ring => Transform::from_xyz(0.0, RING_HEIGHT_M, 0.0).with_scale(Vec3::splat(
                RING_START_RADIUS_M.lerp(RING_END_RADIUS_M, travel),
            )),
            Self::Spark { angle, height } => {
                let angle = angle + travel * SPARK_TURN_RADIANS;
                let (sin, cos) = angle.sin_cos();
                let radius = SPARK_INNER_RADIUS_M.lerp(SPARK_OUTER_RADIUS_M, travel);
                Transform::from_xyz(
                    cos * radius,
                    RING_HEIGHT_M.lerp(height, progress),
                    sin * radius,
                )
                .with_rotation(
                    Quat::from_rotation_y(-angle) * Quat::from_rotation_z(SPARK_TILT_RADIANS),
                )
                .with_scale(Vec3::splat(1.0 - progress))
            }
        }
    }
}

pub(crate) struct LevelUpPlugin;

impl Plugin for LevelUpPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, prepare_burst_assets)
            .add_observer(show_level_up)
            .add_systems(
                Update,
                (animate_banner, animate_burst)
                    .before(ExperienceUpdates)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn prepare_burst_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    const RING_INNER_RADIUS: f32 = 0.94;
    const SPARK_WIDTH_M: f32 = 0.055;
    const SPARK_LENGTH_M: f32 = 0.26;
    commands.insert_resource(BurstAssets {
        ring: meshes.add(Torus::new(RING_INNER_RADIUS, 1.0)),
        spark: meshes.add(Cuboid::new(SPARK_WIDTH_M, SPARK_LENGTH_M, SPARK_WIDTH_M)),
        material: materials.add(StandardMaterial {
            base_color: BURST_COLOR,
            emissive: LinearRgba::rgb(2.4, 1.2, 0.32),
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
    });
}

fn show_level_up(
    gain: On<LevelGained>,
    banners: Query<&ChildOf, With<LevelBanner>>,
    bursts: Query<Entity, With<LevelBurst>>,
    assets: Res<BurstAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    // A new gain replaces the previous visual celebration if it is still playing.
    for entity in banners.iter().map(ChildOf::parent).chain(bursts.iter()) {
        commands.entity(entity).despawn();
    }
    // The single active burst owns the shared material's opacity until it expires or is replaced.
    if let Some(mut material) = materials.get_mut(&assets.material) {
        material.base_color = BURST_COLOR;
    }
    spawn_banner(&mut commands, *gain);
    spawn_burst(&mut commands, gain.player, &assets);
}

fn spawn_banner(commands: &mut Commands, gain: LevelGained) {
    const HEADING_PX: f32 = 34.0;
    const REWARD_PX: f32 = 20.0;
    commands
        .spawn((
            Name::new("Level-up overlay"),
            DespawnOnExit(GameState::Playing),
            Node {
                position_type: PositionType::Absolute,
                top: percent(BANNER_TOP_PERCENT),
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(BANNER_Z_INDEX),
            Pickable::IGNORE,
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    LevelBanner { elapsed: 0.0 },
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        padding: UiRect::axes(px(32), px(12)),
                        row_gap: px(4),
                        border: UiRect::vertical(px(2)),
                        ..default()
                    },
                    banner_pose(0.0, 0.0),
                    BackgroundColor(PANEL_COLOR.with_alpha(0.0)),
                    BorderColor::all(GOLD.with_alpha(0.0)),
                    Pickable::IGNORE,
                ))
                .with_children(|panel| {
                    panel.spawn((
                        Text::new(format!("LEVEL {} REACHED", gain.level.get())),
                        TextFont {
                            font: TITLE_FONT.into(),
                            font_size: HEADING_PX.into(),
                            ..default()
                        },
                        TextColor(GOLD.with_alpha(0.0)),
                        Pickable::IGNORE,
                    ));
                    let (font, color) = crate::ui::text_style(REWARD_PX);
                    panel.spawn((
                        Text::new(format!("+{} attribute points", gain.points)),
                        font,
                        TextColor(color.0.with_alpha(0.0)),
                        Pickable::IGNORE,
                    ));
                });
        });
}

fn banner_pose(enter: f32, exit: f32) -> UiTransform {
    let scale = BANNER_START_SCALE.lerp(1.0, enter);
    UiTransform {
        scale: Vec2::splat(scale),
        ..UiTransform::from_xy(px(0), px(-BANNER_TRAVEL_PX * (1.0 - enter + exit)))
    }
}

fn animate_banner(
    time: Res<Time>,
    mut commands: Commands,
    mut banners: Query<(
        &ChildOf,
        &Children,
        &mut LevelBanner,
        &mut UiTransform,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut text: Query<&mut TextColor>,
) {
    for (overlay, labels, mut banner, mut transform, mut panel, mut border) in &mut banners {
        banner.elapsed += time.delta_secs();
        if banner.elapsed >= BANNER_SECONDS {
            commands.entity(overlay.parent()).despawn();
            continue;
        }
        let enter = 1.0 - (1.0 - (banner.elapsed / BANNER_ENTER_SECONDS).min(1.0)).powi(3);
        let exit = (1.0 - (BANNER_SECONDS - banner.elapsed) / BANNER_EXIT_SECONDS).max(0.0);
        let opacity = enter * (1.0 - exit);
        transform.set_if_neq(banner_pose(enter, exit));
        panel.set_if_neq(BackgroundColor(PANEL_COLOR.with_alpha(0.94 * opacity)));
        border.set_if_neq(BorderColor::all(GOLD.with_alpha(opacity)));
        for label in labels.iter() {
            if let Ok(mut color) = text.get_mut(label) {
                let faded = color.0.with_alpha(opacity);
                color.set_if_neq(TextColor(faded));
            }
        }
    }
}

fn spawn_burst(commands: &mut Commands, player: Entity, assets: &BurstAssets) {
    commands
        .spawn((
            Name::new("Level-up burst"),
            DespawnOnExit(GameState::Playing),
            ChildOf(player),
            Transform::from_xyz(0.0, -PLAYER_GROUND_OFFSET, 0.0),
            Visibility::Inherited,
            LevelBurst { elapsed: 0.0 },
        ))
        .with_children(|burst| {
            let ring = BurstPiece::Ring;
            burst.spawn((
                ring.pose(0.0),
                ring,
                Mesh3d(assets.ring.clone()),
                MeshMaterial3d(assets.material.clone()),
                NotShadowCaster,
            ));
            for index in 0..SPARK_COUNT {
                let angle = f32::from(index) * TAU / f32::from(SPARK_COUNT);
                let spark = BurstPiece::Spark {
                    angle,
                    height: SPARK_HEIGHT_M + SPARK_HEIGHT_VARIATION_M * (angle * 3.0).cos(),
                };
                burst.spawn((
                    spark.pose(0.0),
                    spark,
                    Mesh3d(assets.spark.clone()),
                    MeshMaterial3d(assets.material.clone()),
                    NotShadowCaster,
                ));
            }
        });
}

fn animate_burst(
    time: Res<Time>,
    mut commands: Commands,
    assets: Res<BurstAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut bursts: Query<(Entity, &Children, &mut LevelBurst)>,
    mut pieces: Query<(&BurstPiece, &mut Transform)>,
) {
    for (entity, children, mut burst) in &mut bursts {
        burst.elapsed += time.delta_secs();
        let progress = burst.elapsed / BURST_SECONDS;
        if progress >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(mut material) = materials.get_mut(&assets.material) {
            material.base_color = BURST_COLOR.with_alpha((1.0 - progress).powi(2));
        }
        for child in children.iter() {
            if let Ok((piece, mut transform)) = pieces.get_mut(child) {
                *transform = piece.pose(progress);
            }
        }
    }
}
