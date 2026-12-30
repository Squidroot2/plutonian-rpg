//! The pool bonuses a food grants. Eating and applying them is gameplay.

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub enum PoolBonus {
    Fortify(u16),
    Quicken(f64),
}

impl PoolBonus {
    fn is_valid(self) -> bool {
        match self {
            Self::Fortify(points) => points > 0,
            Self::Quicken(rate) => rate.is_finite() && rate > 0.0,
        }
    }

    fn describe(self, pool: &str) -> String {
        match self {
            Self::Fortify(points) => format!("+{points} max {pool}"),
            Self::Quicken(rate) => format!("+{rate} {pool}/s"),
        }
    }
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct MealEffects {
    pub health: Option<PoolBonus>,
    pub stamina: Option<PoolBonus>,
    pub uumma: Option<PoolBonus>,
}

impl MealEffects {
    pub fn is_valid(self) -> bool {
        let bonuses = [self.health, self.stamina, self.uumma];
        bonuses.iter().any(Option::is_some)
            && bonuses.into_iter().flatten().all(PoolBonus::is_valid)
    }

    pub fn describe(self) -> String {
        [
            ("health", self.health),
            ("stamina", self.stamina),
            ("Uumma", self.uumma),
        ]
        .into_iter()
        .filter_map(|(pool, bonus)| Some(bonus?.describe(pool)))
        .collect::<Vec<_>>()
        .join(", ")
    }
}
