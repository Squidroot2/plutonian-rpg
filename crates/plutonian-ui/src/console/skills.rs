//! Developer editing of the player's Orbit perks through the `skill.*`
//! commands. The bypass switches are session-only developer overrides;
//! normal purchases never read them.
use super::commands::{switch, usage};
use bevy::prelude::*;
use bevy_console::{ConsoleCommandEntered, PrintConsoleLine};
use plutonian_game::{
    attributes::AttributeRanks,
    combat::Dead,
    content::Skills,
    player::{CharacterProgress, Player},
    skills::{
        SkillRanks, SkillViolation, earned_skill_points, newly_stranded, purchase_violations,
    },
};

/// Which purchase prerequisites `skill.set` skips. Reset on load and title.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkillOverrides {
    pub(super) ignore_attributes: bool,
    pub(super) ignore_paths: bool,
}

/// The part of the player a skill command may rewrite.
#[derive(Clone)]
struct Build {
    ranks: SkillRanks,
    progress: CharacterProgress,
}

impl Build {
    /// Replace the learned ranks, paying from the shared pool and refunding
    /// into it. Points the pool lacks are granted and recorded, so the
    /// account still balances at the next checkpoint. Returns that shortfall.
    fn respend(&mut self, ranks: SkillRanks) -> Result<u32, String> {
        let before = self.ranks.spent_points();
        let after = ranks.spent_points();
        let cost = after.saturating_sub(before);
        let shortfall = cost.saturating_sub(self.progress.skill_unspent);
        self.grant(shortfall)?;
        self.progress.skill_unspent = self
            .progress
            .skill_unspent
            .checked_add(before.saturating_sub(after))
            .ok_or("The skill point pool is full")?
            - cost;
        self.ranks = ranks;
        Ok(shortfall)
    }

    /// Add `amount` to the pool and to the granted total that accounts for it.
    fn grant(&mut self, amount: u32) -> Result<(), String> {
        let progress = &mut self.progress;
        let full = "The skill point pool is full";
        let granted = progress
            .granted_skill_points
            .checked_add(amount)
            .filter(|granted| {
                earned_skill_points(progress.level)
                    .checked_add(*granted)
                    .is_some()
            })
            .ok_or(full)?;
        progress.skill_unspent = progress.skill_unspent.checked_add(amount).ok_or(full)?;
        progress.granted_skill_points = granted;
        Ok(())
    }
}

fn on_off(flag: bool) -> &'static str {
    if flag { "ON" } else { "OFF" }
}

fn status(build: &Build, overrides: SkillOverrides) -> String {
    let progress = &build.progress;
    format!(
        "Skill points: {} unspent, {} spent, {} earned, {} granted\n\
         ignore_attributes {}   ignore_paths {}",
        progress.skill_unspent,
        build.ranks.spent_points(),
        earned_skill_points(progress.level),
        progress.granted_skill_points,
        on_off(overrides.ignore_attributes),
        on_off(overrides.ignore_paths),
    )
}

fn list(catalog: &Skills, build: &Build, overrides: SkillOverrides, filter: &str) -> String {
    let filter = filter.to_lowercase();
    let perks = catalog
        .ids()
        .filter_map(|id| {
            let definition = catalog.get(id)?;
            Some(format!(
                "{id}   {}   {}/{}",
                definition.name,
                build.ranks.rank(id),
                definition.max_rank()
            ))
        })
        .filter(|line| line.to_lowercase().contains(&filter))
        .collect::<Vec<_>>();
    let perks = if perks.is_empty() {
        "No matching perks".into()
    } else {
        perks.join("\n")
    };
    format!("{perks}\n{}", status(build, overrides))
}

fn shortfall_note(shortfall: u32) -> String {
    if shortfall == 0 {
        String::new()
    } else {
        format!("   Granted {shortfall} missing points")
    }
}

fn set(
    catalog: &Skills,
    build: &mut Build,
    attributes: &AttributeRanks,
    overrides: SkillOverrides,
    name: &str,
    rank: &str,
) -> Result<String, String> {
    let (id, definition) = catalog
        .ids()
        .find(|id| id.as_str() == name)
        .and_then(|id| Some((id, catalog.get(id)?)))
        .ok_or_else(|| format!("Unknown skill: {name}. Use skill.list to browse the catalog."))?;
    let max_rank = definition.max_rank();
    let rank = rank
        .parse::<u8>()
        .ok()
        .filter(|&rank| usize::from(rank) <= max_rank)
        .ok_or_else(|| format!("Expected a rank from 0 to {max_rank} for {name}"))?;
    let ranks = build.ranks.clone().with_rank(id, rank);
    let blockers = purchase_violations(catalog, &build.ranks, &ranks, attributes)
        .into_iter()
        .filter(|violation| match violation {
            SkillViolation::MissingAttribute { .. } => !overrides.ignore_attributes,
            SkillViolation::Disconnected { .. } => !overrides.ignore_paths,
            _ => true,
        })
        .map(|violation| violation.to_string())
        .collect::<Vec<_>>();
    if !blockers.is_empty() {
        return Err(format!("Cannot set {name}: {}", blockers.join("; ")));
    }
    if !overrides.ignore_paths {
        let stranded = newly_stranded(catalog, &build.ranks, &ranks)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        if !stranded.is_empty() {
            return Err(format!(
                "Cannot set {name}: that would disconnect {}. Remove those first or turn skill.ignore_paths on.",
                stranded.join(", ")
            ));
        }
    }
    let shortfall = build.respend(ranks)?;
    Ok(format!(
        "{}: rank {rank}/{max_rank}{}",
        definition.name,
        shortfall_note(shortfall)
    ))
}

/// Master every perk. Attribute minimums and paths never block this, since a
/// low-level character cannot meet the former.
fn max_all(catalog: &Skills, build: &mut Build) -> Result<String, String> {
    let mut ranks = build.ranks.clone();
    for id in catalog.ids() {
        let max_rank = catalog
            .get(id)
            .and_then(|skill| u8::try_from(skill.max_rank()).ok())
            .ok_or_else(|| format!("Skill {id} has no usable rank limit"))?;
        ranks.set_rank(id, max_rank);
    }
    let shortfall = build.respend(ranks)?;
    Ok(format!("Mastered every perk{}", shortfall_note(shortfall)))
}

/// Run one `skill.*` command against a copy of the build, so a rejected
/// command leaves the player's build exactly as it was.
fn run(
    catalog: &Skills,
    build: &mut Build,
    attributes: &AttributeRanks,
    overrides: &mut SkillOverrides,
    name: &str,
    args: &[&str],
) -> Result<String, String> {
    let mut edited = build.clone();
    let reply = match (name, args) {
        ("skill.list", [] | [_]) => list(
            catalog,
            &edited,
            *overrides,
            args.first().copied().unwrap_or_default(),
        ),
        ("skill.status", []) => status(&edited, *overrides),
        ("skill.grant", [amount]) => {
            let amount = amount
                .parse::<u32>()
                .ok()
                .filter(|&amount| amount > 0)
                .ok_or("Expected a positive whole number of points")?;
            edited.grant(amount)?;
            format!(
                "Granted {amount}   Unspent {}",
                edited.progress.skill_unspent
            )
        }
        ("skill.set", [id, rank]) => set(catalog, &mut edited, attributes, *overrides, id, rank)?,
        ("skill.max_all", []) => max_all(catalog, &mut edited)?,
        ("skill.clear", []) => {
            edited.respend(SkillRanks::default())?;
            format!("Cleared   Unspent {}", edited.progress.skill_unspent)
        }
        ("skill.ignore_attributes", args) => switch(name, &mut overrides.ignore_attributes, args),
        ("skill.ignore_paths", args) => switch(name, &mut overrides.ignore_paths, args),
        _ => usage(name),
    };
    *build = edited;
    Ok(reply)
}

pub(super) fn execute(
    event: On<ConsoleCommandEntered>,
    mut output: MessageWriter<PrintConsoleLine>,
    mut players: Query<
        (&mut SkillRanks, &mut CharacterProgress, &AttributeRanks),
        (With<Player>, Without<Dead>),
    >,
    catalog: Res<Skills>,
    mut overrides: ResMut<SkillOverrides>,
) {
    let name = event.command_name.as_str();
    if !name.starts_with("skill.") {
        return;
    }
    let Ok((mut ranks, mut progress, attributes)) = players.single_mut() else {
        output.write(PrintConsoleLine::new("No living player".into()));
        return;
    };
    let args = event.args.iter().map(String::as_str).collect::<Vec<_>>();
    let mut build = Build {
        ranks: ranks.clone(),
        progress: *progress,
    };
    let mut switches = *overrides;
    let reply = run(&catalog, &mut build, attributes, &mut switches, name, &args)
        .unwrap_or_else(|error| error);
    overrides.set_if_neq(switches);
    ranks.set_if_neq(build.ranks);
    progress.set_if_neq(build.progress);
    output.write(PrintConsoleLine::new(reply));
}
