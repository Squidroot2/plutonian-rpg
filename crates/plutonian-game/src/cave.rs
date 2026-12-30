// All three chambers share the same floor elevation in the Blender terrain.
pub const CHAMBER_FLOOR_Y: f32 = -5.5;

#[cfg(test)]
mod tests {
    use crate::{
        combat::{ActorDefeated, Dead},
        hushcap,
        quest::{CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, FactId, QuestJournal, test_relay_journal},
        save::EncounterId,
    };
    use bevy::{ecs::system::RunSystemOnce, prelude::*};

    #[test]
    fn only_new_distinct_cavern_defeats_during_the_active_quest_count() {
        let mut world = World::new();
        world.init_resource::<Messages<ActorDefeated>>();
        world.insert_resource(test_relay_journal());
        let early = world
            .spawn((
                EncounterId::Added(crate::content::ContentId::new("cave_gallery_far_hushcap")),
                hushcap::Hushcap,
                Dead,
            ))
            .id();
        world.write_message(ActorDefeated(early));
        world
            .run_system_once(crate::quest::record_defeats)
            .expect("read early defeat");
        world.resource_mut::<Messages<ActorDefeated>>().clear();
        world.resource_mut::<QuestJournal>().offer_cavern_report();
        world
            .resource_mut::<QuestJournal>()
            .record_fact(FactId::new("reported_archive_hushcap"));

        let archive = world
            .spawn((
                EncounterId::Added(crate::content::ContentId::new("relay_archive_hushcap")),
                hushcap::Hushcap,
            ))
            .id();
        world.write_message(ActorDefeated(archive));
        for id in [
            crate::content::ContentId::new("cave_first_west_hushcap"),
            crate::content::ContentId::new("cave_first_east_hushcap"),
            crate::content::ContentId::new("cave_split_west_hushcap"),
            crate::content::ContentId::new("cave_split_east_hushcap"),
            crate::content::ContentId::new("cave_first_west_hushcap"),
        ] {
            let entity = world.spawn((EncounterId::Added(id), hushcap::Hushcap)).id();
            world.write_message(ActorDefeated(entity));
        }
        world
            .run_system_once(crate::quest::record_defeats)
            .expect("count four eligible Hushcaps");
        let journal = world.resource::<QuestJournal>();
        assert_eq!(
            journal.defeat_count(
                crate::quest::CONTAIN_THE_HUSHCAPS,
                CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE
            ),
            4
        );
        assert!(!journal.defeat_satisfied(
            crate::quest::CONTAIN_THE_HUSHCAPS,
            CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE
        ));

        let fifth = world
            .spawn((
                EncounterId::Added(crate::content::ContentId::new("cave_split_far_hushcap")),
                hushcap::Hushcap,
            ))
            .id();
        world.write_message(ActorDefeated(fifth));
        world
            .run_system_once(crate::quest::record_defeats)
            .expect("settle the fifth defeat");
        let journal = world.resource::<QuestJournal>();
        assert!(
            !journal.is_complete(crate::quest::CONTAIN_THE_HUSHCAPS),
            "the fifth defeat leaves the return to Nemi current"
        );
        assert!(journal.expects_fact(FactId::new("reported_cavern_hushcaps")));
        assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
        world
            .resource_mut::<QuestJournal>()
            .record_fact(FactId::new("reported_cavern_hushcaps"));
        assert!(
            world
                .resource::<QuestJournal>()
                .is_complete(crate::quest::CONTAIN_THE_HUSHCAPS)
        );
        let reward = world
            .resource::<QuestJournal>()
            .completion_reward(crate::quest::CONTAIN_THE_HUSHCAPS)
            .expect("contain reward");
        assert_eq!(
            world.resource_mut::<QuestJournal>().take_completion_xp(),
            reward
        );
    }
}
