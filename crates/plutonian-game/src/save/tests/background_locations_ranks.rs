use super::common::*;

#[test]
fn bed_save_preserves_the_chosen_background() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());
    world.entity_mut(player).insert(BackgroundId::Guard);
    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("read the background save");
    assert_eq!(saved.background, Some(BackgroundId::Guard));
    let data = crate::save::read_document(&dir.path()).expect("inspect background save");
    assert_eq!(data["background"], "guard");
}

#[test]
fn discovered_locations_and_visited_areas_survive_bed_save_and_reload() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    let nest = ContentId::new("worm_nest");
    assert_eq!(
        world.actor_data::<DiscoveredLocations>().0,
        BTreeSet::from([ContentId::new("nivalis")])
    );
    world.actor_data_mut::<DiscoveredLocations>().0.insert(nest);
    world.actor_data_mut::<LastDiscovery>().0 = Some(nest);
    let mut visited = world.actor_data::<VisitedAreas>().clone();
    visited.enter(AreaId::ClaraAbbey);
    *world.actor_data_mut::<VisitedAreas>() = visited.clone();
    interact_with(&mut world, bed);
    assert_eq!(world.actor_data::<LastDiscovery>().0, None);
    world
        .actor_data_mut::<VisitedAreas>()
        .enter(AreaId::OldRelay);
    world
        .actor_data_mut::<DiscoveredLocations>()
        .0
        .insert(ContentId::new("old_relay"));
    let saved = read_save(&dir.path()).expect("reload saved discoveries");
    assert_eq!(
        saved.discovered_locations.0,
        BTreeSet::from([ContentId::new("nivalis"), nest])
    );
    assert_eq!(saved.visited_areas, visited);
}

#[test]
fn bed_save_restores_ranks_points_and_full_derived_pools() {
    use crate::{combat::Uumma, player::Stamina};

    let dir = TestDirectory::new();
    let file = dir.path();
    let (mut world, bed, player, _) = bed_world(file.clone());
    let ranks = AttributeRanks::default()
        .with_rank(AttributeId::Vitality, 12)
        .with_rank(AttributeId::Endurance, 10)
        .with_rank(AttributeId::Focus, 8);
    let progress = CharacterProgress {
        level: crate::level::Level::new(8).expect("valid test level"),
        unspent: 9,
        skill_unspent: 4,
        granted_skill_points: 0,
    };
    let xp = Experience(41);
    world
        .entity_mut(player)
        .insert((ranks.clone(), progress, xp));
    interact_with(&mut world, bed);
    let saved = read_save(&dir.path()).expect("read the saved progression");
    let restored = world.spawn((
        Player::default(),
        saved
            .progression
            .player_components(saved.meal, crate::content::test_skills()),
        saved.player_experience(),
    ));
    assert_eq!(restored.get::<AttributeRanks>(), Some(&ranks));
    assert_eq!(restored.get::<CharacterProgress>(), Some(&progress));
    assert_eq!(restored.get::<Experience>(), Some(&xp));
    let effects = ranks.effects();
    assert_eq!(
        restored.get::<Health>().expect("derived health").current(),
        effects.health
    );
    assert_eq!(
        restored.get::<Stamina>().expect("derived stamina").tuning(),
        (effects.stamina, effects.stamina_per_second)
    );
    assert_eq!(
        restored
            .get::<Stamina>()
            .expect("derived stamina")
            .fraction(),
        1.0
    );
    let pool = restored.get::<Uumma>().expect("derived uumma");
    assert_eq!(
        (pool.current(), pool.maximum()),
        (effects.uumma, effects.uumma)
    );
    assert!(
        (pool.rate() - effects.uumma_per_second).abs() < 1e-9,
        "uumma rate must match Focus effects, got {}",
        pool.rate()
    );
    assert_eq!(
        restored
            .get::<AttributeRanks>()
            .expect("restored ranks")
            .rank(AttributeId::Focus),
        8
    );
}
