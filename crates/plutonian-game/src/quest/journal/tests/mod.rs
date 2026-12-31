//! Journal behavior tests, grouped by behavior.

use super::persistence::SavedOutcome;
use super::*;
use crate::quest::test_support::{
    FOOTING_STEPS, advance_footing, journal_accepting_footing, quest_with_dependency,
};
use crate::quest::{predicate::holds, *};
use crate::{
    content::{ContentId, ItemKind, NpcId},
    world::WorldLayout,
};
use common::*;
use plutonian_content::{Condition, Destination, Transition};
use plutonian_content::{
    ModularCatalog, Objective, SourcePath,
    test_support::{defeat_fixture_quest, graph_objective, graph_quest, graph_transition},
};
use std::collections::BTreeSet;

mod common;
mod crossing;
mod deaths;
mod defeats;
mod drill;
mod notifications;
mod progression;
mod settlement;
mod snapshots;
mod story;
mod tracking;
mod transitions;
