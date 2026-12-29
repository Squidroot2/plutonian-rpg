use super::hud::{self, Watches};
use bevy::prelude::*;
use bevy_console::{ConsoleCommandEntered, ConsoleConfiguration, PrintConsoleLine, clap};
use plutonian_game::{
    attributes::{AttributeId, AttributeRanks, MAX_RANK, MIN_RANK},
    camera::{SsaoPreference, SsaoSupport},
    combat::{Dead, Health},
    content::{ItemKind, Items, NpcId},
    food::Meal,
    interaction::CorpseLoot,
    inventory::{
        Inventory, UniqueTransferError, transfer_unique_item_from_corpse_stacks,
        transfer_unique_item_from_inventory,
    },
    player::{
        MovementTuning, Player, Stamina, TuningEdit, TuningField, TuningTrial,
        WALK_STAMINA_RECOVERY_FACTOR,
    },
    quest::QuestJournal,
};

/// Every NPC who might currently hold a uniquely transferable
/// item, living (bag) or dead (corpse stacks). The player is
/// excluded so this query stays disjoint from the player query.
type Holders<'w, 's> = Query<
    'w,
    's,
    (
        &'static NpcId,
        &'static mut Inventory,
        Option<&'static mut CorpseLoot>,
        Option<&'static Dead>,
    ),
    Without<Player>,
>;
use strum::VariantArray;

const COMMANDS: &[(&str, &str)] = &[
    ("help", "[command]  Show commands or usage"),
    ("god", "[on|off]  Toggle protection from defeat"),
    (
        "attribute",
        "[name [rank]]  List, inspect or set base ranks",
    ),
    ("items", "[filter]  Browse item names and IDs"),
    ("give", "<item_id>  Add one item"),
    (
        "skill.list",
        "[filter]  Browse perks, ranks and point balances",
    ),
    ("skill.status", "Show skill points and bypass settings"),
    ("skill.grant", "<amount>  Add unspent skill points"),
    (
        "skill.set",
        "<id> <rank>  Set a perk rank; 0 removes it. Grants any missing points.",
    ),
    (
        "skill.max_all",
        "Master every perk, ignoring requirements and granting missing points",
    ),
    ("skill.clear", "Remove all perks and refund their points"),
    (
        "skill.ignore_attributes",
        "[on|off]  Let skill.set skip attribute requirements",
    ),
    (
        "skill.ignore_paths",
        "[on|off]  Let skill.set skip path connectivity",
    ),
    ("position", "Show area and coordinates"),
    ("movement", "Show trial settings"),
    ("movement.preset", "<shipped|speeds|flat|efficiency>"),
    (
        "movement.set",
        "<walk|run|sprint|drain|walk_refill|stand_refill> <value|+|->\nSpeeds in m/s, drain in stamina/s, refill in seconds. + raises recovery.",
    ),
    ("movement.gait", "<walk|run>  Set the starting gait"),
    (
        "movement.reset",
        "Restore shipped movement and start at a walk",
    ),
    ("hud.position", "[on|off]  Toggle live coordinates"),
    ("hud.movement", "[on|off]  Toggle live movement diagnostics"),
    (
        "ssao",
        "[on|off]  Toggle gameplay screen-space ambient occlusion",
    ),
];

const PRESETS: &[(&str, TuningTrial)] = &[
    ("shipped", TuningTrial::Shipped),
    ("speeds", TuningTrial::SpeedsOnly),
    ("flat", TuningTrial::FlatDrain),
    ("efficiency", TuningTrial::Efficiency),
];
const FIELDS: &[(&str, TuningField)] = &[
    ("walk", TuningField::WalkSpeed),
    ("run", TuningField::RunSpeed),
    ("sprint", TuningField::SprintSpeed),
    ("drain", TuningField::SprintDrain),
    ("walk_refill", TuningField::WalkingRecovery),
    ("stand_refill", TuningField::StandingRecovery),
];

pub(super) fn register(config: &mut ConsoleConfiguration) {
    for &(name, usage) in COMMANDS {
        config
            .commands
            .insert(name, clap::Command::new(name).about(usage));
        config
            .arg_completions
            .push(vec!["help".into(), name.into()]);
    }
    let mut suggest =
        |cmd: &str, arg: &str| config.arg_completions.push(vec![cmd.into(), arg.into()]);
    for id in AttributeId::VARIANTS {
        suggest("attribute", &id.name().to_ascii_lowercase());
    }
    for (name, _) in PRESETS {
        suggest("movement.preset", name);
    }
    for (name, _) in FIELDS {
        suggest("movement.set", name);
    }
    for gait in ["walk", "run"] {
        suggest("movement.gait", gait);
    }
    for name in [
        "god",
        "hud.position",
        "hud.movement",
        "ssao",
        "skill.ignore_attributes",
        "skill.ignore_paths",
    ] {
        for value in ["on", "off"] {
            suggest(name, value);
        }
    }
}

pub(super) fn usage(name: &str) -> String {
    COMMANDS.iter().find(|(cmd, _)| *cmd == name).map_or_else(
        || format!("Unknown command: {name}"),
        |(_, hint)| format!("{name} {hint}"),
    )
}

pub(super) fn switch(name: &str, flag: &mut bool, args: &[&str]) -> String {
    *flag = match args {
        [] => !*flag,
        ["on"] => true,
        ["off"] => false,
        _ => return usage(name),
    };
    format!("{name} {}", if *flag { "ON" } else { "OFF" })
}

pub(super) fn execute(
    event: On<ConsoleCommandEntered>,
    mut output: MessageWriter<PrintConsoleLine>,
    mut players: Query<
        (
            &mut Player,
            &Transform,
            &mut Health,
            &mut AttributeRanks,
            &mut Stamina,
            Option<&Meal>,
            &mut Inventory,
        ),
        Without<Dead>,
    >,
    items: Res<Items>,
    mut holders: Holders<'_, '_>,
    mut journal: ResMut<QuestJournal>,
    mut tuning: ResMut<MovementTuning>,
    mut watches: ResMut<Watches>,
    mut ssao: ResMut<SsaoPreference>,
    ssao_support: Res<SsaoSupport>,
) {
    // `skills::execute` owns that command family.
    if event.command_name.starts_with("skill.") {
        return;
    }
    let Ok((mut player, pose, mut health, mut ranks, mut stamina, meal, mut bag)) =
        players.single_mut()
    else {
        output.write(PrintConsoleLine::new("No living player".into()));
        return;
    };
    let previous_ranks = ranks.clone();
    let previous_tuning = *tuning;
    let name = event.command_name.as_str();
    let args = event.args.iter().map(String::as_str).collect::<Vec<_>>();
    let reply = match (name, args.as_slice()) {
        ("help", []) => COMMANDS
            .iter()
            .map(|(cmd, _)| usage(cmd))
            .collect::<Vec<_>>()
            .join("\n"),
        ("help", [cmd]) => usage(cmd),
        ("position", []) => hud::position(&player, pose),
        ("hud.position", args) => switch(name, &mut watches.position, args),
        ("hud.movement", args) => switch(name, &mut watches.movement, args),
        ("ssao", args) => {
            if !ssao_support.0 {
                "ssao unavailable (GPU lacks required storage textures)".into()
            } else {
                switch(name, &mut ssao.0, args)
            }
        }
        ("god", args) => switch(name, &mut health.god_mode, args),
        ("items", [] | [_]) => list_items(&items, args.first().copied().unwrap_or_default()),
        ("give", [item]) => grant(item, &items, &mut bag, &mut journal, &mut holders),
        ("attribute", args) => attribute(args, ranks.reborrow()),
        ("movement", []) => hud::settings(&tuning, &player),
        (cmd, args) if cmd.starts_with("movement.") => {
            movement(cmd, args, tuning.reborrow(), player.reborrow())
        }
        _ => usage(name),
    };
    if *ranks != previous_ranks || *tuning != previous_tuning {
        sync_stamina_from_tuning(&tuning, &ranks, meal, &mut stamina);
    }
    output.write(PrintConsoleLine::new(reply));
}

fn list_items(items: &Items, filter: &str) -> String {
    let filter = filter.to_lowercase();
    let matches = items
        .ids()
        .map(|id| format!("{id}   {}", items[id].name()))
        .filter(|line| line.to_lowercase().contains(&filter))
        .collect::<Vec<_>>();
    if matches.is_empty() {
        "No matching items".into()
    } else {
        matches.join("\n")
    }
}

fn grant(
    name: &str,
    items: &Items,
    bag: &mut Inventory,
    journal: &mut QuestJournal,
    holders: &mut Holders<'_, '_>,
) -> String {
    let Some(id) = items.ids().find(|id| id.as_str() == name) else {
        return format!("Unknown item: {name}. Use items to browse the catalog.");
    };
    // A uniquely transferable item is never created from nothing:
    // the grant requests the same one-time transfer from its
    // current holder (living bag or corpse stacks) that dialogue
    // and looting use, with the same checks.
    if items[id].is_unique_transferable() {
        return grant_unique(id, items, bag, journal, holders);
    }
    if !bag.add(id, 1, items) {
        return format!("Cannot add more of {}", items[id].name());
    }
    format!("{}: Added 1   In bag {}", items[id].name(), bag.count(id))
}

fn grant_unique(
    item: ItemKind,
    items: &Items,
    bag: &mut Inventory,
    journal: &mut QuestJournal,
    holders: &mut Holders<'_, '_>,
) -> String {
    let holder_id = items[item]
        .initial_holder()
        .expect("checked uniquely transferable");
    let Some((_, mut holder_bag, mut corpse_loot, dead)) =
        holders.iter_mut().find(|(npc, _, _, _)| **npc == holder_id)
    else {
        return format!(
            "{}: its holder {holder_id} is not here to take it from.",
            items[item].name()
        );
    };
    let result = if dead.is_some() {
        match corpse_loot.as_deref_mut() {
            Some(loot) => {
                transfer_unique_item_from_corpse_stacks(item, items, journal, &mut loot.stacks, bag)
            }
            None => Err(UniqueTransferError::HolderHasNoCopy),
        }
    } else {
        transfer_unique_item_from_inventory(item, items, journal, &mut holder_bag, bag)
    };
    match result {
        Ok(()) => format!(
            "{}: Added 1   In bag {}",
            items[item].name(),
            bag.count(item)
        ),
        Err(error) => format!("{}: cannot grant ({error})", items[item].name()),
    }
}

fn attribute(args: &[&str], mut ranks: Mut<'_, AttributeRanks>) -> String {
    let Some(name) = args.first() else {
        return AttributeId::VARIANTS
            .iter()
            .map(|&id| format!("{} {}", id.name(), ranks.rank(id)))
            .collect::<Vec<_>>()
            .join("\n");
    };
    let Some(&id) = AttributeId::VARIANTS
        .iter()
        .find(|id| id.name().eq_ignore_ascii_case(name))
    else {
        return format!("Unknown attribute: {name}");
    };
    match args {
        [_] => (),
        [_, value] => {
            let Some(rank) = value
                .parse::<u8>()
                .ok()
                .filter(|n| (MIN_RANK..=MAX_RANK).contains(n))
            else {
                return format!("Expected a rank from {MIN_RANK} to {MAX_RANK}");
            };
            if ranks.rank(id) != rank {
                *ranks = ranks.clone().with_rank(id, rank);
            }
        }
        _ => return usage("attribute"),
    }
    format!("{} {}", id.name(), ranks.rank(id))
}

fn movement(
    name: &str,
    args: &[&str],
    mut tuning: Mut<'_, MovementTuning>,
    mut player: Mut<'_, Player>,
) -> String {
    match (name, args) {
        ("movement.preset", [preset]) => {
            let Some((_, trial)) = PRESETS.iter().find(|(key, _)| key == preset) else {
                return usage(name);
            };
            *tuning = MovementTuning::from_candidate(
                trial.candidate().expect("named presets have candidates"),
            );
        }
        ("movement.set", [setting, value]) => {
            let Some((_, field)) = FIELDS.iter().find(|(key, _)| key == setting) else {
                return usage(name);
            };
            let edit = match *value {
                "+" => TuningEdit::Increase,
                "-" => TuningEdit::Decrease,
                text => match text.parse() {
                    Ok(number) => TuningEdit::Set(number),
                    Err(_) => return usage(name),
                },
            };
            let mut candidate = *tuning;
            if let Err(error) = candidate.edit(*field, edit) {
                return error;
            }
            tuning.set_if_neq(candidate);
        }
        ("movement.gait", ["walk" | "run"]) => player.run_enabled = args[0] == "run",
        ("movement.reset", []) => {
            tuning.reset();
            player.run_enabled = false;
        }
        _ => return usage(name),
    }
    hud::settings(&tuning, &player)
}

/// Push the chosen trial onto the live stamina pool, or restore the
/// shipped derivation (meal bonus included) when no trial is active.
/// `Pool::set_maximum` semantics preserve the current balance up to
/// the new cap, so switching trials never refills the bar for free.
fn sync_stamina_from_tuning(
    tuning: &MovementTuning,
    ranks: &AttributeRanks,
    meal: Option<&Meal>,
    stamina: &mut Stamina,
) {
    if tuning.is_active() {
        tuning.apply_stamina(ranks, stamina);
        return;
    }
    let effects = ranks.effects().with_meal(meal.copied().unwrap_or_default());
    let walking = effects.stamina_per_second * f64::from(WALK_STAMINA_RECOVERY_FACTOR);
    if stamina.tuning_full() != (effects.stamina, effects.stamina_per_second, walking) {
        stamina.set_tuning_with_walking(effects.stamina, effects.stamina_per_second, walking);
    }
}
