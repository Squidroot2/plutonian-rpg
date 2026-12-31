//! Quest progression: fresh gameplay inputs, persistent settlement
//! and external failures.

use super::defeat::DefeatCredit;
use super::journal::{QuestJournal, QuestOutcome, QuestProgress};
use super::transitions::{QuestTransition, QuestTransitionKind, queue_transition};
use crate::{
    content::{ContentId, ItemKind, LocationId, NpcId},
    quest::{FactCatalog, FactId, QuestAction, QuestDefinition, QuestEvent, QuestId, predicate},
    world::WorldLayout,
};
use plutonian_content::{Condition, Destination, Transition};
use std::collections::{BTreeMap, BTreeSet};

/// One confirmed gameplay occurrence handed to progression.
/// Reading a predicate never constructs one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FreshInput {
    SessionStart,
    Action(QuestAction),
    Event(QuestEvent),
    Ate(ItemKind),
    LearnedPower(ContentId),
    CastPower(ContentId),
    Crafted { item: ItemKind, quantity: u32 },
}

impl FreshInput {
    /// Match this fresh input against a borrowed authored condition.
    fn matches(self, condition: &Condition) -> bool {
        match (self, condition) {
            (Self::SessionStart, Condition::SessionStart) => true,
            (Self::Action(input), Condition::Action(authored)) => input == *authored,
            (Self::Event(input), Condition::Event(authored)) => input == *authored,
            (Self::Ate(input), Condition::Ate(authored)) => input == *authored,
            (Self::LearnedPower(input), Condition::LearnedPower(authored)) => input == *authored,
            (Self::CastPower(input), Condition::CastPower(authored)) => input == *authored,
            (Self::Crafted { item, .. }, Condition::Crafted { item: authored, .. }) => {
                item == *authored
            }
            _ => false,
        }
    }

    fn action(self) -> Option<QuestAction> {
        match self {
            Self::Action(action) => Some(action),
            _ => None,
        }
    }
}

impl QuestJournal {
    /// Record an action, update its history first, and process the fresh
    /// occurrence even when history already held it.
    pub fn record(&mut self, action: QuestAction) {
        let history_changed = self.occurred.insert(action);
        let progressed = self.apply_fresh(FreshInput::Action(action));
        if history_changed || progressed {
            self.bump_revision();
        }
    }

    /// Record a confirmed event, even if its subject is already remembered.
    pub fn record_event(&mut self, event: QuestEvent) {
        let history_changed = self.remembered.insert(event);
        let progressed = self.apply_fresh(FreshInput::Event(event));
        if history_changed || progressed {
            self.bump_revision();
        }
    }

    /// Remember a fact from outside the crate, refusing one `facts` does not
    /// declare: a journal holding it could be saved but never loaded.
    pub fn record_declared_fact(
        &mut self,
        facts: &FactCatalog,
        fact: FactId,
    ) -> Result<(), String> {
        facts.require(fact)?;
        self.record_fact(fact);
        Ok(())
    }

    /// Remember a declared fact once. Quests waiting on it settle at once.
    pub(crate) fn record_fact(&mut self, fact: FactId) {
        if self.facts.insert(fact) {
            self.settle(None);
            self.bump_revision();
        }
    }

    /// Record a fresh consumption of an edible item. The food owner
    /// calls this only after eating succeeds; nothing is remembered,
    /// so eating before an objective, a refused attempt, and
    /// reloading never advance a quest waiting on `Ate`.
    pub(crate) fn record_consumption(&mut self, item: ItemKind) {
        if self.apply_fresh(FreshInput::Ate(item)) {
            self.bump_revision();
        }
    }

    /// Record studying a manual for `power`. Nothing is remembered;
    /// early credit when a Power is already known uses a dialogue fact.
    pub(crate) fn record_learned_power(&mut self, power: ContentId) {
        if self.apply_fresh(FreshInput::LearnedPower(power)) {
            self.bump_revision();
        }
    }

    /// Record a completed player cast of `power`. Nothing is remembered,
    /// so casting before the practice objective does not pre-credit it.
    pub(crate) fn record_cast_power(&mut self, power: ContentId) {
        if self.apply_fresh(FreshInput::CastPower(power)) {
            self.bump_revision();
        }
    }

    /// Credit crafted output toward active craft objectives.
    pub(in crate::quest) fn record_craft(&mut self, item: ItemKind, quantity: u32) {
        if self.apply_fresh(FreshInput::Crafted { item, quantity }) {
            self.bump_revision();
        }
    }

    /// Apply one fresh input to eligible active quests once, then settle
    /// persistent rules and any fresh starts. A craft batch settles only
    /// when it advances an objective, keeping the previous craft contract.
    fn apply_fresh(&mut self, input: FreshInput) -> bool {
        match input {
            FreshInput::Crafted { .. } => {
                let (mut changed, advanced) = self.apply_crafted(input);
                if advanced {
                    changed |= self.settle(None);
                }
                changed
            }
            _ => {
                let mut changed = self.apply_confirmed(input);
                changed |= self.settle(Some(input));
                changed
            }
        }
    }

    /// Match a confirmed occurrence against active quests once each.
    /// An action interrupt wins over a matching objective edge.
    fn apply_confirmed(&mut self, input: FreshInput) -> bool {
        let mut changed = false;
        for quest in self.catalog.iter() {
            let Some(active) = self.progress.get(&quest.id).map(|entry| &entry.outcome) else {
                continue;
            };
            let QuestOutcome::Active(index) = *active else {
                continue;
            };
            if let Some(action) = input.action()
                && let Some(interrupt) = quest
                    .interrupts
                    .iter()
                    .find(|interrupt| interrupt.on == action)
            {
                changed |= Self::fail_quest(
                    quest,
                    &interrupt.reason,
                    &mut self.progress,
                    &mut self.pending_transitions,
                );
                continue;
            }
            let Some(transition) = quest.objectives[index]
                .transitions
                .iter()
                .find(|transition| input.matches(&transition.when))
            else {
                continue;
            };
            changed |= Self::advance_quest(
                quest,
                transition,
                &mut self.progress,
                &mut self.defeat_credit,
                &mut self.pending_completion_xp,
                &mut self.pending_transitions,
            );
        }
        changed
    }

    /// Accumulate crafted output for the current matching goal, using
    /// saturating addition, and advance at most once per quest.
    /// Returns whether progress changed and whether an objective advanced.
    fn apply_crafted(&mut self, input: FreshInput) -> (bool, bool) {
        let FreshInput::Crafted { quantity, .. } = input else {
            return (false, false);
        };
        let mut changed = false;
        let mut advanced = false;
        for quest in self.catalog.iter() {
            let Some(active) = self.progress.get(&quest.id).map(|entry| &entry.outcome) else {
                continue;
            };
            let QuestOutcome::Active(index) = *active else {
                continue;
            };
            let Some((_, goal_quantity, transition)) = quest.objectives[index].craft_transition()
            else {
                continue;
            };
            if !input.matches(&transition.when) {
                continue;
            }
            let reached = {
                let progress = self.progress.get_mut(&quest.id).expect("active quest");
                let before = progress.crafted;
                progress.crafted = progress.crafted.saturating_add(quantity);
                changed |= progress.crafted != before;
                progress.crafted >= goal_quantity
            };
            if reached {
                let did_advance = Self::advance_quest(
                    quest,
                    transition,
                    &mut self.progress,
                    &mut self.defeat_credit,
                    &mut self.pending_completion_xp,
                    &mut self.pending_transitions,
                );
                changed |= did_advance;
                advanced |= did_advance;
            }
        }
        (changed, advanced)
    }

    pub(super) fn condition_holds(
        &self,
        quest: &QuestDefinition,
        objective_index: usize,
        condition: &Condition,
    ) -> bool {
        match condition {
            Condition::Defeated { .. } => {
                self.defeat_satisfied(quest.id, &quest.objectives[objective_index].id)
            }
            _ => self.persistent(condition),
        }
    }

    pub(super) fn persistent(&self, condition: &Condition) -> bool {
        matches!(condition, Condition::Predicate(predicate) if predicate::holds(predicate, self))
    }

    // Resolve persistent conditions against a snapshot each pass so a catalog's
    // file order does not change which edge wins.
    // Returns whether any quest started, was credited, advanced, or
    // changed tracking. Tracking settles after progression, so transient
    // starts that resolve within this call are never tracked.
    pub(super) fn settle(&mut self, trigger: Option<FreshInput>) -> bool {
        let started_before: BTreeSet<QuestId> = self.progress.keys().copied().collect();
        let mut changed = false;
        loop {
            let mut starts = Vec::new();
            let mut credits = Vec::new();
            let mut advances = Vec::new();
            for quest in self.catalog.iter() {
                if quest.outpost_only && self.layout != WorldLayout::Campaign {
                    continue;
                }
                match self.progress.get(&quest.id) {
                    None if self.meets_start_prerequisites(quest)
                        && quest.starts_when.iter().any(|rule| {
                            trigger.is_some_and(|input| input.matches(rule))
                                || self.persistent(rule)
                        }) =>
                    {
                        starts.push(quest)
                    }
                    Some(progress) => {
                        let QuestOutcome::Active(index) = progress.outcome else {
                            continue;
                        };
                        for (objective_index, objective) in quest.objectives.iter().enumerate() {
                            if !progress.completed.contains(&objective_index)
                                && objective.transitions.iter().any(|transition| {
                                    transition.credit_early
                                        && self.condition_holds(
                                            quest,
                                            objective_index,
                                            &transition.when,
                                        )
                                })
                            {
                                credits.push((quest.id, objective_index));
                            }
                        }
                        if let Some(transition) = quest.objectives[index]
                            .transitions
                            .iter()
                            .find(|transition| self.condition_holds(quest, index, &transition.when))
                        {
                            advances.push((quest, transition));
                        }
                    }
                    _ => {}
                }
            }
            for (id, objective) in credits {
                self.progress
                    .get_mut(&id)
                    .expect("active quest")
                    .credit(objective);
                changed = true;
            }
            if starts.is_empty() && advances.is_empty() {
                break;
            }
            for quest in starts {
                Self::start_quest(
                    quest,
                    &mut self.progress,
                    &mut self.defeat_credit,
                    &mut self.pending_transitions,
                );
                changed = true;
            }
            for (quest, transition) in advances {
                Self::advance_quest(
                    quest,
                    transition,
                    &mut self.progress,
                    &mut self.defeat_credit,
                    &mut self.pending_completion_xp,
                    &mut self.pending_transitions,
                );
                changed = true;
            }
        }
        changed |= self.sync_tracking(&started_before);
        changed
    }

    fn start_quest(
        quest: &QuestDefinition,
        progress: &mut BTreeMap<QuestId, QuestProgress>,
        defeat_credit: &mut DefeatCredit,
        pending_transitions: &mut Vec<QuestTransition>,
    ) {
        let first = quest
            .objective_index(&quest.first_objective)
            .expect("validated first objective");
        progress.insert(
            quest.id,
            QuestProgress {
                outcome: QuestOutcome::Active(first),
                completed: Vec::new(),
                crafted: 0,
            },
        );
        Self::reset_fresh_defeat(defeat_credit, quest, first);
        queue_transition(pending_transitions, quest, QuestTransitionKind::Started);
    }

    /// The one advancement operation: credit, craft reset, destination,
    /// entry reset, completion XP and status queue all happen here.
    fn advance_quest(
        quest: &QuestDefinition,
        transition: &Transition,
        progress: &mut BTreeMap<QuestId, QuestProgress>,
        defeat_credit: &mut DefeatCredit,
        pending_completion_xp: &mut u64,
        pending_transitions: &mut Vec<QuestTransition>,
    ) -> bool {
        match &transition.to {
            Destination::Fail(reason) => {
                Self::fail_quest(quest, reason, progress, pending_transitions)
            }
            Destination::Objective(id) => {
                let Some(entry) = progress.get_mut(&quest.id) else {
                    return false;
                };
                let QuestOutcome::Active(current) = entry.outcome else {
                    return false;
                };
                if transition.credit {
                    entry.credit(current);
                }
                entry.crafted = 0;
                let index = quest
                    .objective_index(id)
                    .expect("validated transition target");
                entry.outcome = QuestOutcome::Active(index);
                Self::reset_fresh_defeat(defeat_credit, quest, index);
                true
            }
            Destination::Complete => {
                let Some(entry) = progress.get_mut(&quest.id) else {
                    return false;
                };
                let QuestOutcome::Active(current) = entry.outcome else {
                    return false;
                };
                if transition.credit {
                    entry.credit(current);
                }
                entry.crafted = 0;
                entry.outcome = QuestOutcome::Completed;
                queue_transition(pending_transitions, quest, QuestTransitionKind::Completed);
                *pending_completion_xp += u64::from(quest.completion_xp);
                true
            }
        }
    }

    /// The one failure operation: retain the reason, clear partial craft
    /// progress and queue a failure status without paying any reward.
    fn fail_quest(
        quest: &QuestDefinition,
        reason: &str,
        progress: &mut BTreeMap<QuestId, QuestProgress>,
        pending_transitions: &mut Vec<QuestTransition>,
    ) -> bool {
        let Some(entry) = progress.get_mut(&quest.id) else {
            return false;
        };
        if !matches!(entry.outcome, QuestOutcome::Active(_)) {
            return false;
        }
        entry.fail(reason);
        queue_transition(pending_transitions, quest, QuestTransitionKind::Failed);
        true
    }

    /// Record an NPC death and fail any active quests that depend on them.
    /// Returns `true` when a critical quest's thread was broken and the doom notice should fire.
    pub(crate) fn record_npc_death(&mut self, npc: NpcId, name: &str) -> bool {
        if !self.dead_npcs.insert(npc) {
            return false;
        }
        let reason = format!("{name} died.");
        let mut doom = false;
        for quest in self.catalog.iter() {
            if !quest.depends_on_npc(npc) {
                continue;
            }
            let started = self.progress.contains_key(&quest.id);
            let active = matches!(
                self.progress.get(&quest.id),
                Some(progress) if matches!(progress.outcome, QuestOutcome::Active(_))
            );
            if !started {
                if quest.critical {
                    doom = true;
                }
            } else if active {
                Self::fail_quest(
                    quest,
                    &reason,
                    &mut self.progress,
                    &mut self.pending_transitions,
                );
                if quest.critical {
                    doom = true;
                }
            }
        }
        // Settle even when no dependent quest failed: a quest waiting
        // on a death predicate advances at the death, not at the next
        // unrelated trigger.
        self.settle(None);
        // The new dead NPC can hide unstarted quests even when none failed.
        self.bump_revision();
        doom
    }

    /// Mirror the shared guard alarm into the journal.
    ///
    /// Raising the alarm fails every active quest that declares a
    /// guard-hostility policy at once, with its authored reason
    /// recorded in the journal, removes it from tracking, and pays
    /// no completion XP; completed quests and quests without the
    /// declaration are untouched, and no doom notice fires. The
    /// same call restores the flag from a checkpoint's saved world
    /// state, so a hostile checkpoint keeps declared quests
    /// unofferable and a friendly checkpoint restored in its place
    /// starts from a friendly journal. Clearing the flag restores
    /// start eligibility for untaken quests but never resurrects a
    /// failed one: rollback replaces the whole journal with the
    /// checkpoint's own.
    pub fn sync_guard_hostility(&mut self, hostile: bool) {
        if self.guard_hostile == hostile {
            return;
        }
        self.guard_hostile = hostile;
        let mut failed = false;
        if hostile {
            failed = self.fail_active_declared_quests();
        }
        if failed || !hostile {
            // Clearing the alarm restores start eligibility at once:
            // settle so any quest whose start was recorded while
            // hostile (or that simply becomes eligible now) starts
            // without waiting for an unrelated trigger. Failed
            // quests stay failed; settle never resurrects them.
            self.settle(None);
        }
        self.bump_revision();
    }

    /// Fail every active quest declaring a guard-hostility policy with
    /// its authored reason. Returns whether any quest failed.
    /// `catalog` and `progress` are separate fields, so the declared
    /// reasons borrow straight from the catalog while progress entries
    /// are failed in place.
    pub(super) fn fail_active_declared_quests(&mut self) -> bool {
        let mut failed = false;
        for quest in self.catalog.iter() {
            let Some(reason) = quest.guard_hostility.as_deref() else {
                continue;
            };
            let active = matches!(
                self.progress.get(&quest.id),
                Some(progress) if matches!(progress.outcome, QuestOutcome::Active(_))
            );
            if active {
                failed |= Self::fail_quest(
                    quest,
                    reason,
                    &mut self.progress,
                    &mut self.pending_transitions,
                );
            }
        }
        failed
    }

    /// Seed a restored journal's checkpoint hostility and deaths
    /// together, settling only once both are recorded.
    ///
    /// Seeding either alone settles: hostility first could start a
    /// quest whose dependency is already dead in the checkpoint, and
    /// deaths first could start a hostility-declaring quest from its
    /// saved acceptance fact only for the restored alarm to fail it.
    /// With both recorded before the single settle, neither hazard
    /// exists, and a hostile checkpoint still fails any declared
    /// quest the save holds active.
    pub(crate) fn seed_hostility_and_dead_npcs(
        &mut self,
        hostile: bool,
        dead: impl IntoIterator<Item = NpcId>,
    ) {
        let mut changed = false;
        self.guard_hostile = hostile;
        for npc in dead {
            changed |= self.dead_npcs.insert(npc);
        }
        if hostile {
            changed |= self.fail_active_declared_quests();
        }
        if changed {
            self.settle(None);
            self.bump_revision();
        }
    }

    /// Record NPCs that are already dead when restoring a saved session without firing doom notices.
    pub(crate) fn sync_dead_npcs(&mut self, dead: impl IntoIterator<Item = NpcId>) {
        let mut changed = false;
        for npc in dead {
            changed |= self.dead_npcs.insert(npc);
        }
        if changed {
            // As in `record_npc_death`, a newly recorded death settles
            // quests waiting on a death predicate at once.
            self.settle(None);
            self.bump_revision();
        }
    }

    /// Mirror the discovery owner's discovered Locations into the
    /// journal. Newly mirrored discoveries settle at once, so
    /// earlier discoveries advance quests on load — including
    /// quests introduced after the discovery — exactly once, with
    /// no repeated completion XP or notices for settled progress.
    /// Non-Campaign layouts record no discoveries, as before.
    pub fn sync_discovered_locations(&mut self, discovered: impl IntoIterator<Item = LocationId>) {
        if self.layout != WorldLayout::Campaign {
            return;
        }
        let mut changed = false;
        for location in discovered {
            changed |= self.discovered_locations.insert(location);
        }
        if changed {
            self.settle(None);
            self.bump_revision();
        }
    }
}
