//! Who the player is and what they have learned: the runtime section,
//! its stored form, and the checks that need only the two.
use crate::{
    content::{
        AppearanceChoices, AreaId, Areas, BackgroundId, BodyBuild, ContentId, GrowthStyle,
        MarkingStyle, Powers, Recipes, Skills, SurfaceRole,
    },
    crafting::KnownRecipes,
    experience::{DiscoveredLocations, VisitedAreas},
    food::Meal,
    order::OrderRank,
    player::{PlayerAppearance, PlayerName, SavedProgress},
    powers::KnownPowers,
    quest::SavedJournal,
    save::{checkpoint_origin, save_io::invalid_save},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub(in crate::save) struct StoredPlayer {
    pub(in crate::save) player_name: String,
    pub(in crate::save) checkpoint_bed: String,
    pub(in crate::save) background: Option<BackgroundId>,
    pub(in crate::save) appearance: WireAppearance,
    pub(in crate::save) order_rank: OrderRank,
    pub(in crate::save) journal: SavedJournal,
    pub(in crate::save) progression: SavedProgress<String>,
    pub(in crate::save) powers: KnownPowers<String>,
    pub(in crate::save) recipes: BTreeSet<String>,
    pub(in crate::save) meal: Meal,
    pub(in crate::save) discovered_locations: BTreeSet<String>,
    pub(in crate::save) visited_areas: BTreeSet<AreaId>,
}

/// The player's look under its semantic keys.
#[derive(
    Clone,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub(in crate::save) struct WireAppearance {
    pub(in crate::save) scale: f32,
    pub(in crate::save) build: String,
    pub(in crate::save) growth: Option<String>,
    pub(in crate::save) marking: Option<String>,
    pub(in crate::save) tints: BTreeMap<String, [f32; 3]>,
}

/// The player half of a checkpoint, with the membership of [`StoredPlayer`].
#[derive(Clone)]
pub(crate) struct PlayerCheckpoint {
    pub(crate) player_name: String,
    /// Stable identity of the bed this checkpoint was saved at.
    pub(crate) checkpoint_bed: ContentId,
    /// The profession chosen at creation, if the run started through it.
    pub(crate) background: Option<BackgroundId>,
    pub(crate) appearance: PlayerAppearance,
    /// Confirmed standing in The Order of The Creator.
    pub(crate) order_rank: OrderRank,
    pub(crate) journal: SavedJournal,
    pub(crate) progression: SavedProgress,
    pub(crate) powers: KnownPowers,
    pub(crate) recipes: KnownRecipes,
    pub(crate) meal: Meal,
    pub(crate) discovered_locations: DiscoveredLocations,
    pub(crate) visited_areas: VisitedAreas,
}

impl PlayerCheckpoint {
    /// The morning after sleeping at `checkpoint_bed`, with no meal active.
    /// Confirmed perk ranks are validated against the skill catalog
    /// before anything touches disk or live state.
    pub(in crate::save) fn capture(
        player_name: &PlayerName,
        checkpoint_bed: ContentId,
        background: Option<&BackgroundId>,
        appearance: &PlayerAppearance,
        order_rank: OrderRank,
        journal: SavedJournal,
        progression: SavedProgress,
        powers: &KnownPowers,
        recipes: &KnownRecipes,
        (discovered_locations, visited_areas): (&DiscoveredLocations, &VisitedAreas),
        skills: &Skills,
    ) -> Result<Self, String> {
        progression.validate_skills(skills)?;
        Ok(Self {
            player_name: player_name.0.clone(),
            checkpoint_bed,
            background: background.copied(),
            appearance: appearance.clone(),
            order_rank,
            journal,
            progression,
            powers: powers.clone(),
            recipes: recipes.clone(),
            meal: Meal::default(),
            discovered_locations: discovered_locations.clone(),
            visited_areas: visited_areas.clone(),
        })
    }

    pub(in crate::save) fn to_stored(&self) -> StoredPlayer {
        StoredPlayer {
            player_name: self.player_name.clone(),
            checkpoint_bed: self.checkpoint_bed.as_str().to_owned(),
            background: self.background,
            appearance: wire_appearance(&self.appearance),
            order_rank: self.order_rank,
            journal: self.journal.clone(),
            progression: self.progression.to_wire(),
            powers: KnownPowers {
                known: self
                    .powers
                    .known
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                active: self.powers.active.map(|id| id.as_str().to_owned()),
            },
            recipes: string_ids(&self.recipes.0),
            meal: self.meal,
            discovered_locations: string_ids(&self.discovered_locations.0),
            visited_areas: self.visited_areas.0.clone(),
        }
    }

    pub(in crate::save) fn from_stored(stored: StoredPlayer) -> io::Result<Self> {
        let StoredPlayer {
            player_name,
            checkpoint_bed,
            background,
            appearance,
            order_rank,
            journal,
            progression,
            powers,
            recipes,
            meal,
            discovered_locations,
            visited_areas,
        } = stored;
        Ok(Self {
            player_name,
            checkpoint_bed: parse_checkpoint_bed(&checkpoint_bed)?,
            background,
            appearance: parse_appearance(&appearance)?,
            order_rank,
            journal,
            progression: SavedProgress::from_wire(progression).map_err(invalid_save)?,
            powers: parse_powers(powers)?,
            recipes: KnownRecipes(parse_ids(recipes)?),
            meal,
            discovered_locations: DiscoveredLocations(parse_ids(discovered_locations)?),
            visited_areas: VisitedAreas(visited_areas),
        })
    }

    /// Structural checks that need no catalog.
    pub(in crate::save) fn is_valid(&self) -> bool {
        checkpoint_origin(self.checkpoint_bed).is_some()
            && PlayerName::valid(&self.player_name)
            && self.journal.tracked_is_valid()
            && self.progression.is_valid()
            && self.meal.is_valid()
            && self.powers.active.is_none_or(|id| self.powers.knows(id))
    }

    /// Reject Areas, perks, powers, and recipes the catalogs do not know.
    pub(in crate::save) fn check_catalog(
        &self,
        areas: &Areas,
        skills: &Skills,
        powers: &Powers,
        recipes: &Recipes,
    ) -> Result<(), String> {
        for &area in &self.visited_areas.0 {
            areas.require(area, "Saved field visited_areas")?;
        }
        self.progression.validate_skills(skills)?;
        if !self.powers.is_valid(powers) {
            return Err("Save references an unknown or unlearned power".into());
        }
        for &id in &self.recipes.0 {
            if recipes.get(id).is_none() {
                return Err(format!("Save references unknown recipe {id}"));
            }
        }
        Ok(())
    }
}

fn string_ids(ids: &BTreeSet<ContentId>) -> BTreeSet<String> {
    ids.iter().map(|id| id.as_str().to_owned()).collect()
}

fn parse_ids(ids: BTreeSet<String>) -> io::Result<BTreeSet<ContentId>> {
    ids.into_iter()
        .map(|id| ContentId::parse(&id).map_err(invalid_save))
        .collect()
}

fn wire_appearance(appearance: &PlayerAppearance) -> WireAppearance {
    let choices = appearance.profile().choices();
    WireAppearance {
        scale: choices.scale,
        build: choices.build.key().to_owned(),
        growth: choices.growth.map(|style| style.key().to_owned()),
        marking: choices.marking.map(|style| style.key().to_owned()),
        tints: choices
            .tints
            .iter()
            .map(|(role, &color)| (role.key().to_owned(), color))
            .collect(),
    }
}

fn parse_appearance(wire: &WireAppearance) -> io::Result<PlayerAppearance> {
    fn known<T>(
        parse: impl Fn(&str) -> Option<T>,
        what: &'static str,
    ) -> impl Fn(&String) -> io::Result<T> {
        move |key| parse(key).ok_or_else(|| invalid_save(format!("Unknown {what} {key}")))
    }
    PlayerAppearance::new(AppearanceChoices {
        scale: wire.scale,
        build: known(BodyBuild::from_key, "body build")(&wire.build)?,
        growth: wire
            .growth
            .as_ref()
            .map(known(GrowthStyle::from_key, "head growth"))
            .transpose()?,
        marking: wire
            .marking
            .as_ref()
            .map(known(MarkingStyle::from_key, "body marking"))
            .transpose()?,
        tints: wire
            .tints
            .iter()
            .map(|(role, &color)| Ok((known(SurfaceRole::from_key, "surface role")(role)?, color)))
            .collect::<io::Result<_>>()?,
    })
    .map_err(invalid_save)
}

fn parse_powers(powers: KnownPowers<String>) -> io::Result<KnownPowers> {
    Ok(KnownPowers {
        known: parse_ids(powers.known)?,
        active: powers
            .active
            .as_deref()
            .map(ContentId::parse)
            .transpose()
            .map_err(invalid_save)?,
    })
}

fn parse_checkpoint_bed(id: &str) -> io::Result<ContentId> {
    let bed = ContentId::parse(id).map_err(invalid_save)?;
    checkpoint_origin(bed).ok_or_else(|| invalid_save(format!("Unknown checkpoint bed {bed}")))?;
    Ok(bed)
}
