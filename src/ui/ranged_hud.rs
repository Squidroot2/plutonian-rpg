use super::{menu_ui::PlayerMenu, text_style};
use crate::{
    GameState,
    combat::{CombatSystems, Dead},
    content::Items,
    dialogue::Dialogue,
    equipment::Equipment,
    interaction::InteractionSystems,
    player::Player,
    ranged::{RangedCycle, RangedPhase},
    save::BedSaveSet,
    weapon::{Hand, WeaponStance},
};
use bevy::prelude::*;
use strum::VariantArray;

pub(crate) struct RangedHudPlugin;

impl Plugin for RangedHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(
            Update,
            refresh
                .after(InteractionSystems)
                .after(CombatSystems::Resolve)
                .after(BedSaveSet),
        );
    }
}

#[derive(Component)]
struct RangedStatus(Hand);

fn setup(mut commands: Commands) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(30),
                top: px(30),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Start,
                row_gap: px(4),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|hud| {
            for &hand in Hand::VARIANTS {
                let (font, color) = text_style(18.0);
                hud.spawn((
                    RangedStatus(hand),
                    Text::new(format!("{}: ", hand.slot().name())),
                    font.clone(),
                    color,
                    Node {
                        display: Display::None,
                        padding: UiRect::axes(px(10), px(4)),
                        border_radius: BorderRadius::all(px(3)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.018, 0.035, 0.055, 0.82)),
                    Pickable::IGNORE,
                ))
                .with_child((TextSpan::default(), font));
            }
        });
}

fn refresh(
    state: Res<State<GameState>>,
    items: Option<Res<Items>>,
    menu: Res<PlayerMenu>,
    dialogue: Res<Dialogue>,
    player: Query<(&Equipment, &RangedCycle, &WeaponStance), (With<Player>, Without<Dead>)>,
    mut badges: Query<(&RangedStatus, &Children, &mut Node)>,
    mut spans: Query<(&mut TextSpan, &mut TextColor)>,
) {
    let playing = *state.get() == GameState::Playing && !menu.is_open() && !dialogue.is_open();
    let active = items
        .as_deref()
        .zip(player.single().ok())
        .filter(|_| playing);
    for (badge, children, mut node) in &mut badges {
        let hand = badge.0;
        let slot = hand.slot();
        let label = active.and_then(|(items, (equipment, cycle, stance))| {
            let item = equipment.get(slot)?;
            items[item].ranged()?;
            let reloading = matches!(
                cycle.phase(hand),
                RangedPhase::Reloading { item: reloading, .. } if reloading == item
            );
            Some(if equipment.is_loaded(slot) {
                ("Loaded", Color::srgb(0.58, 0.93, 0.69))
            } else if *stance == WeaponStance::Drawn && reloading {
                ("Reloading", Color::srgb(1.0, 0.83, 0.52))
            } else {
                ("Empty", Color::srgb(1.0, 0.64, 0.60))
            })
        });
        let display = if label.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        if let Some((label, color)) = label {
            let (mut span, mut span_color) = spans
                .get_mut(children[0])
                .expect("ranged status badge has a state text span");
            if span.as_str() != label {
                span.0 = label.to_owned();
            }
            span_color.set_if_neq(TextColor(color));
        }
    }
}
