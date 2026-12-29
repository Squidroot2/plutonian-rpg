use std::f32::consts::TAU;

use bevy::{light::NotShadowCaster, prelude::*};

use super::{
    character_ui::{unspent_points_label, unspent_skill_points_label},
    title::TITLE_FONT,
};
use plutonian_game::{
    GameState,
    attributes::{AttributeRanks, all_attributes_capped},
    experience::{ExperienceUpdates, LevelGained},
    player::{CharacterProgress, PLAYER_GROUND_OFFSET},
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
pub struct LevelBanner {
    elapsed: f32,
}

#[cfg(test)]
impl LevelBanner {
    pub(crate) fn test_placeholder() -> Self {
        Self { elapsed: 0.0 }
    }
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

pub struct LevelUpPlugin;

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
    players: Query<(&CharacterProgress, &AttributeRanks)>,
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
    // The gain event carries only the newly earned points; the banked
    // totals at celebration time decide whether a bed direction is still
    // owed. A sleep that already spent the new points leaves a zero (or
    // partial) remainder here, so the banner never prompts a second rest
    // for points that are already gone.
    let (total_unspent, total_skill, capped) = players.get(gain.player).map_or(
        (gain.points, gain.skill_points, false),
        |(progress, ranks)| {
            (
                progress.unspent,
                progress.skill_unspent,
                all_attributes_capped(ranks),
            )
        },
    );
    spawn_banner(&mut commands, *gain, total_unspent, total_skill, capped);
    spawn_burst(&mut commands, gain.player, &assets);
}

fn points_phrase(count: u32, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("+1 {singular}")
    } else {
        format!("+{count} {plural}")
    }
}

/// Banner text for one gain: the newly earned attribute and skill points,
/// reported separately, plus a direction line naming the total banked
/// balances when any points remain to spend. A gain committed by a rest
/// gets no direction at all — that night already offered allocation, so
/// any remainder simply stays banked — and neither does a zero remainder
/// from play.
fn banner_reward_lines(
    gain: LevelGained,
    total_unspent: u32,
    total_skill: u32,
    capped: bool,
) -> (String, Option<String>) {
    let mut reward = points_phrase(gain.points, "attribute point", "attribute points");
    if gain.skill_points > 0 {
        reward.push_str(", ");
        reward.push_str(&points_phrase(
            gain.skill_points,
            "skill point",
            "skill points",
        ));
    }
    let direction = if gain.from_rest || (total_unspent == 0 && total_skill == 0) {
        None
    } else if capped && total_skill == 0 {
        let label = unspent_points_label(total_unspent);
        Some(format!(
            "{label} banked — all attributes are at maximum rank"
        ))
    } else if total_unspent == gain.points && total_skill == gain.skill_points {
        Some("Rest at a bed to spend these points.".to_string())
    } else {
        let mut balances = Vec::new();
        if total_unspent > 0 {
            balances.push(unspent_points_label(total_unspent));
        }
        if total_skill > 0 {
            balances.push(unspent_skill_points_label(total_skill));
        }
        Some(format!(
            "{} banked — rest at a bed to spend them.",
            balances.join(", ")
        ))
    };
    (reward, direction)
}

fn spawn_banner(
    commands: &mut Commands,
    gain: LevelGained,
    total_unspent: u32,
    total_skill: u32,
    capped: bool,
) {
    const HEADING_PX: f32 = 34.0;
    const REWARD_PX: f32 = 20.0;
    const DIRECTION_PX: f32 = 16.0;
    let (reward, direction) = banner_reward_lines(gain, total_unspent, total_skill, capped);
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
                    let (font, color) = super::text_style(REWARD_PX);
                    panel.spawn((
                        Text::new(reward),
                        font,
                        TextColor(color.0.with_alpha(0.0)),
                        Pickable::IGNORE,
                    ));
                    if let Some(direction) = direction {
                        let (font, color) = super::text_style(DIRECTION_PX);
                        panel.spawn((
                            Text::new(direction),
                            font,
                            TextColor(color.0.with_alpha(0.0)),
                            Pickable::IGNORE,
                        ));
                    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;
    use plutonian_game::level::Level;

    fn gain(points: u32, skill_points: u32, from_rest: bool) -> LevelGained {
        LevelGained {
            player: Entity::PLACEHOLDER,
            level: Level::new(2).expect("valid test level"),
            points,
            skill_points,
            from_rest,
        }
    }

    /// The banner names the newly earned attribute and skill points
    /// separately, directs the player to a bed only for gains earned in
    /// play while a balance remains, distinguishes those balances from
    /// the new award, and stays silent about resting for rest-earned
    /// levels (whatever remains banked) and zero remainders.
    #[test]
    fn banner_direction_tracks_the_remaining_banked_balance() {
        // (new attribute, new skill, banked attribute, banked skill,
        //  capped, from rest, bed direction, banked attribute named,
        //  banked skill named)
        for (
            points,
            skill,
            total,
            total_skill,
            capped,
            from_rest,
            expected_bed,
            named_attr,
            named_skill,
        ) in [
            (3, 1, 3, 1, false, false, Some(true), None, None),
            (3, 0, 3, 0, false, false, Some(true), None, None),
            (6, 2, 11, 4, false, false, Some(true), Some(11), Some(4)),
            (3, 1, 5, 1, false, false, Some(true), Some(5), None),
            (3, 1, 3, 4, false, false, Some(true), None, Some(4)),
            (3, 1, 0, 0, false, false, None, None, None),
            (3, 1, 3, 1, true, false, Some(true), None, None),
            (3, 0, 3, 0, true, false, Some(false), Some(3), None),
            (3, 1, 5, 2, false, true, None, None, None),
            (3, 1, 0, 0, false, true, None, None, None),
            (3, 1, 3, 1, true, true, None, None, None),
        ] {
            let (reward, direction) =
                banner_reward_lines(gain(points, skill, from_rest), total, total_skill, capped);
            assert!(
                reward.contains(&format!("+{points}")),
                "reward must name the newly earned attribute points, got {reward:?}"
            );
            if skill > 0 {
                assert!(
                    reward.contains(&format!("+{skill} skill")),
                    "reward must name the newly earned skill points separately, got {reward:?}"
                );
            } else {
                assert!(
                    !reward.contains("skill"),
                    "an odd-only gain earns no skill points to report, got {reward:?}"
                );
            }
            match expected_bed {
                None => assert!(
                    direction.is_none(),
                    "no direction without a spendable remainder, got {direction:?}"
                ),
                Some(directs_to_bed) => {
                    let direction = direction.expect("direction with a banked remainder");
                    assert_eq!(
                        direction.contains("bed"),
                        directs_to_bed,
                        "unexpected bed direction in {direction:?}"
                    );
                    if let Some(named) = named_attr {
                        assert!(
                            direction.contains(&named.to_string()),
                            "direction must name the banked attribute total, got {direction:?}"
                        );
                    }
                    if let Some(named) = named_skill {
                        assert!(
                            direction.contains(&named.to_string()),
                            "direction must name the banked skill total, got {direction:?}"
                        );
                    }
                    if capped && total_skill == 0 {
                        assert!(
                            direction.contains("maximum rank"),
                            "capped direction must explain the cap, got {direction:?}"
                        );
                    }
                }
            }
        }
    }

    /// A live gain with points already banked banners the bed direction and
    /// the total; a later rest-earned gain banners no further rest,
    /// whatever remainder it banks.
    #[test]
    fn banner_reads_the_banked_total_at_gain_time() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, LevelUpPlugin))
            .insert_state(GameState::Playing)
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default());
        app.update();
        let player = app
            .world_mut()
            .spawn((
                CharacterProgress {
                    level: Level::new(6).expect("valid test level"),
                    unspent: 5,
                    // Three earned, one spent by the rank below: two banked
                    // in the stored pool, distinct from this award.
                    skill_unspent: 2,
                    granted_skill_points: 0,
                },
                AttributeRanks::default(),
                plutonian_game::skills::SkillRanks::default()
                    .with_rank(plutonian_game::content::ContentId::new("footwork"), 1),
            ))
            .id();
        app.world_mut().trigger(LevelGained {
            player,
            level: Level::new(6).expect("valid test level"),
            points: 3,
            skill_points: 1,
            from_rest: false,
        });
        app.update();
        let texts = |app: &mut App| {
            app.world_mut()
                .query::<&Text>()
                .iter(app.world())
                .map(|text| text.0.clone())
                .collect::<Vec<_>>()
        };
        let shown = texts(&mut app);
        assert!(
            shown.iter().any(|text| text.contains("+3")),
            "banner must name the newly earned points, got {shown:?}"
        );
        assert!(
            shown.iter().any(|text| text.contains("+1 skill")),
            "banner must report the newly earned skill point separately, got {shown:?}"
        );
        assert!(
            shown.iter().any(|text| {
                text.contains("5 unspent points")
                    && text.contains("2 unspent skill points")
                    && text.contains("bed")
            }),
            "banner must distinguish both banked totals and direct to a bed, got {shown:?}"
        );

        // A level earned by resting celebrates without directing another
        // rest, even with a remainder still banked: that night already
        // offered the spending.
        app.world_mut()
            .get_mut::<CharacterProgress>(player)
            .expect("progress")
            .unspent = 2;
        app.world_mut().trigger(LevelGained {
            player,
            level: Level::new(7).expect("valid test level"),
            points: 3,
            skill_points: 0,
            from_rest: true,
        });
        app.update();
        let shown = texts(&mut app);
        assert!(
            shown.iter().any(|text| text.contains("+3")),
            "rest-earned level must still celebrate its new points, got {shown:?}"
        );
        assert!(
            !shown.iter().any(|text| text.contains("bed")),
            "rest-earned remainder must not prompt another rest, got {shown:?}"
        );
    }
}
