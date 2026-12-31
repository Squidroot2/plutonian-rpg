use crate::{Catalog, ContentId, StatusEventCondition, StatusTriggerEvent, Statuses, positive};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Authored Power definitions loaded from `data://powers/catalog.power.ron`.
#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone)]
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
    #[cfg(test)]
    pub(crate) fn set_test_min_focus(&mut self, id: ContentId, min_focus: u8) {
        self.0.get_mut(&id).expect("shipped power").min_focus = min_focus;
    }

    pub fn get(&self, id: ContentId) -> Result<&PowerDefinition, String> {
        self.0
            .get(&id)
            .ok_or_else(|| format!("Missing power definition {id}"))
    }

    pub fn ids(&self) -> impl Iterator<Item = ContentId> + '_ {
        self.0.keys().copied()
    }

    pub fn validate(&self) -> Result<(), String> {
        for (&id, entry) in &self.0 {
            entry
                .validate()
                .map_err(|error| format!("entry {id}: {error}"))?;
        }
        Ok(())
    }

    /// Every status a Power grants must exist and be granted by that Power's cast or hits.
    pub fn validate_statuses(&self, statuses: &Statuses) -> Result<(), String> {
        for (&id, entry) in &self.0 {
            let Some((status, trigger)) = entry.targeting.granted_status() else {
                continue;
            };
            let Some(definition) = statuses.get(status) else {
                return Err(format!(
                    "entry {id} field targeting: references unknown status {status}"
                ));
            };
            if definition.trigger != trigger {
                return Err(format!(
                    "entry {id} field targeting.trigger: status {status} must use the {trigger:?} trigger"
                ));
            }
            if definition.conditions.iter().any(|condition| {
                matches!(condition, StatusEventCondition::Power(required) if *required != id)
            }) {
                return Err(format!("entry {id}: status {status} is conditioned on another Power"));
            }
        }
        Ok(())
    }

    /// Every status that a cast or Power hit grants must belong to a Power,
    /// or nothing would ever grant it. Failures belong to the status catalog.
    pub fn validate_required_grants(&self, statuses: &Statuses) -> Result<(), String> {
        for definition in &statuses.statuses {
            let from_power = matches!(
                definition.trigger,
                StatusTriggerEvent::ConfirmedCast | StatusTriggerEvent::ConfirmedPowerHit
            );
            let granted = self.0.values().any(|power| {
                power
                    .targeting
                    .granted_status()
                    .is_some_and(|(status, _)| status == definition.id)
            });
            if from_power && !granted {
                return Err(format!(
                    "entry {} field trigger: no Power grants this {:?} status",
                    definition.id, definition.trigger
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
    pub cast_s: f32,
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
    pub fn on_hit_status(self) -> Option<ContentId> {
        match self {
            Self::SelfHeal { .. } | Self::SelfStamina { .. } | Self::SelfStatus { .. } => None,
            Self::Projectile { on_hit_status, .. } | Self::OutwardPulse { on_hit_status, .. } => {
                on_hit_status
            }
        }
    }

    /// The status this Power grants, if any, and the event that must grant it.
    fn granted_status(self) -> Option<(ContentId, StatusTriggerEvent)> {
        if let Self::SelfStatus { status } = self {
            return Some((status, StatusTriggerEvent::ConfirmedCast));
        }
        self.on_hit_status()
            .map(|status| (status, StatusTriggerEvent::ConfirmedPowerHit))
    }
}

impl PowerDefinition {
    /// Seconds one committed cast of this Power takes to complete,
    /// before any caster weapon-speed scaling.
    pub fn cast_seconds(&self) -> f32 {
        self.cast_s
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_statuses;

    fn catalog(targeting: &str) -> Powers {
        ron::from_str(&format!(
            r#"[(id: "test", name: "Test", targeting: {targeting}, cost: 1, cast_s: 1.0, min_focus: 1)]"#
        ))
        .expect("test Power parses")
    }

    /// The shipped status catalog cut down to `id`, or to nothing if it is unknown.
    fn only_status(id: &str) -> Statuses {
        let mut statuses = test_statuses().clone();
        statuses
            .statuses
            .retain(|status| status.id == ContentId::new(id));
        statuses
    }

    #[test]
    fn rejects_a_power_status_that_no_power_grants() {
        let powers = catalog("SelfHeal(strength: 1)");
        for (status, valid) in [
            ("crystalline_ward", false),
            ("rime_bolt_slow", false),
            // Weapon hits need no Power.
            ("timed_movement_slow", true),
        ] {
            assert_eq!(
                powers
                    .validate_required_grants(&only_status(status))
                    .is_ok(),
                valid,
                "{status}"
            );
        }
    }

    #[test]
    fn names_the_power_field_that_grants_an_unknown_status() {
        let error = catalog("SelfStatus(status: \"missing_status\")")
            .validate_statuses(&only_status("timed_movement_slow"))
            .expect_err("the granted status is not authored");
        assert_eq!(
            error,
            "entry test field targeting: references unknown status missing_status"
        );
    }

    #[test]
    fn rejects_pulses_that_cannot_strike_and_statuses_the_power_cannot_grant() {
        for targeting in [
            "OutwardPulse(damage: 0, radius_m: 3.0)",
            "OutwardPulse(damage: 5, radius_m: 0.0)",
            "OutwardPulse(damage: 5, radius_m: inf)",
        ] {
            assert!(catalog(targeting).validate().is_err(), "{targeting}");
        }
        for (status, from_hit, from_cast) in [
            ("rime_bolt_slow", true, false),
            ("crystalline_ward", false, true),
            ("missing_status", false, false),
            // Weapon hits grant this one.
            ("timed_movement_slow", false, false),
        ] {
            let on_hit = format!("on_hit_status: Some(\"{status}\")");
            for (targeting, valid) in [
                (
                    format!("OutwardPulse(damage: 5, radius_m: 3.0, {on_hit})"),
                    from_hit,
                ),
                (
                    format!("Projectile(damage: 5, speed_mps: 9.0, travel_m: 9.0, {on_hit})"),
                    from_hit,
                ),
                (format!("SelfStatus(status: \"{status}\")"), from_cast),
            ] {
                let powers = catalog(&targeting);
                powers.validate().expect("the Power itself is valid");
                let statuses = only_status(status);
                let result = powers
                    .validate_statuses(&statuses)
                    .and_then(|()| powers.validate_required_grants(&statuses));
                assert_eq!(result.is_ok(), valid, "{targeting}");
                if status == "missing_status" && targeting.contains("on_hit_status") {
                    let error = result.expect_err("a missing on-hit status must be rejected");
                    for needle in ["test", "field targeting", "missing_status"] {
                        assert!(error.contains(needle), "{needle}: {error}");
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_a_granted_status_conditioned_on_another_power() {
        for (status, targeting) in [
            (
                "rime_bolt_slow",
                "Projectile(damage: 5, speed_mps: 9.0, travel_m: 9.0, on_hit_status: Some(\"rime_bolt_slow\"))",
            ),
            (
                "crystalline_ward",
                "SelfStatus(status: \"crystalline_ward\")",
            ),
        ] {
            for (required, valid) in [("test", true), ("heal", false)] {
                let mut statuses = only_status(status);
                statuses.statuses[0].conditions =
                    vec![StatusEventCondition::Power(ContentId::new(required))];
                assert_eq!(
                    catalog(targeting).validate_statuses(&statuses).is_ok(),
                    valid,
                    "{status} conditioned on {required}"
                );
            }
        }
    }
}
