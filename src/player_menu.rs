//! Which player menu is open. Gameplay reads this to block input;
//! the screen that shows it belongs to the UI.

use bevy::prelude::*;
use strum::VariantArray;

#[derive(Component, Default, Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub(crate) enum MenuTab {
    #[default]
    Quest,
    Inventory,
    Equipment,
    Character,
    Powers,
    Map,
}

#[derive(Resource, Default)]
pub(crate) struct PlayerMenu {
    open: bool,
    close_requested: bool,
    tab: MenuTab,
}

impl PlayerMenu {
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// True if the menu is open on the given tab
    pub(crate) fn is_on(&self, tab: MenuTab) -> bool {
        self.open && self.tab == tab
    }

    /// True if menu is on tab and the menu is not closing
    pub(crate) fn accepts(&self, tab: MenuTab) -> bool {
        self.is_on(tab) && !self.close_requested
    }

    /// Shows the given tab. Opens the menu if it's not open
    pub(crate) fn show(&mut self, tab: MenuTab) {
        self.open = true;
        self.close_requested = false;
        self.tab = tab;
    }

    /// Ctrl+Tab cycles pages without taking left/right from controls within a page.
    pub(crate) fn cycle_tab(&mut self, keys: &ButtonInput<KeyCode>) -> bool {
        if !self.open
            || self.close_requested
            || !keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
        {
            return false;
        }
        let tabs = MenuTab::VARIANTS;
        let index = tabs
            .iter()
            .position(|&tab| tab == self.tab)
            .expect("the active tab must be in the player menu");
        let step = if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            tabs.len() - 1
        } else {
            1
        };
        self.show(tabs[(index + step) % tabs.len()]);
        true
    }

    // Keep capturing raw input until the end of the closing frame.
    pub(crate) fn shortcuts(
        &mut self,
        tab: bool,
        inventory: bool,
        quest_log: bool,
        map: bool,
        equipment: bool,
        character: bool,
        powers: bool,
        escape: bool,
    ) -> bool {
        if escape {
            if self.open {
                self.close_requested = true;
                return true;
            }
            return false;
        }
        if tab {
            if self.open {
                self.close_requested = true;
            } else {
                self.show(self.tab);
            }
        } else if let Some(target) = [
            (inventory, MenuTab::Inventory),
            (quest_log, MenuTab::Quest),
            (map, MenuTab::Map),
            (equipment, MenuTab::Equipment),
            (character, MenuTab::Character),
            (powers, MenuTab::Powers),
        ]
        .into_iter()
        .find_map(|(pressed, target)| pressed.then_some(target))
        {
            if self.is_on(target) {
                self.close_requested = true;
            } else {
                self.show(target);
            }
        }
        self.open
    }

    /// True from a close request until [`PlayerMenu::hide`] at the end of that frame.
    pub(crate) fn is_closing(&self) -> bool {
        self.close_requested
    }

    /// Asks the open menu to close; it stays open until the frame ends.
    pub(crate) fn request_close(&mut self) {
        self.close_requested = true;
    }

    pub(crate) fn hide(&mut self) {
        self.open = false;
        self.close_requested = false;
    }
}
