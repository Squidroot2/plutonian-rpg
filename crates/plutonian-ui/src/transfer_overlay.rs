use super::text_style;
use bevy::prelude::*;
use plutonian_game::{
    GameState,
    controls::{Control, Keybinds, binding_labels},
    world::transfer::{Transfer, TransferProgress, TransferSystems},
};

pub(crate) struct TransferOverlayPlugin;

impl Plugin for TransferOverlayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameState::Transferring), spawn_overlay)
            .add_systems(
                Last,
                sync_overlay
                    .after(TransferSystems)
                    .run_if(in_state(GameState::Transferring)),
            );
    }
}

#[derive(Component)]
pub struct TransferOverlay;

#[derive(Component)]
struct TransferLabel;

fn spawn_overlay(mut commands: Commands) {
    commands
        .spawn((
            TransferOverlay,
            DespawnOnExit(GameState::Transferring),
            GlobalZIndex(120),
            BackgroundColor(Color::NONE),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_child((
            TransferLabel,
            Text::default(),
            Visibility::Hidden,
            text_style(22.0),
        ));
}

fn sync_overlay(
    transfer: Res<Transfer>,
    bindings: Res<Keybinds>,
    mut overlays: Query<&mut BackgroundColor, With<TransferOverlay>>,
    mut labels: Query<(&mut Text, &mut Visibility), With<TransferLabel>>,
) {
    let Some(progress) = transfer.progress() else {
        return;
    };
    let (alpha, label) = match progress {
        TransferProgress::Fade { alpha } => (alpha, String::new()),
        TransferProgress::Building => (1.0, "Preparing area…".into()),
        TransferProgress::Failed => (
            1.0,
            format!(
                "AreaId unavailable. {}: Retry · Esc: Restore checkpoint",
                binding_labels(&bindings, Control::MenuAction)
            ),
        ),
    };
    if let Ok(mut background) = overlays.single_mut() {
        background.0 = Color::BLACK.with_alpha(alpha);
    }
    if let Ok((mut text, mut visibility)) = labels.single_mut() {
        let visible = !label.is_empty();
        text.set_if_neq(Text::new(label));
        visibility.set_if_neq(if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
