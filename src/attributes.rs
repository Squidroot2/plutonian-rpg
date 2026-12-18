//! Actor attribute ranks and the gameplay capabilities derived from them.
use crate::{
    GameState,
    combat::{CombatSystems, Dead, Defense, Health, HealthRecovery, Uumma},
    experience::{Experience, ExperienceUpdates},
    food::Meal,
    inventory::HECTOGRAMS_PER_KILOGRAM,
    player::{CharacterProgress, MovementTuning, Player, Stamina},
    ui::{
        format_weight_kg,
        menu_ui::{MenuTab, PlayerMenu},
    },
};
use az::CheckedAs;
use bevy::{ecs::query::QueryData, picking::hover::PickingInteraction, prelude::*};
use strum::VariantArray;

#[cfg(test)]
use crate::level::Level;

pub(crate) const DEFAULT_RANK: u8 = 10;
pub(crate) const MAX_RANK: u8 = 100;
const WEAPON_SPEED_PER_AGILITY_RANK: f32 = 0.01;

#[derive(Clone, Copy, Debug, Eq, PartialEq, VariantArray)]
pub(crate) enum AttributeId {
    Vitality,
    Endurance,
    Agility,
    Strength,
    Marksmanship,
    Focus,
    Charm,
}

impl From<AttributeId> for usize {
    fn from(id: AttributeId) -> Self {
        match id {
            AttributeId::Vitality => 0,
            AttributeId::Endurance => 1,
            AttributeId::Agility => 2,
            AttributeId::Strength => 3,
            AttributeId::Marksmanship => 4,
            AttributeId::Focus => 5,
            AttributeId::Charm => 6,
        }
    }
}

impl AttributeId {
    /// Return the stable lowercase key used to save and restore this rank.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Vitality => "vitality",
            Self::Endurance => "endurance",
            Self::Agility => "agility",
            Self::Strength => "strength",
            Self::Marksmanship => "marksmanship",
            Self::Focus => "focus",
            Self::Charm => "charm",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Vitality => "Vitality",
            Self::Endurance => "Endurance",
            Self::Agility => "Agility",
            Self::Strength => "Strength",
            Self::Marksmanship => "Marksmanship",
            Self::Focus => "Focus",
            Self::Charm => "Charm",
        }
    }
}

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct AttributeRanks([u8; AttributeId::VARIANTS.len()]);

impl Default for AttributeRanks {
    fn default() -> Self {
        Self([DEFAULT_RANK; AttributeId::VARIANTS.len()])
    }
}

impl AttributeRanks {
    /// Agility-derived playback rate; action durations are divided by this
    /// value. It scales melee strikes, ranged reloads and post-fire recovery,
    /// shield raise and lowering, guard actions, and power casts.
    pub(crate) fn weapon_speed(&self) -> f32 {
        1.0 + (f32::from(self.rank(AttributeId::Agility)) - f32::from(DEFAULT_RANK))
            * WEAPON_SPEED_PER_AGILITY_RANK
    }
    pub(crate) fn from_array(ranks: [u8; AttributeId::VARIANTS.len()]) -> Self {
        Self(ranks)
    }

    pub(crate) fn rank(&self, id: AttributeId) -> u8 {
        self.0[usize::from(id)]
    }

    pub(crate) fn with_rank(mut self, id: AttributeId, rank: u8) -> Self {
        assert!(
            (1..=MAX_RANK).contains(&rank),
            "starting rank must be valid"
        );
        self.0[usize::from(id)] = rank;
        self
    }

    /// Shared actor components without the Focus pool; NPCs and guards use
    /// these while the player alone also takes `focus_components`.
    pub(crate) fn actor_components(self) -> impl Bundle {
        let effects = self.effects();
        self.actor_components_with_effects(&effects)
    }

    pub(crate) fn actor_components_with_effects(
        self,
        effects: &AttributeEffects,
    ) -> impl Bundle + use<> {
        (
            self,
            Health::new(effects.health),
            Defense::default(),
            HealthRecovery::character(effects.health_per_second),
            Stamina::new(effects.stamina, effects.stamina_per_second),
            effects.costs,
            effects.carry,
            effects.melee,
            effects.ranged,
            effects.block_cost,
            effects.price,
        )
    }

    pub(crate) fn effects(&self) -> AttributeEffects {
        AttributeEffects::from(self)
    }
}

#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub(crate) struct MovementCosts {
    pub(crate) jump: f32,
    pub(crate) dodge: f32,
}

const BASE_JUMP_MOVEMENT_COST: f32 = 20.0;
const BASE_DODGE_MOVEMENT_COST: f32 = 25.0;
const AGILITY_CURVE_RANK_OFFSET: u8 = 5;

impl Default for MovementCosts {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl MovementCosts {
    fn for_rank(rank: u8) -> Self {
        // Shift all ranks together to make the curve less steep at low ranks.
        let rank_offset = f64::from(AGILITY_CURVE_RANK_OFFSET);
        let maximum_rank_with_offset = f64::from(MAX_RANK) + rank_offset;
        let baseline_rank_with_offset = f64::from(DEFAULT_RANK) + rank_offset;
        let rank_with_offset = f64::from(rank) + rank_offset;

        // The logarithm makes each additional rank save less stamina than the last.
        // At maximum rank the ratio is 1, so its logarithm is zero.
        let rank_weight = (maximum_rank_with_offset / rank_with_offset).ln();
        let baseline_weight = (maximum_rank_with_offset / baseline_rank_with_offset).ln();

        // Normalize the curve so the default rank pays exactly the base costs.
        let scale = (rank_weight / baseline_weight)
            .checked_as::<f32>()
            .expect("Scale will always fit within bounds of f32");
        Self {
            jump: BASE_JUMP_MOVEMENT_COST * scale,
            dodge: BASE_DODGE_MOVEMENT_COST * scale,
        }
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct CarryLimits {
    pub(crate) capacity_hg: u64,
    movement_limit_hg: u64,
}

impl Default for CarryLimits {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

const BASE_CARRY_CAPACITY_HG: u64 = 500;

impl CarryLimits {
    pub(crate) fn within_capacity(self, weight_hg: u64) -> bool {
        weight_hg <= self.capacity_hg
    }

    pub(crate) fn allows_movement(self, weight_hg: u64) -> bool {
        weight_hg <= self.movement_limit_hg
    }

    pub(crate) fn ground_speed(self, weight_hg: u64, desired: f32) -> f32 {
        if !self.allows_movement(weight_hg) {
            0.0
        } else if !self.within_capacity(weight_hg) {
            desired.min(crate::player::Pace::Walk.speed())
        } else {
            desired
        }
    }

    fn for_rank(rank: u8) -> Self {
        let capacity_hg = BASE_CARRY_CAPACITY_HG + u64::from(rank) * HECTOGRAMS_PER_KILOGRAM;
        let movement_limit_hg = capacity_hg * 6 / 5;
        Self {
            capacity_hg,
            // The walk-only limit rounds down to a whole kilogram.
            movement_limit_hg: movement_limit_hg - movement_limit_hg % HECTOGRAMS_PER_KILOGRAM,
        }
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MeleeDamageMultiplier(DamageSkillMultiplier);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct DamageSkillMultiplier(u16);

impl DamageSkillMultiplier {
    const BASE_PERCENTS: u16 = 90;

    fn for_rank(rank: u8) -> Self {
        Self(Self::BASE_PERCENTS + u16::from(rank))
    }

    fn percent(self) -> u16 {
        self.0
    }

    fn scale(self, damage: u16) -> u16 {
        let scaled = (u32::from(damage) * u32::from(self.0) + 50) / 100;
        u16::try_from(scaled.min(u32::from(u16::MAX)))
            .expect("scaled damage is clamped to u16::MAX")
    }
}

impl Default for MeleeDamageMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl MeleeDamageMultiplier {
    fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    pub(crate) fn scale(self, damage: u16) -> u16 {
        self.0.scale(damage)
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct PowerStrengthMultiplier(DamageSkillMultiplier);

impl Default for PowerStrengthMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl PowerStrengthMultiplier {
    fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    fn percent(self) -> u16 {
        self.0.percent()
    }

    pub(crate) fn scale(self, damage: u16) -> u16 {
        self.0.scale(damage)
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct RangedDamageMultiplier(DamageSkillMultiplier);

impl Default for RangedDamageMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl RangedDamageMultiplier {
    fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    pub(crate) fn scale(self, damage: u16) -> u16 {
        self.0.scale(damage)
    }
}

const BLOCK_STAMINA_PER_DAMAGE: f64 = 0.5;

/// Strength-derived stamina cost multiplier for blocked hits:
/// `cost = incoming_damage * 0.5 * 100 / (90 + rank)`.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct BlockCostMultiplier(DamageSkillMultiplier);

impl Default for BlockCostMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl BlockCostMultiplier {
    pub(crate) fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    pub(crate) fn cost(self, incoming_damage: u16) -> f64 {
        f64::from(incoming_damage)
            * BLOCK_STAMINA_PER_DAMAGE
            * (100.0 / f64::from(self.0.percent()))
    }
}

/// Charm-derived price multiplier for trading: `(90 + rank)%`.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct PriceMultiplier(DamageSkillMultiplier);

impl Default for PriceMultiplier {
    fn default() -> Self {
        Self::for_rank(DEFAULT_RANK)
    }
}

impl PriceMultiplier {
    pub(crate) fn for_rank(rank: u8) -> Self {
        Self(DamageSkillMultiplier::for_rank(rank))
    }

    pub(crate) fn percent(self) -> u16 {
        self.0.percent()
    }
}

pub(crate) const RESOURCE_MAXIMUM_BASE: u16 = 60;
pub(crate) const RESOURCE_MAXIMUM_PER_RANK: u16 = 4;
const HEALTH_RECOVERY_RATE: f64 = 0.10;
pub(crate) const STAMINA_RECOVERY_RATE: f64 = 0.25;
const UUMMA_RECOVERY_RATE: f64 = 0.05;

pub(crate) struct AttributeEffects {
    pub(crate) health: f64,
    pub(crate) health_per_second: f64,
    pub(crate) stamina: f64,
    pub(crate) stamina_per_second: f64,
    pub(crate) uumma: f64,
    pub(crate) uumma_per_second: f64,
    costs: MovementCosts,
    carry: CarryLimits,
    melee: MeleeDamageMultiplier,
    ranged: RangedDamageMultiplier,
    power: PowerStrengthMultiplier,
    block_cost: BlockCostMultiplier,
    price: PriceMultiplier,
    weapon_speed: f32,
}

impl From<&AttributeRanks> for AttributeEffects {
    fn from(ranks: &AttributeRanks) -> Self {
        let maximum = |id| {
            f64::from(RESOURCE_MAXIMUM_BASE + RESOURCE_MAXIMUM_PER_RANK * u16::from(ranks.rank(id)))
        };
        let health = maximum(AttributeId::Vitality);
        let stamina = maximum(AttributeId::Endurance);
        let uumma = maximum(AttributeId::Focus);
        Self {
            health,
            health_per_second: health * HEALTH_RECOVERY_RATE,
            stamina,
            stamina_per_second: stamina * STAMINA_RECOVERY_RATE,
            uumma,
            uumma_per_second: uumma * UUMMA_RECOVERY_RATE,
            costs: MovementCosts::for_rank(ranks.rank(AttributeId::Agility)),
            carry: CarryLimits::for_rank(ranks.rank(AttributeId::Endurance)),
            melee: MeleeDamageMultiplier::for_rank(ranks.rank(AttributeId::Strength)),
            ranged: RangedDamageMultiplier::for_rank(ranks.rank(AttributeId::Marksmanship)),
            power: PowerStrengthMultiplier::for_rank(ranks.rank(AttributeId::Focus)),
            block_cost: BlockCostMultiplier::for_rank(ranks.rank(AttributeId::Strength)),
            price: PriceMultiplier::for_rank(ranks.rank(AttributeId::Charm)),
            weapon_speed: ranks.weapon_speed(),
        }
    }
}

impl AttributeEffects {
    pub(crate) fn with_meal(mut self, meal: Meal) -> Self {
        let effects = meal.effects();
        if let Some(bonus) = effects.health {
            bonus.apply(&mut self.health, &mut self.health_per_second);
        }
        if let Some(bonus) = effects.stamina {
            bonus.apply(&mut self.stamina, &mut self.stamina_per_second);
        }
        if let Some(bonus) = effects.uumma {
            bonus.apply(&mut self.uumma, &mut self.uumma_per_second);
        }
        self
    }

    /// The player's Focus pool components: Uumma and power-strength scaling.
    pub(crate) fn focus_components(&self) -> (Uumma, PowerStrengthMultiplier) {
        (Uumma::new(self.uumma, self.uumma_per_second), self.power)
    }

    pub(crate) fn melee_multiplier(&self) -> MeleeDamageMultiplier {
        self.melee
    }

    pub(crate) fn ranged_multiplier(&self) -> RangedDamageMultiplier {
        self.ranged
    }

    pub(crate) fn movement_costs(&self) -> MovementCosts {
        self.costs
    }

    fn describe(&self, id: AttributeId) -> String {
        match id {
            AttributeId::Vitality => {
                format!("{} HP, {:.1} HP/s", self.health, self.health_per_second)
            }
            AttributeId::Endurance => format!(
                "{:.0} stamina, {:.0} stamina/s, {} kg capacity",
                self.stamina,
                self.stamina_per_second,
                format_weight_kg(self.carry.capacity_hg)
            ),
            AttributeId::Agility => format!(
                "{:.2} jump, {:.2} dodge stamina, {:.0}% weapon speed",
                self.costs.jump,
                self.costs.dodge,
                self.weapon_speed * 100.0
            ),
            AttributeId::Strength => format!("{}% melee damage", self.melee.0.percent()),
            AttributeId::Marksmanship => format!("{}% ranged damage", self.ranged.0.percent()),
            AttributeId::Focus => format!(
                "{} Uumma, {:.1} Uumma/s, {}% power strength",
                self.uumma,
                self.uumma_per_second,
                self.power.percent()
            ),
            AttributeId::Charm => format!("{}% price multiplier", self.price.percent()),
        }
    }
}

#[derive(Message)]
struct SpendAttribute {
    player: Entity,
    id: AttributeId,
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct AttributeUpdates;

pub(crate) struct AttributesPlugin;

impl Plugin for AttributesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<SpendAttribute>()
            .add_systems(
                Update,
                (
                    apply_spends,
                    sync_capabilities,
                    sync_player_tuning,
                    sync_focus,
                )
                    .chain()
                    .in_set(AttributeUpdates)
                    .before(CombatSystems::Detect)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                (tick_spend_flash, refresh_character, style_spend_buttons)
                    .chain()
                    .after(AttributeUpdates)
                    .after(ExperienceUpdates),
            );
    }
}

fn apply_spends(
    mut players: Query<
        (Entity, &mut AttributeRanks, &mut CharacterProgress),
        (With<Player>, Without<Dead>),
    >,
    mut spends: MessageReader<SpendAttribute>,
    menu: Res<PlayerMenu>,
    buttons: Query<(Entity, &SpendButton)>,
    mut commands: Commands,
) {
    let Ok((player, mut ranks, mut progress)) = players.single_mut() else {
        spends.clear();
        return;
    };
    if !menu.accepts(MenuTab::Character) {
        spends.clear();
        return;
    }
    for spend in spends.read().filter(|spend| spend.player == player) {
        let rank = ranks.rank(spend.id);
        if progress.unspent > 0 && rank < MAX_RANK {
            ranks.0[usize::from(spend.id)] = rank + 1;
            progress.unspent -= 1;
            for (entity, button) in &buttons {
                if button.0 == spend.id {
                    commands.entity(entity).insert(SpendFlash::new());
                }
            }
        }
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
pub(crate) struct DerivedPools {
    pub(crate) health: &'static mut Health,
    recovery: &'static mut HealthRecovery,
    stamina: &'static mut Stamina,
    uumma: Option<&'static mut Uumma>,
}

impl DerivedPoolsItem<'_, '_> {
    pub(crate) fn apply(&mut self, effects: &AttributeEffects) {
        if self.health.maximum() != effects.health {
            self.health.set_maximum(effects.health);
        }
        if self.recovery.rate() != effects.health_per_second {
            self.recovery.set_rate(effects.health_per_second);
        }
        if self.stamina.tuning() != (effects.stamina, effects.stamina_per_second) {
            self.stamina
                .set_tuning(effects.stamina, effects.stamina_per_second);
        }
        if let Some(pool) = &mut self.uumma
            && pool.tuning() != (effects.uumma, effects.uumma_per_second)
        {
            pool.set_maximum(effects.uumma);
            pool.set_rate(effects.uumma_per_second);
        }
    }
}

fn sync_capabilities(
    mut actors: Query<
        (
            &AttributeRanks,
            Option<&Meal>,
            DerivedPools,
            &mut MovementCosts,
            &mut CarryLimits,
            &mut MeleeDamageMultiplier,
            &mut RangedDamageMultiplier,
            &mut BlockCostMultiplier,
            &mut PriceMultiplier,
        ),
        Or<(Changed<AttributeRanks>, Changed<Meal>)>,
    >,
) {
    for (
        ranks,
        meal,
        mut pools,
        mut costs,
        mut carry,
        mut melee,
        mut ranged,
        mut block_cost,
        mut price,
    ) in &mut actors
    {
        let effect = ranks.effects().with_meal(meal.copied().unwrap_or_default());
        pools.apply(&effect);
        costs.set_if_neq(effect.costs);
        carry.set_if_neq(effect.carry);
        melee.set_if_neq(effect.melee);
        ranged.set_if_neq(effect.ranged);
        block_cost.set_if_neq(effect.block_cost);
        price.set_if_neq(effect.price);
    }
}

/// Reapply an active developer movement trial after the shipped
/// derivation above, for the player alone. Endurance rank edits while a
/// trial is live resize the trial pool instead of snapping back to the
/// shipped pool for a tick; shipped tuning leaves the derivation intact.
fn sync_player_tuning(
    tuning: Option<Res<MovementTuning>>,
    mut players: Query<(&AttributeRanks, &mut Stamina), (With<Player>, Without<Dead>)>,
) {
    let Some(tuning) = tuning else {
        return;
    };
    if !tuning.is_active() {
        return;
    }
    for (ranks, mut stamina) in &mut players {
        tuning.apply_stamina(ranks, &mut stamina);
    }
}

fn sync_focus(
    mut players: Query<
        (&AttributeRanks, &mut PowerStrengthMultiplier),
        (With<Player>, Changed<AttributeRanks>),
    >,
) {
    for (ranks, mut power) in &mut players {
        power.set_if_neq(PowerStrengthMultiplier::for_rank(
            ranks.rank(AttributeId::Focus),
        ));
    }
}

const ATTRIBUTE_NAME_WIDTH_PX: f32 = 128.0;
const ATTRIBUTE_RANK_WIDTH_PX: f32 = 40.0;
const SPEND_BUTTON_MIN_SIZE_PX: f32 = 34.0;
const SPEND_FLASH_DURATION_SECS: f32 = 0.22;

const TABLE_BORDER_COLOR: Color = Color::srgba(0.50, 0.65, 0.78, 0.20);

const SPEND_HOVER_BG: Color = Color::srgb(0.16, 0.36, 0.43);
const SPEND_PRESSED_BG: Color = Color::srgb(0.22, 0.48, 0.56);
const SPEND_FLASH_BG: Color = Color::srgb(0.55, 0.46, 0.18);
const SPEND_FLASH_BORDER: Color = Color::srgb(1.0, 0.88, 0.45);
const SPEND_DISABLED_BORDER: Color = Color::srgba(0.35, 0.42, 0.48, 0.28);
const SPEND_ENABLED_TEXT: Color = Color::WHITE;
const SPEND_DISABLED_TEXT: Color = Color::srgba(0.55, 0.60, 0.65, 0.45);
const RANK_FLASH_TEXT: Color = Color::srgb(1.0, 0.88, 0.45);
/// Matches the `text_style` color in `ui.rs` so the ranks sit at the same
/// tone as the attribute names.
const RANK_TEXT: Color = Color::srgb(0.78, 0.90, 0.94);

#[derive(Component)]
enum CharacterText {
    Name,
    Progress,
    Background,
    AttributeName(AttributeId),
    AttributeRank(AttributeId),
}

#[derive(Component)]
struct SpendButton(AttributeId);

#[derive(Component)]
struct SpendButtonLabel;

#[derive(Component)]
struct SpendFlash(Timer);

impl SpendFlash {
    fn new() -> Self {
        Self(Timer::from_seconds(
            SPEND_FLASH_DURATION_SECS,
            TimerMode::Once,
        ))
    }
}

#[derive(Component)]
struct AttributeDetails(AttributeId);

pub(crate) fn spawn_character(page: &mut ChildSpawnerCommands) {
    use crate::{
        ui::menu_ui,
        ui::{mono_text_style, text_style},
    };

    page.spawn(menu_ui::scroll_pane(MenuTab::Character, percent(100)))
        .with_children(|pane| {
            pane.spawn((CharacterText::Name, Text::default(), text_style(18.0)));
            pane.spawn((CharacterText::Progress, Text::default(), text_style(18.0)));
            pane.spawn((CharacterText::Background, Text::default(), text_style(18.0)));
            pane.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    width: percent(100),
                    margin: UiRect::top(px(8)),
                    border: UiRect::all(px(1)),
                    ..default()
                },
                BorderColor::all(TABLE_BORDER_COLOR),
            ))
            .with_children(|table| {
                for (index, id) in AttributeId::VARIANTS.iter().enumerate() {
                    let bottom_border = if index + 1 < AttributeId::VARIANTS.len() {
                        UiRect::bottom(px(1))
                    } else {
                        UiRect::ZERO
                    };
                    table
                        .spawn((
                            Node {
                                width: percent(100),
                                align_items: AlignItems::Center,
                                column_gap: px(16),
                                padding: UiRect::axes(px(10), px(6)),
                                border: bottom_border,
                                ..default()
                            },
                            BorderColor::all(TABLE_BORDER_COLOR),
                        ))
                        .with_children(|row| {
                            row.spawn((
                                CharacterText::AttributeName(*id),
                                Text::new(id.name()),
                                text_style(15.0),
                                Node {
                                    width: px(ATTRIBUTE_NAME_WIDTH_PX),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                            ))
                            .observe(show_attribute_details)
                            .observe(hide_attribute_details);
                            row.spawn((
                                CharacterText::AttributeRank(*id),
                                Text::default(),
                                mono_text_style(15.0),
                                TextLayout::justify(Justify::Right),
                                Node {
                                    width: px(ATTRIBUTE_RANK_WIDTH_PX),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                            ))
                            .observe(show_attribute_details)
                            .observe(hide_attribute_details);
                            row.spawn((
                                AttributeDetails(*id),
                                Text::new(""),
                                text_style(13.0),
                                Node {
                                    flex_grow: 1.0,
                                    min_width: px(0),
                                    ..default()
                                },
                                Visibility::Hidden,
                                Pickable::IGNORE,
                            ));
                            row.spawn((
                                SpendButton(*id),
                                Node {
                                    min_width: px(SPEND_BUTTON_MIN_SIZE_PX),
                                    min_height: px(SPEND_BUTTON_MIN_SIZE_PX),
                                    padding: UiRect::axes(px(10), px(4)),
                                    border: UiRect::all(px(1)),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                bevy::ui::FocusPolicy::Pass,
                                BackgroundColor(menu_ui::DISABLED),
                                BorderColor::all(SPEND_DISABLED_BORDER),
                            ))
                            .with_child((
                                SpendButtonLabel,
                                Text::new("+"),
                                text_style(20.0),
                                Pickable::IGNORE,
                            ))
                            .observe(spend_click)
                            .observe(show_rank_up_details)
                            .observe(hide_rank_up_details);
                        });
                }
            });
        });
}

fn show_attribute_details(
    over: On<PointerOver>,
    labels: Query<&CharacterText>,
    ranks: Single<&AttributeRanks, With<Player>>,
    mut details: Query<(&AttributeDetails, &mut Text, &mut Visibility)>,
) {
    let Ok(CharacterText::AttributeName(id) | CharacterText::AttributeRank(id)) =
        labels.get(over.entity)
    else {
        return;
    };
    for (detail, mut text, mut visibility) in &mut details {
        if detail.0 == *id {
            text.0 = ranks.effects().describe(*id);
            *visibility = Visibility::Visible;
        }
    }
}

fn hide_attribute_details(
    out: On<PointerOut>,
    labels: Query<&CharacterText>,
    mut details: Query<(&AttributeDetails, &mut Visibility)>,
) {
    let Ok(CharacterText::AttributeName(id) | CharacterText::AttributeRank(id)) =
        labels.get(out.entity)
    else {
        return;
    };
    for (detail, mut visibility) in &mut details {
        if detail.0 == *id {
            *visibility = Visibility::Hidden;
        }
    }
}

fn show_rank_up_details(
    over: On<PointerOver>,
    buttons: Query<&SpendButton>,
    ranks: Single<&AttributeRanks, With<Player>>,
    progress: Single<&CharacterProgress, With<Player>>,
    mut details: Query<(&AttributeDetails, &mut Text, &mut Visibility)>,
) {
    let Ok(button) = buttons.get(over.entity) else {
        return;
    };
    let id = button.0;
    for (detail, mut text, mut visibility) in &mut details {
        if detail.0 == id {
            let rank = ranks.rank(id);
            let enabled = progress.unspent > 0 && rank < MAX_RANK;
            let value = if enabled {
                let mut next = (*ranks).clone();
                next.0[usize::from(id)] += 1;
                format!("Next rank: {}", next.effects().describe(id))
            } else if rank >= MAX_RANK {
                "Maximum rank".to_string()
            } else {
                "No unspent attribute points".to_string()
            };
            text.0 = value;
            *visibility = Visibility::Visible;
        }
    }
}

fn hide_rank_up_details(
    out: On<PointerOut>,
    buttons: Query<&SpendButton>,
    mut details: Query<(&AttributeDetails, &mut Visibility)>,
) {
    let Ok(button) = buttons.get(out.entity) else {
        return;
    };
    for (detail, mut visibility) in &mut details {
        if detail.0 == button.0 {
            *visibility = Visibility::Hidden;
        }
    }
}

fn spend_click(
    click: On<PointerClick>,
    buttons: Query<&SpendButton>,
    player: Single<Entity, (With<Player>, Without<Dead>)>,
    menu: Res<PlayerMenu>,
    mut spends: MessageWriter<SpendAttribute>,
) {
    if click.button == PointerButton::Primary
        && menu.accepts(MenuTab::Character)
        && let Ok(button) = buttons.get(click.entity)
    {
        spends.write(SpendAttribute {
            player: *player,
            id: button.0,
        });
    }
}

fn tick_spend_flash(
    time: Res<Time>,
    mut commands: Commands,
    mut flashes: Query<(Entity, &mut SpendFlash)>,
) {
    for (entity, mut flash) in &mut flashes {
        flash.0.tick(time.delta());
        if flash.0.is_finished() {
            commands.entity(entity).remove::<SpendFlash>();
        }
    }
}

fn refresh_character(
    menu: Res<PlayerMenu>,
    players: Query<
        (
            Ref<AttributeRanks>,
            Ref<CharacterProgress>,
            Ref<Experience>,
            &crate::player::PlayerName,
            Option<&crate::content::BackgroundId>,
        ),
        (With<Player>, Without<Dead>),
    >,
    backgrounds: Option<Res<crate::content::Backgrounds>>,
    mut texts: Query<(&CharacterText, &mut Text)>,
) {
    let Ok((ranks, progress, xp, name, background)) = players.single() else {
        return;
    };
    if !menu.is_on(MenuTab::Character)
        || !(menu.is_changed() || ranks.is_changed() || progress.is_changed() || xp.is_changed())
    {
        return;
    }
    for (label, mut text) in &mut texts {
        let value = match *label {
            CharacterText::Name => name.0.clone(),
            CharacterText::Progress => {
                let experience = Experience::required(progress.level).map_or_else(
                    || "Max level".into(),
                    |required| format!("{} / {required} XP", xp.0),
                );
                format!(
                    "Level {} | {experience} | {} unspent points",
                    progress.level.get(),
                    progress.unspent
                )
            }
            CharacterText::Background => {
                let profession = background
                    .copied()
                    .map(|id| {
                        backgrounds
                            .as_deref()
                            .map(|catalog| catalog.name(id))
                            .unwrap_or(id.key())
                    })
                    .unwrap_or("—");
                format!("Profession: {profession}")
            }
            CharacterText::AttributeName(id) => id.name().to_string(),
            CharacterText::AttributeRank(id) => ranks.rank(id).to_string(),
        };
        text.set_if_neq(Text::new(value));
    }
}

fn style_spend_buttons(
    menu: Res<PlayerMenu>,
    players: Query<(&AttributeRanks, &CharacterProgress), (With<Player>, Without<Dead>)>,
    mut buttons: Query<(
        &SpendButton,
        Option<&PickingInteraction>,
        Option<&SpendFlash>,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut label_texts: Query<&mut TextColor, With<SpendButtonLabel>>,
    mut rank_texts: Query<(&CharacterText, &mut TextColor), Without<SpendButtonLabel>>,
) {
    use crate::ui::menu_ui::{DISABLED, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, SELECTED};

    if !menu.is_on(MenuTab::Character) {
        return;
    }
    let Ok((ranks, progress)) = players.single() else {
        return;
    };
    let mut flashing_ranks = [false; AttributeId::VARIANTS.len()];
    for (button, interaction, flash, mut bg_color, mut border_color, children) in &mut buttons {
        let enabled = progress.unspent > 0 && ranks.rank(button.0) < MAX_RANK;
        let flashing = flash.is_some_and(|f| !f.0.is_finished());
        if flashing {
            flashing_ranks[usize::from(button.0)] = true;
        }
        let (bg, border, label_color) = if flashing {
            (SPEND_FLASH_BG, SPEND_FLASH_BORDER, SPEND_ENABLED_TEXT)
        } else if !enabled {
            (DISABLED, SPEND_DISABLED_BORDER, SPEND_DISABLED_TEXT)
        } else {
            match interaction.copied().unwrap_or(PickingInteraction::None) {
                PickingInteraction::Pressed => {
                    (SPEND_PRESSED_BG, MENU_SELECTED_BORDER, SPEND_ENABLED_TEXT)
                }
                PickingInteraction::Hovered => {
                    (SPEND_HOVER_BG, MENU_SELECTED_BORDER, SPEND_ENABLED_TEXT)
                }
                PickingInteraction::None => (SELECTED, MENU_IDLE_BORDER, SPEND_ENABLED_TEXT),
            }
        };
        bg_color.set_if_neq(BackgroundColor(bg));
        border_color.set_if_neq(BorderColor::all(border));
        for child in children {
            if let Ok(mut color) = label_texts.get_mut(*child) {
                color.set_if_neq(TextColor(label_color));
            }
        }
    }
    for (label, mut color) in &mut rank_texts {
        if let CharacterText::AttributeRank(id) = *label {
            let target = if flashing_ranks[usize::from(id)] {
                RANK_FLASH_TEXT
            } else {
                RANK_TEXT
            };
            color.set_if_neq(TextColor(target));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{content::BackgroundId, interaction::pointer_click};
    use bevy::state::app::StatesPlugin;

    /// The Character tab shows the saved profession from the backgrounds catalog.
    #[test]
    fn character_tab_shows_the_chosen_profession() {
        use crate::{content::test_backgrounds, player::PlayerName, ui::menu_ui::PlayerMenu};
        use bevy::ecs::system::RunSystemOnce;

        for (background, expected) in [
            (Some(BackgroundId::Guard), "Profession: Guard"),
            (None, "Profession: —"),
        ] {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
                .insert_state(GameState::Playing)
                .insert_resource(test_backgrounds())
                .init_resource::<PlayerMenu>();
            let world = app.world_mut();
            world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
            let mut player = world.spawn((
                Player::default(),
                PlayerName("Smoke".into()),
                CharacterProgress::default(),
            ));
            if let Some(id) = background {
                player.insert(id);
            }
            world
                .run_system_once(|mut commands: Commands| {
                    commands
                        .spawn(Node::default())
                        .with_children(spawn_character);
                })
                .expect("spawn the Character tab");
            app.update();
            let mut texts = app.world_mut().query::<&Text>();
            let shown: Vec<String> = texts.iter(app.world()).map(|text| text.0.clone()).collect();
            assert!(
                shown.iter().any(|text| text == expected),
                "the Character tab must show {expected}, got {shown:?}"
            );
        }
    }

    #[test]
    fn marksmanship_uses_the_melee_damage_curve() {
        let ranks = AttributeRanks::default();
        assert_eq!(ranks.rank(AttributeId::Marksmanship), DEFAULT_RANK);
        assert_eq!(
            ranks.effects().describe(AttributeId::Marksmanship),
            "100% ranged damage"
        );
        for (rank, percent) in [(1, 91), (10, 100), (50, 140), (100, 190)] {
            let multiplier = RangedDamageMultiplier::for_rank(rank);
            assert_eq!(multiplier.0.percent(), percent);
            assert_eq!(multiplier.scale(100), percent);
            assert_eq!(
                multiplier.scale(7),
                MeleeDamageMultiplier::for_rank(rank).scale(7)
            );
        }
    }

    #[test]
    fn focus_derives_pool_recovery_and_strength() {
        let ranks = AttributeRanks::default();
        assert_eq!(ranks.rank(AttributeId::Focus), DEFAULT_RANK);
        assert_eq!(
            ranks.effects().describe(AttributeId::Focus),
            "100 Uumma, 5.0 Uumma/s, 100% power strength"
        );
        for (rank, pool, recovery, strength) in [
            (1, 64.0, "3.2", 91),
            (10, 100.0, "5.0", 100),
            (100, 460.0, "23.0", 190),
        ] {
            let effects = AttributeRanks::default()
                .with_rank(AttributeId::Focus, rank)
                .effects();
            assert_eq!(effects.uumma, pool);
            assert_eq!(format!("{:.1}", effects.uumma_per_second), recovery);
            assert_eq!(effects.power.percent(), strength);
        }
    }

    #[test]
    fn focus_spends_raise_the_uumma_maximum_without_refilling_the_pool() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((
                Player::default(),
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent: 1,
                },
            ))
            .id();
        world
            .get_mut::<Uumma>(player)
            .expect("player pool")
            .set_current(40.0);
        world.write_message(SpendAttribute {
            player,
            id: AttributeId::Focus,
        });
        app.update();
        let world = app.world();
        assert_eq!(
            world
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .rank(AttributeId::Focus),
            DEFAULT_RANK + 1
        );
        let pool = world.get::<Uumma>(player).expect("player pool");
        assert_eq!((pool.current(), pool.maximum()), (40.0, 104.0));
        assert_eq!(format!("{:.1}", pool.rate()), "5.2");
        assert_eq!(
            world
                .get::<PowerStrengthMultiplier>(player)
                .expect("player strength")
                .percent(),
            101
        );
    }

    #[test]
    fn charm_derives_price_multiplier_and_accepts_character_tab_spends() {
        let ranks = AttributeRanks::default();
        assert_eq!(ranks.rank(AttributeId::Charm), DEFAULT_RANK);
        assert_eq!(
            ranks.effects().describe(AttributeId::Charm),
            "100% price multiplier"
        );
        for (rank, percent) in [(1, 91), (10, 100), (100, 190)] {
            let multiplier = PriceMultiplier::for_rank(rank);
            assert_eq!(multiplier.percent(), percent);
            assert_eq!(
                AttributeRanks::default()
                    .with_rank(AttributeId::Charm, rank)
                    .effects()
                    .price,
                multiplier
            );
        }

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((
                Player::default(),
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent: 1,
                },
            ))
            .id();
        let button = world
            .spawn(SpendButton(AttributeId::Charm))
            .observe(spend_click)
            .id();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        world.trigger(pointer_click(button, window, camera));
        app.update();
        let world = app.world();
        assert_eq!(
            world
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .rank(AttributeId::Charm),
            DEFAULT_RANK + 1
        );
        assert_eq!(
            world
                .get::<PriceMultiplier>(player)
                .expect("player price multiplier")
                .percent(),
            101
        );
    }

    #[test]
    fn derived_values_match_baselines_and_caps() {
        let baseline = AttributeRanks::default().effects();
        assert_eq!((baseline.health, baseline.health_per_second), (100.0, 10.0));
        assert_eq!(
            (baseline.stamina, baseline.stamina_per_second),
            (100.0, 25.0)
        );
        assert_eq!((baseline.uumma, baseline.uumma_per_second), (100.0, 5.0));
        assert_eq!((baseline.costs.jump, baseline.costs.dodge), (20.0, 25.0));
        assert_eq!(
            (baseline.carry.capacity_hg, baseline.carry.movement_limit_hg),
            (600, 720)
        );
        assert_eq!(baseline.melee.scale(7), 7);
        assert!((baseline.weapon_speed - 1.0).abs() < f32::EPSILON);

        let minimum = AttributeRanks([1; AttributeId::VARIANTS.len()]).effects();
        assert_eq!((minimum.health, minimum.stamina), (64.0, 64.0));
        assert_eq!(
            (minimum.carry.capacity_hg, minimum.carry.movement_limit_hg),
            (510, 610)
        );
        assert_eq!(format!("{:.2}", minimum.costs.jump), "29.42");
        assert_eq!(format!("{:.2}", minimum.costs.dodge), "36.77");

        let maximum = AttributeRanks([MAX_RANK; AttributeId::VARIANTS.len()]).effects();
        assert_eq!((maximum.health, maximum.health_per_second), (460.0, 46.0));
        assert_eq!(
            (maximum.stamina, maximum.stamina_per_second),
            (460.0, 115.0)
        );
        assert_eq!(
            (maximum.carry.capacity_hg, maximum.carry.movement_limit_hg),
            (1500, 1800)
        );
        assert_eq!((maximum.melee.scale(10), maximum.melee.scale(7)), (19, 13));
        assert!((maximum.weapon_speed - 1.9).abs() < 1e-6);

        for rank in 1..MAX_RANK {
            let current = MovementCosts::for_rank(rank);
            let next = MovementCosts::for_rank(rank + 1);
            assert!(current.jump > next.jump && current.dodge > next.dodge);
        }
        assert_eq!((maximum.costs.jump, maximum.costs.dodge), (0.0, 0.0));
    }

    #[test]
    fn carry_limits_include_their_boundaries_to_the_last_hectogram() {
        use crate::player::Pace;

        let limits = CarryLimits::for_rank(1);
        let sprint = Pace::Sprint.speed();
        let walk = Pace::Walk.speed();
        assert!(limits.within_capacity(limits.capacity_hg));
        assert_eq!(limits.ground_speed(limits.capacity_hg, sprint), sprint);

        let above_capacity_hg = limits.capacity_hg + 1;
        assert!(!limits.within_capacity(above_capacity_hg));
        assert_eq!(limits.ground_speed(above_capacity_hg, sprint), walk);
        assert_eq!(
            limits.ground_speed(above_capacity_hg, walk / 2.0),
            walk / 2.0
        );

        assert!(limits.allows_movement(limits.movement_limit_hg));
        assert_eq!(limits.ground_speed(limits.movement_limit_hg, sprint), walk);
        let above_movement_limit_hg = limits.movement_limit_hg + 1;
        assert!(!limits.allows_movement(above_movement_limit_hg));
        assert_eq!(limits.ground_speed(above_movement_limit_hg, sprint), 0.0);
    }

    #[test]
    fn level_gains_and_character_clicks_apply_once_without_refilling_health() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world.spawn(Player::default()).id();
        world
            .get_mut::<Health>(player)
            .expect("player has health")
            .set_current(50.0);
        let button = world
            .spawn(SpendButton(AttributeId::Vitality))
            .observe(spend_click)
            .id();
        let window = world.spawn_empty().id();
        let camera = world.spawn_empty().id();
        let mut progress = world
            .get_mut::<CharacterProgress>(player)
            .expect("player progress");
        assert_eq!(
            progress.advance_to(Level::new(3).expect("valid test level")),
            6
        );
        assert_eq!(
            progress.advance_to(Level::new(3).expect("valid test level")),
            0
        );
        assert_eq!(
            progress.advance_to(Level::new(2).expect("valid test level")),
            0
        );
        for _ in 0..7 {
            world.trigger(pointer_click(button, window, camera));
        }
        app.update();
        let world = app.world();
        assert_eq!(
            world.get::<CharacterProgress>(player),
            Some(&CharacterProgress {
                level: Level::new(3).expect("valid test level"),
                unspent: 0
            })
        );
        assert_eq!(
            world
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .rank(AttributeId::Vitality),
            16
        );
        let health = world.get::<Health>(player).expect("player has health");
        assert_eq!((health.current(), health.maximum()), (50.0, 124.0));
        assert_eq!(
            world
                .get::<HealthRecovery>(player)
                .expect("player recovery")
                .rate(),
            12.4
        );
    }

    #[test]
    fn leaving_the_character_tab_discards_pending_spends() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Inventory);
        let player = world
            .spawn((
                Player::default(),
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent: 3,
                },
            ))
            .id();
        world.write_message(SpendAttribute {
            player,
            id: AttributeId::Endurance,
        });
        app.update();
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Character);
        app.update();
        assert_eq!(
            app.world()
                .get::<AttributeRanks>(player)
                .expect("player ranks")
                .rank(AttributeId::Endurance),
            DEFAULT_RANK,
        );
        assert_eq!(
            app.world()
                .get::<CharacterProgress>(player)
                .expect("progress")
                .unspent,
            3
        );
    }

    #[test]
    fn a_capped_attribute_keeps_the_point_available_for_another_rank() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((
                Player::default(),
                AttributeRanks::default().with_rank(AttributeId::Agility, MAX_RANK),
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent: 1,
                },
            ))
            .id();
        world.write_message(SpendAttribute {
            player,
            id: AttributeId::Agility,
        });
        app.update();
        assert_eq!(
            app.world()
                .get::<CharacterProgress>(player)
                .expect("progress")
                .unspent,
            1
        );
        assert_eq!(
            app.world()
                .get::<MovementCosts>(player)
                .expect("movement costs")
                .dodge,
            0.0
        );
    }

    #[test]
    fn active_tuning_trial_resizes_only_the_player_stamina_pool() {
        use crate::travel::TravelCandidate;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<PlayerMenu>();
        let player = app.world_mut().spawn(Player::default()).id();
        app.world_mut()
            .insert_resource(MovementTuning::from_candidate(
                TravelCandidate::reference_endurance_efficiency(),
            ));
        let ranks_50 = AttributeRanks::default().with_rank(AttributeId::Endurance, 50);
        app.world_mut().entity_mut(player).insert(ranks_50.clone());
        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("player stamina")
            .set_current(80.0);
        app.update();
        let stamina = app.world().get::<Stamina>(player).expect("player stamina");
        let trial_pool = TravelCandidate::reference_endurance_efficiency().stamina_pool(50);
        assert_eq!(stamina.maximum(), trial_pool);
        assert_eq!(stamina.current(), 80.0, "resizing preserves the balance");

        app.world_mut().insert_resource(MovementTuning::default());
        app.world_mut().entity_mut(player).insert(ranks_50);
        app.update();
        let stamina = app.world().get::<Stamina>(player).expect("player stamina");
        assert_eq!(
            stamina.maximum(),
            AttributeRanks::default()
                .with_rank(AttributeId::Endurance, 50)
                .effects()
                .stamina,
            "shipped tuning leaves the ordinary derivation in charge"
        );
    }

    fn character_ui_test_app(unspent: u32, ranks: AttributeRanks) -> (App, Entity) {
        use crate::{content::test_backgrounds, player::PlayerName};
        use bevy::ecs::system::RunSystemOnce;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AttributesPlugin))
            .insert_state(GameState::Playing)
            .insert_resource(test_backgrounds())
            .init_resource::<PlayerMenu>();
        let world = app.world_mut();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Character);
        let player = world
            .spawn((
                Player::default(),
                PlayerName("Smoke".into()),
                ranks,
                CharacterProgress {
                    level: Level::new(2).expect("valid test level"),
                    unspent,
                },
            ))
            .id();
        world
            .run_system_once(|mut commands: Commands| {
                commands
                    .spawn(Node::default())
                    .with_children(spawn_character);
            })
            .expect("spawn the Character tab");
        app.update();
        (app, player)
    }

    fn find_spend_button(app: &mut App, target: AttributeId) -> Entity {
        let mut query = app.world_mut().query::<(Entity, &SpendButton)>();
        query
            .iter(app.world())
            .find_map(|(entity, button)| (button.0 == target).then_some(entity))
            .expect("spend button for attribute")
    }

    fn find_rank_text(app: &mut App, target: AttributeId) -> Entity {
        let mut query = app.world_mut().query::<(Entity, &CharacterText)>();
        query
            .iter(app.world())
            .find_map(|(entity, label)| {
                matches!(*label, CharacterText::AttributeRank(id) if id == target).then_some(entity)
            })
            .expect("rank text for attribute")
    }

    #[test]
    fn character_tab_renders_attribute_names_and_ranks_in_separate_columns() {
        let ranks = AttributeRanks::default().with_rank(AttributeId::Vitality, 14);
        let (mut app, _) = character_ui_test_app(1, ranks.clone());

        let mut names = app
            .world_mut()
            .query::<(&CharacterText, &Text, &TextLayout)>();
        for id in AttributeId::VARIANTS {
            let name_found = names.iter(app.world()).any(|(label, text, _)| {
                matches!(*label, CharacterText::AttributeName(entry) if entry == *id)
                    && text.0 == id.name()
            });
            assert!(name_found, "missing AttributeName cell for {}", id.name());

            let rank_found = names.iter(app.world()).any(|(label, text, layout)| {
                matches!(*label, CharacterText::AttributeRank(entry) if entry == *id)
                    && text.0 == ranks.rank(*id).to_string()
                    && layout.justify == Justify::Right
            });
            assert!(
                rank_found,
                "missing right-aligned AttributeRank cell for {}",
                id.name()
            );
        }

        let mut fonts = app.world_mut().query::<(&CharacterText, &TextFont)>();
        for id in AttributeId::VARIANTS {
            let rank_mono = fonts.iter(app.world()).any(|(label, font)| {
                matches!(*label, CharacterText::AttributeRank(entry) if entry == *id)
                    && font.font == crate::ui::MONO_FONT.into()
            });
            assert!(
                rank_mono,
                "AttributeRank for {} must use the monospace font",
                id.name()
            );
            let name_not_mono = fonts.iter(app.world()).any(|(label, font)| {
                matches!(*label, CharacterText::AttributeName(entry) if entry == *id)
                    && font.font != crate::ui::MONO_FONT.into()
            });
            assert!(
                name_not_mono,
                "AttributeName for {} must keep the default font",
                id.name()
            );
        }
    }

    #[test]
    fn spend_button_reflects_enabled_hover_pressed_and_disabled_states() {
        use crate::ui::menu_ui::{DISABLED, MENU_IDLE_BORDER, MENU_SELECTED_BORDER, SELECTED};

        let ranks = AttributeRanks::default().with_rank(AttributeId::Agility, MAX_RANK);
        let (mut app, _) = character_ui_test_app(1, ranks);

        let vitality_btn = find_spend_button(&mut app, AttributeId::Vitality);
        let agility_btn = find_spend_button(&mut app, AttributeId::Agility);

        assert_eq!(
            app.world().get::<BackgroundColor>(vitality_btn),
            Some(&BackgroundColor(SELECTED))
        );
        assert_eq!(
            app.world().get::<BorderColor>(vitality_btn),
            Some(&BorderColor::all(MENU_IDLE_BORDER))
        );
        assert_eq!(
            app.world().get::<BackgroundColor>(agility_btn),
            Some(&BackgroundColor(DISABLED))
        );
        assert_eq!(
            app.world().get::<BorderColor>(agility_btn),
            Some(&BorderColor::all(SPEND_DISABLED_BORDER))
        );

        app.world_mut()
            .entity_mut(vitality_btn)
            .insert(PickingInteraction::Hovered);
        app.world_mut()
            .entity_mut(agility_btn)
            .insert(PickingInteraction::Hovered);
        app.update();

        assert_eq!(
            app.world().get::<BackgroundColor>(vitality_btn),
            Some(&BackgroundColor(SPEND_HOVER_BG))
        );
        assert_eq!(
            app.world().get::<BorderColor>(vitality_btn),
            Some(&BorderColor::all(MENU_SELECTED_BORDER))
        );
        assert_eq!(
            app.world().get::<BackgroundColor>(agility_btn),
            Some(&BackgroundColor(DISABLED))
        );

        app.world_mut()
            .entity_mut(vitality_btn)
            .insert(PickingInteraction::Pressed);
        app.update();

        assert_eq!(
            app.world().get::<BackgroundColor>(vitality_btn),
            Some(&BackgroundColor(SPEND_PRESSED_BG))
        );
        assert_eq!(
            app.world().get::<BorderColor>(vitality_btn),
            Some(&BorderColor::all(MENU_SELECTED_BORDER))
        );
    }

    #[test]
    fn spending_a_point_flashes_button_and_rank_then_recovers() {
        use crate::ui::menu_ui::DISABLED;
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let (mut app, _) = character_ui_test_app(1, AttributeRanks::default());
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        let vitality_btn = find_spend_button(&mut app, AttributeId::Vitality);
        let vitality_rank = find_rank_text(&mut app, AttributeId::Vitality);

        let window = app.world_mut().spawn_empty().id();
        let camera = app.world_mut().spawn_empty().id();
        app.world_mut()
            .trigger(pointer_click(vitality_btn, window, camera));
        app.update();

        assert!(app.world().get::<SpendFlash>(vitality_btn).is_some());
        assert_eq!(
            app.world().get::<BackgroundColor>(vitality_btn),
            Some(&BackgroundColor(SPEND_FLASH_BG))
        );
        assert_eq!(
            app.world().get::<BorderColor>(vitality_btn),
            Some(&BorderColor::all(SPEND_FLASH_BORDER))
        );
        assert_eq!(
            app.world().get::<TextColor>(vitality_rank),
            Some(&TextColor(RANK_FLASH_TEXT))
        );

        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            SPEND_FLASH_DURATION_SECS + 0.05,
        )));
        app.update();

        assert!(app.world().get::<SpendFlash>(vitality_btn).is_none());
        assert_eq!(
            app.world().get::<BackgroundColor>(vitality_btn),
            Some(&BackgroundColor(DISABLED))
        );
        assert_eq!(
            app.world().get::<BorderColor>(vitality_btn),
            Some(&BorderColor::all(SPEND_DISABLED_BORDER))
        );
        assert_eq!(
            app.world().get::<TextColor>(vitality_rank),
            Some(&TextColor(RANK_TEXT))
        );
    }
}
