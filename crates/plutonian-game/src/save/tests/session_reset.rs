use super::common::*;

#[test]
fn session_reset_works_without_ui_plugins() {
    let dir = TestDirectory::new();
    let (mut world, ..) = bed_world(dir.path());
    init_session_reset_resources(&mut world);
    world.insert_resource(test_items().clone());
    let mut menu = PlayerMenu::default();
    menu.show(crate::player_menu::MenuTab::Inventory);
    world.insert_resource(menu);
    // No UI plugin (and therefore no SessionReset observer) is registered:
    // the reset still completes and gameplay state resets directly.
    reset_session(&mut world);
    assert!(
        !world.resource::<PlayerMenu>().is_open(),
        "gameplay menu resets directly with no UI plugin registered"
    );
}
