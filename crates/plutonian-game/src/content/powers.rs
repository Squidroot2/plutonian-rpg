use super::{Catalog, ContentId, StatusEventCondition, StatusTriggerEvent, Statuses, positive};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Authored Power definitions loaded from `data://powers/catalog.power.ron`.
#[derive(Asset, TypePath, Resource, Clone)]
pub struct Powers(BTreeMap<ContentId, PowerDefinition>);

impl<'de> Deserialize<'de> for Powers {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let entries = Vec::<PowerDefinition>::deserialize(deserializer)?;
        let mut definitions = BTreeMap::new();
        for entry in entries {
            let id = entry.id;
            if definitions.insert(id, entry).is_some() {
                return Err(D::Error::custom(format!("Duplicate power ID {id}")));
            }
        }
        Ok(Self(definitions))
    }
}

impl Catalog for Powers {
    const PATH: &'static str = "data://powers/catalog.power.ron";
    const EXTENSION: &'static str = "power.ron";
}

impl Powers {
    pub fn get(&self, id: ContentId) -> Result<&PowerDefinition, String> {
        self.0
            .get(&id)
            .ok_or_else(|| format!("Missing power definition {id}"))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn ids(&self) -> impl Iterator<Item = ContentId> + '_ {
        self.0.keys().copied()
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        for (&id, entry) in &self.0 {
            entry
                .validate()
                .map_err(|error| format!("{} entry {id}: {error}", Self::PATH))?;
        }
        Ok(())
    }

    /// Every status a Power grants must exist and be granted by that Power's cast.
    pub(crate) fn validate_statuses(&self, statuses: &Statuses) -> Result<(), String> {
        for (&id, entry) in &self.0 {
            let PowerTargeting::SelfStatus { status } = entry.targeting else {
                continue;
            };
            let Some(definition) = statuses.get(status) else {
                return Err(format!(
                    "{} entry {id}: references unknown status {status}",
                    Self::PATH
                ));
            };
            if definition.trigger != StatusTriggerEvent::ConfirmedCast {
                return Err(format!(
                    "{} entry {id}: status {status} must use the ConfirmedCast trigger",
                    Self::PATH
                ));
            }
            if definition.conditions.iter().any(|condition| {
                matches!(condition, StatusEventCondition::Power(required) if *required != id)
            }) {
                return Err(format!(
                    "{} entry {id}: status {status} is conditioned on another Power",
                    Self::PATH
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerDefinition {
    pub id: ContentId,
    pub name: String,
    pub targeting: PowerTargeting,
    pub cost: u16,
    pub(crate) cast_s: f32,
    pub min_focus: u8,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PowerTargeting {
    SelfHeal {
        strength: u16,
    },
    SelfStamina {
        strength: u16,
    },
    /// Grants the caster a status whose strength scales with Power strength.
    SelfStatus {
        status: ContentId,
    },
    Projectile {
        damage: u16,
        speed_mps: f32,
        travel_m: f32,
    },
}

impl PowerDefinition {
    fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Power name must not be empty".into());
        }
        if !positive(self.cast_s) {
            return Err("Cast time must be positive".into());
        }
        if self.min_focus == 0 {
            return Err("Minimum Focus must be at least 1".into());
        }
        match self.targeting {
            PowerTargeting::SelfHeal { strength } => {
                if strength == 0 {
                    return Err("Self-heal strength must be positive".into());
                }
            }
            PowerTargeting::SelfStamina { strength } => {
                if strength == 0 {
                    return Err("Self-stamina strength must be positive".into());
                }
            }
            // The status catalog loads later; see `Powers::validate_statuses`.
            PowerTargeting::SelfStatus { .. } => {}
            PowerTargeting::Projectile {
                damage,
                speed_mps,
                travel_m,
            } => {
                if damage == 0 {
                    return Err("Projectile damage must be positive".into());
                }
                if !positive(speed_mps) {
                    return Err("Projectile speed must be positive".into());
                }
                if !positive(travel_m) {
                    return Err("Projectile range must be positive".into());
                }
            }
        }
        Ok(())
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_powers() -> &'static Powers {
    static POWERS: std::sync::OnceLock<Powers> = std::sync::OnceLock::new();
    POWERS.get_or_init(|| {
        let powers: Powers =
            ron::from_str(include_str!("../../../../data/powers/catalog.power.ron"))
                .expect("bundled power catalog");
        powers.validate().expect("bundled power catalog is valid");
        powers
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_statuses;

    #[test]
    fn rejects_a_self_status_the_powers_own_cast_cannot_grant() {
        const WARD: ContentId = ContentId::new("crystalline_ward");
        let power = |status: &str| -> Powers {
            ron::from_str(&format!(
                r#"[(id: "test", name: "Test", targeting: SelfStatus(status: "{status}"), cost: 1, cast_s: 1.0, min_focus: 1)]"#
            ))
            .expect("test Power parses")
        };
        let conditioned_on = |required: &str| {
            let mut statuses = test_statuses().clone();
            statuses
                .statuses
                .iter_mut()
                .find(|status| status.id == WARD)
                .expect("shipped ward")
                .conditions = vec![StatusEventCondition::Power(ContentId::new(required))];
            statuses
        };
        for (case, status, statuses, valid) in [
            (
                "cast status",
                "crystalline_ward",
                test_statuses().clone(),
                true,
            ),
            (
                "unknown status",
                "missing_status",
                test_statuses().clone(),
                false,
            ),
            (
                "hit status",
                "timed_movement_slow",
                test_statuses().clone(),
                false,
            ),
            (
                "own condition",
                "crystalline_ward",
                conditioned_on("test"),
                true,
            ),
            (
                "other Power's condition",
                "crystalline_ward",
                conditioned_on("heal"),
                false,
            ),
        ] {
            assert_eq!(
                power(status).validate_statuses(&statuses).is_ok(),
                valid,
                "{case}"
            );
        }
    }
}
