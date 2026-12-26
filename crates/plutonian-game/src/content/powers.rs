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

    /// Every on-hit status a Power names must exist and be granted by that Power's hits.
    pub(crate) fn validate_statuses(&self, statuses: &Statuses) -> Result<(), String> {
        for (&id, entry) in &self.0 {
            let Some(status) = entry.targeting.on_hit_status() else {
                continue;
            };
            let Some(definition) = statuses.get(status) else {
                return Err(format!(
                    "{} entry {id}: references unknown status {status}",
                    Self::PATH
                ));
            };
            if definition.trigger != StatusTriggerEvent::ConfirmedPowerHit {
                return Err(format!(
                    "{} entry {id}: status {status} must use the ConfirmedPowerHit trigger",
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
    Projectile {
        damage: u16,
        speed_mps: f32,
        travel_m: f32,
        /// Status granted to a target the projectile lands on.
        #[serde(default)]
        on_hit_status: Option<ContentId>,
    },
    /// A burst that strikes everyone else within `radius_m` of the caster.
    OutwardPulse {
        damage: u16,
        radius_m: f32,
        /// Status granted to each struck target.
        #[serde(default)]
        on_hit_status: Option<ContentId>,
    },
}

impl PowerTargeting {
    /// The status this Power grants to whoever it hits, if any.
    pub(crate) fn on_hit_status(self) -> Option<ContentId> {
        match self {
            Self::SelfHeal { .. } => None,
            Self::Projectile { on_hit_status, .. } | Self::OutwardPulse { on_hit_status, .. } => {
                on_hit_status
            }
        }
    }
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
            PowerTargeting::Projectile {
                damage,
                speed_mps,
                travel_m,
                ..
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
            PowerTargeting::OutwardPulse {
                damage, radius_m, ..
            } => {
                if damage == 0 {
                    return Err("Pulse damage must be positive".into());
                }
                if !positive(radius_m) {
                    return Err("Pulse radius must be positive".into());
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

    fn catalog(targeting: &str) -> Powers {
        ron::from_str(&format!(
            r#"[(id: "test", name: "Test", targeting: {targeting}, cost: 1, cast_s: 1.0, min_focus: 1)]"#
        ))
        .expect("test Power parses")
    }

    #[test]
    fn rejects_pulses_that_cannot_strike_and_statuses_a_power_hit_cannot_grant() {
        for targeting in [
            "OutwardPulse(damage: 0, radius_m: 3.0)",
            "OutwardPulse(damage: 5, radius_m: 0.0)",
            "OutwardPulse(damage: 5, radius_m: inf)",
        ] {
            assert!(catalog(targeting).validate().is_err(), "{targeting}");
        }
        for (status, valid) in [
            ("rime_bolt_slow", true),
            ("missing_status", false),
            // Weapon hits grant this one.
            ("timed_movement_slow", false),
        ] {
            let status = format!("on_hit_status: Some(\"{status}\")");
            for targeting in [
                format!("OutwardPulse(damage: 5, radius_m: 3.0, {status})"),
                format!("Projectile(damage: 5, speed_mps: 9.0, travel_m: 9.0, {status})"),
            ] {
                let powers = catalog(&targeting);
                powers.validate().expect("the Power itself is valid");
                assert_eq!(
                    powers.validate_statuses(test_statuses()).is_ok(),
                    valid,
                    "{targeting}"
                );
            }
        }
    }

    #[test]
    fn rejects_an_on_hit_status_conditioned_on_another_power() {
        const STATUS: ContentId = ContentId::new("rime_bolt_slow");
        let powers = catalog(
            "Projectile(damage: 5, speed_mps: 9.0, travel_m: 9.0, on_hit_status: Some(\"rime_bolt_slow\"))",
        );
        for (required, valid) in [("test", true), ("rime_bolt", false)] {
            let mut statuses = test_statuses().clone();
            statuses
                .statuses
                .iter_mut()
                .find(|status| status.id == STATUS)
                .expect("shipped status")
                .conditions = vec![StatusEventCondition::Power(ContentId::new(required))];
            assert_eq!(
                powers.validate_statuses(&statuses).is_ok(),
                valid,
                "{required}"
            );
        }
    }
}
