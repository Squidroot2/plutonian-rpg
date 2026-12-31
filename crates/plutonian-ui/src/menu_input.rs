//! Which layer owns menu input, so each press reaches exactly one of them.
//!
//! Resolve the owner from current state at every input boundary,
//! never from a screen's `Visibility` and never from a value cached last frame.
//! Back dismisses one layer per press, and a covered parent does not act.
//!
//! A new child layer (popup, prompt or subview) of a player page supplies:
//!
//! - **Overlay query**: a read-only method on its own state, like
//!   `InventoryUiState::active_overlay`, that [`player_menu_owner`] reads
//!   to report `MenuOwner::PlayerOverlay`.
//! - **Back behavior**: a method that drops only its topmost layer and returns
//!   whether it did, called from [`PlayerMenuAdapter::back`].
//!   Do not add an Escape handler to the screen.
//! - **Widget guards**: the parent's keyboard, click and scroll handlers act
//!   only while the owner is the parent's, and the child's only while it is the child.
//!
//! Host children (Title and Paused) add a [`MenuOwner`] variant
//! resolved by [`host_owner`] or [`title_owner`] instead.
//! Interaction screens close through [`closes_interaction`].
//! Screens still check that their own target is valid.

use crate::{
    character_ui::SkillTreeOpen,
    inventory_ui::{InventoryOverlay, InventoryUiState},
};
use bevy::prelude::*;
use plutonian_game::{
    GameState,
    controls::{Control, Keybinds},
    player_menu::{MenuTab, PlayerMenu},
};
use strum::VariantArray;

/// The current owner of menu input. Resolved at each input boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuOwner {
    Blocked,
    World,
    Dialogue,
    PlayerPage(MenuTab),
    PlayerOverlay(MenuTab),
    Title,
    NameEntry,
    Creation,
    Profession,
    PauseMenu,
    PauseConfirm,
    SavePicker,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostMenu {
    Title,
    Paused,
}

/// Resolve the Title or Paused host owner from the state that is current right now.
///
/// Outside the requested state, during a pending transition, or if both
/// Settings and the save picker are somehow open, return `Blocked`.
pub(crate) fn host_owner(
    host: HostMenu,
    state: GameState,
    transition_pending: bool,
    settings_open: bool,
    picker_open: bool,
    confirm_open: bool,
) -> MenuOwner {
    let expected = match host {
        HostMenu::Title => GameState::Title,
        HostMenu::Paused => GameState::Paused,
    };
    if state != expected || transition_pending {
        return MenuOwner::Blocked;
    }
    match (settings_open, picker_open) {
        (true, true) => MenuOwner::Blocked,
        (true, false) => MenuOwner::Settings,
        (false, true) => MenuOwner::SavePicker,
        (false, false) => match host {
            HostMenu::Title => MenuOwner::Title,
            HostMenu::Paused if confirm_open => MenuOwner::PauseConfirm,
            HostMenu::Paused => MenuOwner::PauseMenu,
        },
    }
}

/// Resolve which part of the Title screen owns input. `host` is the Title
/// [`host_owner`], so a covered or transitioning host is returned unchanged
/// and the flow underneath never acts.
pub(crate) fn title_owner(
    host: MenuOwner,
    name_entry_open: bool,
    creation_open: bool,
    profession_open: bool,
) -> MenuOwner {
    if host != MenuOwner::Title {
        host
    } else if name_entry_open {
        MenuOwner::NameEntry
    } else if creation_open {
        MenuOwner::Creation
    } else if profession_open {
        MenuOwner::Profession
    } else {
        MenuOwner::Title
    }
}

#[derive(Clone, Copy)]
pub(crate) struct MenuShortcuts {
    tab: bool,
    inventory: bool,
    quest_log: bool,
    map: bool,
    equipment: bool,
    character: bool,
    powers: bool,
    escape: bool,
}

impl MenuShortcuts {
    pub(crate) fn read(keys: &ButtonInput<KeyCode>, bindings: &Keybinds) -> Self {
        Self {
            tab: keys.just_pressed(KeyCode::Tab),
            inventory: bindings.just_pressed(Control::Inventory, keys),
            quest_log: bindings.just_pressed(Control::QuestLog, keys),
            map: bindings.just_pressed(Control::Map, keys),
            equipment: bindings.just_pressed(Control::Equipment, keys),
            character: bindings.just_pressed(Control::Character, keys),
            powers: bindings.just_pressed(Control::Powers, keys),
            escape: keys.just_pressed(KeyCode::Escape),
        }
    }

    pub(crate) fn any_pressed(self) -> bool {
        self.tab
            || self.inventory
            || self.quest_log
            || self.map
            || self.equipment
            || self.character
            || self.powers
            || self.escape
    }

    pub(crate) fn escape(self) -> bool {
        self.escape
    }

    pub(crate) fn tab(self) -> bool {
        self.tab
    }
}

/// Whether this frame's keys close the interaction screen that `state` shows.
///
/// The caller owns the single transition request, made in `PreUpdate`,
/// so the screen's `Update` input never runs on the closing press.
pub(crate) fn closes_interaction(state: GameState, shortcuts: MenuShortcuts) -> bool {
    matches!(
        state,
        GameState::Looting | GameState::Storage | GameState::Trading | GameState::Crafting
    ) && (shortcuts.escape() || shortcuts.tab())
}

/// Resolve the player-menu branch from the state that is current right now.
pub(crate) fn player_menu_owner(
    menu: Option<&PlayerMenu>,
    inventory_overlay: InventoryOverlay,
    skill_tree_open: bool,
) -> MenuOwner {
    let Some(menu) = menu else {
        return MenuOwner::World;
    };
    let Some(tab) = MenuTab::VARIANTS
        .iter()
        .copied()
        .find(|&tab| menu.accepts(tab))
    else {
        return if menu.is_open() {
            MenuOwner::Blocked
        } else {
            MenuOwner::World
        };
    };

    let overlay_open = match tab {
        MenuTab::Inventory => inventory_overlay != InventoryOverlay::None,
        MenuTab::Character => skill_tree_open,
        MenuTab::Quest | MenuTab::Equipment | MenuTab::Powers | MenuTab::Map => false,
    };
    if overlay_open {
        MenuOwner::PlayerOverlay(tab)
    } else {
        MenuOwner::PlayerPage(tab)
    }
}

/// Dialogue owns Playing input before the player-menu or world route.
pub(crate) fn playing_owner(dialogue_open: bool, player_menu: MenuOwner) -> MenuOwner {
    if dialogue_open {
        MenuOwner::Dialogue
    } else {
        player_menu
    }
}

/// Groups player-menu and feature-overlay state used at input boundaries.
/// Overlay state is read through shared borrows; Back acquires only the
/// mutable state for the overlay it is about to dismiss.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct PlayerMenuAdapter<'w, 's> {
    menu: ParamSet<'w, 's, (Option<Res<'w, PlayerMenu>>, Option<ResMut<'w, PlayerMenu>>)>,
    inventory: ParamSet<
        'w,
        's,
        (
            Option<Res<'w, InventoryUiState>>,
            Option<ResMut<'w, InventoryUiState>>,
        ),
    >,
    skill_tree: ParamSet<
        'w,
        's,
        (
            Option<Res<'w, SkillTreeOpen>>,
            Option<ResMut<'w, SkillTreeOpen>>,
        ),
    >,
}

impl PlayerMenuAdapter<'_, '_> {
    pub(crate) fn owner(&mut self) -> MenuOwner {
        let menu = self.menu.p0();
        let inventory = self.inventory.p0();
        let skill_tree = self.skill_tree.p0();
        player_menu_owner(
            menu.as_deref(),
            inventory
                .as_deref()
                .map_or(InventoryOverlay::None, InventoryUiState::active_overlay),
            skill_tree
                .as_deref()
                .is_some_and(SkillTreeOpen::active_overlay),
        )
    }

    pub(crate) fn set_skill_tree_open(&mut self, open: bool) {
        if let Some(mut skill_tree) = self.skill_tree.p1() {
            skill_tree.set_if_neq(SkillTreeOpen(open));
        }
    }

    pub(crate) fn back(&mut self, owner: MenuOwner) -> bool {
        match owner {
            MenuOwner::PlayerOverlay(MenuTab::Inventory) => self
                .inventory
                .p1()
                .as_deref_mut()
                .is_some_and(InventoryUiState::cancel_modal),
            MenuOwner::PlayerOverlay(MenuTab::Character) => self
                .skill_tree
                .p1()
                .as_deref_mut()
                .is_some_and(SkillTreeOpen::cancel_modal),
            MenuOwner::Blocked
            | MenuOwner::World
            | MenuOwner::Dialogue
            | MenuOwner::Title
            | MenuOwner::NameEntry
            | MenuOwner::Creation
            | MenuOwner::Profession
            | MenuOwner::PauseMenu
            | MenuOwner::PauseConfirm
            | MenuOwner::SavePicker
            | MenuOwner::Settings
            | MenuOwner::PlayerPage(_)
            | MenuOwner::PlayerOverlay(
                MenuTab::Quest | MenuTab::Equipment | MenuTab::Powers | MenuTab::Map,
            ) => false,
        }
    }

    pub(crate) fn cycle_tab(&mut self, keys: &ButtonInput<KeyCode>) -> bool {
        self.menu
            .p1()
            .as_deref_mut()
            .is_some_and(|menu| menu.cycle_tab(keys))
    }

    pub(crate) fn shortcuts(&mut self, shortcuts: MenuShortcuts) -> bool {
        self.menu.p1().as_deref_mut().is_some_and(|menu| {
            menu.shortcuts(
                shortcuts.tab,
                shortcuts.inventory,
                shortcuts.quest_log,
                shortcuts.map,
                shortcuts.equipment,
                shortcuts.character,
                shortcuts.powers,
                shortcuts.escape,
            )
        })
    }

    pub(crate) fn show(&mut self, tab: MenuTab) {
        if let Some(menu) = self.menu.p1().as_deref_mut() {
            menu.show(tab);
        }
    }

    pub(crate) fn request_close(&mut self) {
        if let Some(menu) = self.menu.p1().as_deref_mut() {
            menu.request_close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_menu_owner_tracks_only_the_active_page_overlay() {
        let mut menu = PlayerMenu::default();
        assert_eq!(
            player_menu_owner(None, InventoryOverlay::None, false),
            MenuOwner::World
        );
        assert_eq!(
            player_menu_owner(Some(&menu), InventoryOverlay::None, false),
            MenuOwner::World
        );

        menu.show(MenuTab::Inventory);
        assert_eq!(
            player_menu_owner(Some(&menu), InventoryOverlay::None, false),
            MenuOwner::PlayerPage(MenuTab::Inventory)
        );
        assert_eq!(
            player_menu_owner(Some(&menu), InventoryOverlay::ItemPopup, true),
            MenuOwner::PlayerOverlay(MenuTab::Inventory)
        );

        menu.show(MenuTab::Character);
        assert_eq!(
            player_menu_owner(Some(&menu), InventoryOverlay::ItemPopup, false),
            MenuOwner::PlayerPage(MenuTab::Character)
        );
        assert_eq!(
            player_menu_owner(Some(&menu), InventoryOverlay::None, true),
            MenuOwner::PlayerOverlay(MenuTab::Character)
        );

        menu.request_close();
        assert_eq!(
            player_menu_owner(Some(&menu), InventoryOverlay::None, false),
            MenuOwner::Blocked
        );
    }

    #[test]
    fn open_dialogue_owns_playing_input_before_the_menu_or_world() {
        assert_eq!(
            playing_owner(true, MenuOwner::PlayerOverlay(MenuTab::Inventory)),
            MenuOwner::Dialogue
        );
        assert_eq!(
            playing_owner(false, MenuOwner::PlayerPage(MenuTab::Map)),
            MenuOwner::PlayerPage(MenuTab::Map)
        );
    }

    #[test]
    fn host_owner_resolves_state_transitions_and_layers() {
        for (host, state, pending, settings, picker, confirm, expected) in [
            (
                HostMenu::Title,
                GameState::Playing,
                false,
                false,
                false,
                false,
                MenuOwner::Blocked,
            ),
            (
                HostMenu::Paused,
                GameState::Title,
                false,
                false,
                false,
                false,
                MenuOwner::Blocked,
            ),
            (
                HostMenu::Paused,
                GameState::Paused,
                true,
                false,
                false,
                false,
                MenuOwner::Blocked,
            ),
            (
                HostMenu::Title,
                GameState::Title,
                true,
                false,
                false,
                false,
                MenuOwner::Blocked,
            ),
            (
                HostMenu::Paused,
                GameState::Paused,
                false,
                true,
                false,
                false,
                MenuOwner::Settings,
            ),
            (
                HostMenu::Paused,
                GameState::Paused,
                false,
                false,
                true,
                false,
                MenuOwner::SavePicker,
            ),
            (
                HostMenu::Paused,
                GameState::Paused,
                false,
                true,
                true,
                true,
                MenuOwner::Blocked,
            ),
            (
                HostMenu::Title,
                GameState::Title,
                false,
                true,
                true,
                false,
                MenuOwner::Blocked,
            ),
            (
                HostMenu::Title,
                GameState::Title,
                false,
                false,
                false,
                true,
                MenuOwner::Title,
            ),
            (
                HostMenu::Paused,
                GameState::Paused,
                false,
                false,
                false,
                true,
                MenuOwner::PauseConfirm,
            ),
            (
                HostMenu::Paused,
                GameState::Paused,
                false,
                false,
                false,
                false,
                MenuOwner::PauseMenu,
            ),
        ] {
            assert_eq!(
                host_owner(host, state, pending, settings, picker, confirm),
                expected,
                "{host:?} state={state:?} pending={pending} settings={settings} picker={picker} confirm={confirm}"
            );
        }
    }
}
