//! Replays the shipped caravan story through its dialogue topics alone,
//! so the outcomes stay comparable however the catalogs express the story.

use super::test_support::{choose_topic, interaction_app_with, leave_modal, press_interact};
use super::tests::{assert_reply, offered_topics};
use crate::{
    GameState,
    attributes::PriceMultiplier,
    combat::{ActorDefeated, ConfirmedHit},
    content::{ContentId, Items, NpcId, ShopId},
    crafting::{BRAISED_WORM_RECIPE, Crafted, HEALING_POTION_RECIPE, KnownRecipes},
    dialogue::{Dialogue, Speaker},
    inventory::{Inventory, ItemKind},
    player::PlayerWorldExt as _,
    quest::{
        CONTAIN_THE_HUSHCAPS, FactId, GREET_THE_CARAVAN, LEARN_TO_COOK, MYCELIUM_GOAL, QuestAction,
        QuestId, QuestJournal, QuestPlugin, QuestStatus, QuestTransition, QuestTransitionKind,
        TOVANS_CRAFTING, TOVANS_MYCELIUM, restore_test_journal, test_relay_journal,
    },
    save::RespawnClock,
    test_app::finish_app,
    trading::{ActiveMerchant, Scrip, ShopUnlocks, TradingPlugin, item_prices},
    world::AreaId,
};
use bevy::prelude::*;
use std::collections::BTreeMap;

const CARAVAN: [NpcId; 4] = [NpcId::Isera, NpcId::Vey, NpcId::Tovan, NpcId::Orla];
/// Far enough apart that only the speaker beside the player is in reach.
const SPEAKER_SPACING_M: f32 = 20.0;

struct Story {
    app: App,
    speakers: BTreeMap<NpcId, Entity>,
}

impl Story {
    /// The relay is done and Nemi is waiting to hear about the caverns.
    fn new() -> Self {
        let mut app = interaction_app_with(|_| {});
        app.insert_resource(crate::content::test_recipes().clone())
            .insert_resource(crate::content::test_npcs())
            .init_resource::<RespawnClock>()
            .add_message::<ActorDefeated>()
            .add_message::<ConfirmedHit>()
            .add_plugins((QuestPlugin, TradingPlugin));
        let mut journal = test_relay_journal();
        journal.offer_cavern_report();
        journal.record_fact(FactId::new("reported_archive_hushcap"));
        for id in journal
            .defeat_requirement(
                crate::quest::CONTAIN_THE_HUSHCAPS,
                crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
            )
            .expect("cavern defeat requirement")
            .placements
        {
            journal.record_defeat(id);
        }
        journal.take_completion_xp();
        app.insert_resource(journal);
        let speakers = [NpcId::Nemi]
            .into_iter()
            .chain(CARAVAN)
            .zip((1..).map(|place: u8| f32::from(place) * SPEAKER_SPACING_M))
            .map(|(npc, x)| {
                let mut speaker = app.world_mut().spawn((
                    npc,
                    Speaker::new(npc, AreaId::NivalisBasin, 1.0),
                    Transform::from_xyz(x, 0.0, -1.0),
                ));
                if npc == NpcId::Tovan {
                    speaker.insert(crate::crossing::tovan_merchant());
                }
                (npc, speaker.id())
            })
            .collect();
        finish_app(&mut app, 3);
        Self { app, speakers }
    }

    /// The lifecycle messages emitted since the last call.
    fn take_messages(&mut self) -> Vec<(QuestId, QuestTransitionKind)> {
        self.app
            .world_mut()
            .resource_mut::<Messages<QuestTransition>>()
            .drain()
            .map(|message| (message.quest_id, message.kind))
            .collect()
    }

    fn journal(&self) -> &QuestJournal {
        self.app.world().resource::<QuestJournal>()
    }

    fn record(&mut self, action: QuestAction) {
        self.app
            .world_mut()
            .resource_mut::<QuestJournal>()
            .record(action);
    }

    fn arrive(&mut self) {
        self.record(QuestAction::CaravanArrived);
    }

    fn kill(&mut self, npc: NpcId) {
        self.app
            .world_mut()
            .resource_mut::<QuestJournal>()
            .record_npc_death(npc, "Someone");
    }

    fn open(&mut self, npc: NpcId) {
        let x = self
            .app
            .world()
            .get::<Transform>(self.speakers[&npc])
            .expect("speaker pose")
            .translation
            .x;
        self.app
            .world_mut()
            .actor_data_mut::<Transform>()
            .translation
            .x = x;
        press_interact(&mut self.app);
        assert!(self.app.world().resource::<Dialogue>().is_open(), "{npc}");
    }

    fn close(&mut self) {
        self.app.world_mut().resource_mut::<Dialogue>().clear();
        self.app.update();
    }

    /// The topics `npc` lists right now, in order.
    fn offered(&mut self, npc: NpcId) -> Vec<String> {
        self.open(npc);
        let offered = offered_topics(self.app.world(), npc);
        self.close();
        offered
    }

    fn say(&mut self, npc: NpcId, topic: &'static str, outcome: &'static str) {
        self.open(npc);
        choose_topic(&mut self.app, topic);
        assert_reply(self.app.world(), npc, (topic, outcome));
        self.close();
    }

    fn status(&self, quest: QuestId) -> Option<QuestStatus> {
        self.journal().status(quest)
    }

    fn objective(&self, quest: QuestId) -> Option<&str> {
        self.journal().current_objective(quest)
    }

    /// The XP queued since the last call is exactly these quests' rewards.
    fn assert_paid(&mut self, quests: &[QuestId]) {
        let expected: u64 = quests
            .iter()
            .map(|&quest| {
                self.journal()
                    .completion_reward(quest)
                    .expect("catalog reward")
            })
            .sum();
        let paid = self
            .app
            .world_mut()
            .resource_mut::<QuestJournal>()
            .take_completion_xp();
        assert_eq!(paid, expected, "XP for {quests:?}");
    }

    fn give(&mut self, item: ItemKind, count: u32) {
        assert!(self.app.world_mut().actor_data_mut::<Inventory>().add(
            item,
            count,
            crate::content::test_items()
        ));
    }

    fn carried(&self, item: ItemKind) -> u32 {
        self.app.world().actor_data::<Inventory>().count(item)
    }

    fn scrip(&self) -> u64 {
        self.app.world().actor_data::<Scrip>().get()
    }

    fn knows(&self, recipe: ContentId) -> bool {
        self.app.world().actor_data::<KnownRecipes>().knows(recipe)
    }

    fn shop_unlocked(&self) -> bool {
        self.app
            .world()
            .resource::<ShopUnlocks>()
            .is_unlocked(ShopId::new("tovan"))
    }

    fn craft(&mut self, item: ItemKind, quantity: u32) {
        self.app.world_mut().trigger(Crafted { item, quantity });
        self.app.world_mut().flush();
    }

    /// Round-trip the journal through its checkpoint form.
    fn restore(&mut self) {
        let snapshot = self.journal().snapshot();
        let decoded = bitcode::decode(&bitcode::encode(&snapshot)).expect("saved quest journal");
        let restored = restore_test_journal(&decoded);
        assert_eq!(restored.pending_completion_xp(), 0);
        self.app.insert_resource(restored);
    }

    fn sell_samples(&mut self) {
        let samples = (ItemKind::Mycelium, MYCELIUM_GOAL);
        self.give(samples.0, samples.1);
        let price = item_prices(
            self.app.world().resource::<Items>(),
            samples.0,
            *self.app.world().actor_data::<PriceMultiplier>(),
        )
        .expect("samples are tradable")
        .sell;
        let scrip = self.scrip();
        self.say(NpcId::Tovan, "show_mycelium", "samples_examined");
        assert_eq!(self.carried(samples.0), 0);
        assert_eq!(self.scrip(), scrip + price * u64::from(samples.1));
        assert!(self.shop_unlocked());
        assert_eq!(self.status(TOVANS_MYCELIUM), Some(QuestStatus::Completed));
    }

    fn trade(&mut self) {
        self.open(NpcId::Tovan);
        choose_topic(&mut self.app, "trade");
        self.app.update();
        assert_eq!(
            self.app.world().resource::<ActiveMerchant>().0,
            Some(self.speakers[&NpcId::Tovan])
        );
        assert_eq!(
            *self.app.world().resource::<State<GameState>>().get(),
            GameState::Trading
        );
        leave_modal(&mut self.app);
    }

    /// Crafting lesson, then cooking lesson, each paid once on its report.
    fn finish_lessons(&mut self) {
        assert!(!self.offered(NpcId::Orla).contains(&"learn_cooking".into()));
        self.say(NpcId::Tovan, "learn_crafting", "crafting_taught");
        assert!(self.knows(HEALING_POTION_RECIPE));
        assert_eq!(self.objective(TOVANS_CRAFTING), Some("craft_potions"));
        assert!(
            !self
                .offered(NpcId::Tovan)
                .contains(&"report_crafting".into())
        );
        self.restore();
        let (_, goal) = self
            .journal()
            .entries()
            .find(|(quest, _)| quest.id == TOVANS_CRAFTING)
            .and_then(|(quest, _)| quest.objectives[0].craft_goal())
            .expect("potion goal");
        self.craft(ItemKind::HealingPotion, goal);
        assert_eq!(self.objective(TOVANS_CRAFTING), Some("report_crafting"));
        self.assert_paid(&[]);
        self.say(NpcId::Tovan, "report_crafting", "crafting_reported");
        self.assert_paid(&[TOVANS_CRAFTING]);
        assert!(
            !self
                .offered(NpcId::Tovan)
                .contains(&"report_crafting".into())
        );

        self.say(NpcId::Orla, "learn_cooking", "cooking_taught");
        assert!(self.knows(BRAISED_WORM_RECIPE));
        self.craft(ItemKind::BraisedWorm, 1);
        assert!(!self.offered(NpcId::Orla).contains(&"report_cooking".into()));
        self.app
            .world_mut()
            .resource_mut::<QuestJournal>()
            .record_consumption(ItemKind::BraisedWorm);
        self.restore();
        assert_eq!(self.objective(LEARN_TO_COOK), Some("report_cooking"));
        self.say(NpcId::Orla, "report_cooking", "cooking_reported");
        self.assert_paid(&[LEARN_TO_COOK]);
        assert!(!self.offered(NpcId::Orla).contains(&"learn_cooking".into()));
        assert!(!self.offered(NpcId::Orla).contains(&"report_cooking".into()));
    }
}

#[test]
fn caravan_story_in_order() {
    let mut story = Story::new();
    story.take_messages();
    story.say(NpcId::Nemi, "report_cavern_hushcaps", "cavern_reported");
    // One conversation settles both quests, announcing each once.
    assert_eq!(
        story.take_messages(),
        [
            (CONTAIN_THE_HUSHCAPS, QuestTransitionKind::Completed),
            (GREET_THE_CARAVAN, QuestTransitionKind::Started),
        ]
    );
    assert_eq!(story.objective(GREET_THE_CARAVAN), Some("greet_isera"));
    story.assert_paid(&[CONTAIN_THE_HUSHCAPS]);
    story.arrive();

    assert_eq!(
        story.offered(NpcId::Isera),
        ["greetings", "crossing", "second_light"]
    );
    assert_eq!(story.offered(NpcId::Vey), ["greetings", "velliks"]);
    assert_eq!(story.offered(NpcId::Tovan), ["greetings", "craft"]);
    assert_eq!(story.offered(NpcId::Orla), ["greetings", "home"]);
    // Leaving a conversation accepts nothing.
    assert_eq!(story.status(TOVANS_MYCELIUM), None);

    story.say(NpcId::Isera, "greetings", "isera_greeted");
    story.say(NpcId::Vey, "greetings", "vey_greeted");
    story.say(NpcId::Tovan, "greetings", "mycelium_offered");
    assert_eq!(story.objective(GREET_THE_CARAVAN), Some("greet_orla"));
    assert_eq!(story.objective(TOVANS_MYCELIUM), Some("bring_mycelium"));
    assert_eq!(story.offered(NpcId::Tovan), ["show_mycelium", "craft"]);

    // Without the samples the sale is refused and nothing changes hands.
    let scrip = story.scrip();
    story.say(NpcId::Tovan, "show_mycelium", "samples_needed");
    assert_eq!(story.scrip(), scrip);
    assert!(!story.shop_unlocked());

    story.restore();
    story.say(NpcId::Orla, "greetings", "orla_greeted");
    assert_eq!(
        story.status(GREET_THE_CARAVAN),
        Some(QuestStatus::Completed)
    );
    story.assert_paid(&[GREET_THE_CARAVAN]);

    story.sell_samples();
    story.assert_paid(&[TOVANS_MYCELIUM]);
    story.restore();
    assert_eq!(
        story.offered(NpcId::Tovan),
        ["trade", "learn_crafting", "craft"]
    );
    story.trade();
    story.finish_lessons();
    assert_eq!(story.offered(NpcId::Tovan), ["trade", "craft"]);
}

#[test]
fn caravan_story_out_of_order() {
    let mut story = Story::new();
    story.arrive();
    // Trade with Tovan and learn both lessons before reporting to Nemi.
    assert_eq!(story.offered(NpcId::Isera), ["crossing", "second_light"]);
    assert_eq!(story.offered(NpcId::Tovan), ["greetings", "craft"]);
    story.say(NpcId::Tovan, "greetings", "mycelium_offered");
    story.sell_samples();
    story.assert_paid(&[TOVANS_MYCELIUM]);
    story.finish_lessons();

    story.restore();
    story.say(NpcId::Nemi, "report_cavern_hushcaps", "cavern_reported");
    story.assert_paid(&[CONTAIN_THE_HUSHCAPS]);
    // Tovan's earlier greeting is remembered, so he offers no second one.
    assert_eq!(story.offered(NpcId::Tovan), ["trade", "craft"]);
    story.say(NpcId::Orla, "greetings", "orla_greeted");
    story.say(NpcId::Vey, "greetings", "vey_greeted");
    assert_eq!(story.objective(GREET_THE_CARAVAN), Some("greet_isera"));
    story.restore();
    story.say(NpcId::Isera, "greetings", "isera_greeted");
    assert_eq!(
        story.status(GREET_THE_CARAVAN),
        Some(QuestStatus::Completed)
    );
    story.assert_paid(&[GREET_THE_CARAVAN]);
}

#[test]
fn greeting_tovan_before_the_wagons_park_still_takes_up_his_request() {
    let mut story = Story::new();
    story.say(NpcId::Nemi, "report_cavern_hushcaps", "cavern_reported");
    story.say(NpcId::Tovan, "greetings", "tovan_greeted");
    assert_eq!(story.objective(TOVANS_MYCELIUM), Some("bring_mycelium"));
    story.arrive();
    assert_eq!(story.offered(NpcId::Tovan), ["show_mycelium", "craft"]);
}

#[test]
fn caravan_deaths_withhold_and_fail_the_dependent_quests() {
    let mut story = Story::new();
    story.kill(NpcId::Orla);
    story.say(
        NpcId::Nemi,
        "report_cavern_hushcaps",
        "cavern_reported_no_greeting",
    );
    story.arrive();
    story.restore();
    assert_eq!(story.status(GREET_THE_CARAVAN), None);
    assert_eq!(story.offered(NpcId::Vey), ["velliks"]);

    let mut story = Story::new();
    story.say(NpcId::Nemi, "report_cavern_hushcaps", "cavern_reported");
    story.assert_paid(&[CONTAIN_THE_HUSHCAPS]);
    story.arrive();
    story.say(NpcId::Tovan, "greetings", "mycelium_offered");
    story.kill(NpcId::Tovan);
    assert_eq!(story.status(TOVANS_MYCELIUM), Some(QuestStatus::Failed));
    assert_eq!(story.status(GREET_THE_CARAVAN), Some(QuestStatus::Failed));
    assert_eq!(story.status(TOVANS_CRAFTING), None);
    assert!(!story.shop_unlocked());
    story.assert_paid(&[]);
}
