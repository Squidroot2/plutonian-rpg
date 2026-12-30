use crate::content::{AreaPointLightDefinition, Areas, PointLightProfileDefinition};
use bevy::prelude::*;

use super::{SessionEntity, SpawnAreaContent, WorldLayout};

/// Build the renderer component from reusable appearance and per-site tuning.
pub(super) fn build_point_light(
    profile: &PointLightProfileDefinition,
    site: &AreaPointLightDefinition,
) -> PointLight {
    PointLight {
        color: Color::srgb(profile.srgb[0], profile.srgb[1], profile.srgb[2]),
        intensity: site.lumens,
        range: site.range_m,
        radius: profile.radius_m,
        contact_shadows_enabled: profile.contact_shadows,
        ..default()
    }
}

/// Spawn the authored static lights as owned members of each Campaign Area.
pub(super) fn spawn_area_point_lights(
    event: On<SpawnAreaContent>,
    areas: Res<Areas>,
    layout: Res<WorldLayout>,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    let Some(area) = areas.get(event.area) else {
        return;
    };
    for site in &area.point_lights {
        let profile = areas
            .point_light_profiles
            .iter()
            .find(|profile| profile.id == site.profile)
            .expect("validated point-light profile reference");
        let position = areas
            .local_to_world(event.area, site.position_local)
            .expect("validated point-light world position");
        let mut entity = commands.spawn((
            SessionEntity,
            build_point_light(profile, site),
            Transform::from_xyz(position[0], position[1], position[2]),
        ));
        if let Some(name) = &site.name {
            entity.insert(Name::new(name.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{AreaId, ContentId};

    #[derive(Clone, Copy)]
    struct ExpectedLight {
        name: &'static str,
        position: Vec3,
        color: Color,
        lumens: f32,
        radius_m: f32,
        range_m: f32,
        contact_shadows: bool,
    }

    #[test]
    fn shipped_layouts_preserve_every_light_site_and_profile_value() {
        let expected = [
            ExpectedLight {
                name: "Relay entrance cyan",
                position: Vec3::new(0.0, -6.65, -11.0),
                color: Color::srgb(0.24, 0.88, 1.0),
                lumens: 30_000.0,
                radius_m: 0.45,
                range_m: 8.5,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Relay west gallery cyan",
                position: Vec3::new(-3.9, -6.5, -17.0),
                color: Color::srgb(0.24, 0.88, 1.0),
                lumens: 52_000.0,
                radius_m: 0.45,
                range_m: 10.5,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Relay switch warm",
                position: Vec3::new(4.3, -6.7, -19.0),
                color: Color::srgb(1.0, 0.56, 0.24),
                lumens: 38_000.0,
                radius_m: 0.45,
                range_m: 9.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Relay gate warm",
                position: Vec3::new(9.4, -6.7, -18.5),
                color: Color::srgb(1.0, 0.56, 0.24),
                lumens: 52_000.0,
                radius_m: 0.45,
                range_m: 8.5,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Relay core cyan",
                position: Vec3::new(0.0, -6.4, -26.0),
                color: Color::srgb(0.24, 0.88, 1.0),
                lumens: 26_000.0,
                radius_m: 0.45,
                range_m: 7.5,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Relay gate approach cyan",
                position: Vec3::new(2.2, -6.6, -31.0),
                color: Color::srgb(0.24, 0.88, 1.0),
                lumens: 46_000.0,
                radius_m: 0.45,
                range_m: 9.5,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Relay survey cyan",
                position: Vec3::new(-2.5, -6.5, -34.5),
                color: Color::srgb(0.24, 0.88, 1.0),
                lumens: 52_000.0,
                radius_m: 0.45,
                range_m: 9.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Nest entry shaft",
                position: Vec3::new(-98.0, -8.2, -67.0),
                color: Color::srgb(0.24, 0.56, 0.92),
                lumens: 62_000.0,
                radius_m: 0.45,
                range_m: 12.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Nest landing fill",
                position: Vec3::new(-98.0, -8.4, -74.5),
                color: Color::srgb(0.20, 0.44, 0.78),
                lumens: 48_000.0,
                radius_m: 0.45,
                range_m: 11.5,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Nest burrow gallery",
                position: Vec3::new(-98.0, -8.6, -86.0),
                color: Color::srgb(0.16, 0.36, 0.68),
                lumens: 42_000.0,
                radius_m: 0.45,
                range_m: 12.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Nest east pocket",
                position: Vec3::new(-92.0, -8.8, -88.0),
                color: Color::srgb(0.20, 0.44, 0.78),
                lumens: 38_000.0,
                radius_m: 0.45,
                range_m: 11.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Nest vaulted cavern",
                position: Vec3::new(-98.0, -5.8, -102.0),
                color: Color::srgb(0.20, 0.44, 0.78),
                lumens: 100_000.0,
                radius_m: 0.45,
                range_m: 21.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Nest west portal",
                position: Vec3::new(-103.5, -7.8, -102.0),
                color: Color::srgb(0.16, 0.36, 0.68),
                lumens: 52_000.0,
                radius_m: 0.45,
                range_m: 13.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Nest approach turn",
                position: Vec3::new(-114.0, -8.2, -103.5),
                color: Color::srgb(0.20, 0.44, 0.78),
                lumens: 50_000.0,
                radius_m: 0.45,
                range_m: 12.5,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Nest broodmother chamber",
                position: Vec3::new(-114.0, -5.5, -119.5),
                color: Color::srgb(0.20, 0.44, 0.78),
                lumens: 95_000.0,
                radius_m: 0.45,
                range_m: 22.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Nest broodmother amber",
                position: Vec3::new(-114.0, -8.8, -128.5),
                color: Color::srgb(1.0, 0.46, 0.14),
                lumens: 115_000.0,
                radius_m: 0.45,
                range_m: 17.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Cellar hatch shaft",
                position: Vec3::new(-92.5, -6.8, 511.8),
                color: Color::srgb(1.0, 0.57, 0.28),
                lumens: 52_000.0,
                radius_m: 0.45,
                range_m: 11.0,
                contact_shadows: true,
            },
            ExpectedLight {
                name: "Cellar vestibule",
                position: Vec3::new(-92.5, -7.0, 507.0),
                color: Color::srgb(1.0, 0.57, 0.28),
                lumens: 44_000.0,
                radius_m: 0.45,
                range_m: 11.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Cellar descent ramp",
                position: Vec3::new(-92.5, -8.2, 499.0),
                color: Color::srgb(0.36, 0.64, 0.94),
                lumens: 48_000.0,
                radius_m: 0.45,
                range_m: 13.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Cellar cold gallery",
                position: Vec3::new(-92.5, -8.4, 488.0),
                color: Color::srgb(0.30, 0.54, 0.84),
                lumens: 52_000.0,
                radius_m: 0.45,
                range_m: 14.0,
                contact_shadows: false,
            },
            ExpectedLight {
                name: "Cellar infestation vault",
                position: Vec3::new(-92.5, -8.0, 478.0),
                color: Color::srgb(1.0, 0.57, 0.28),
                lumens: 64_000.0,
                radius_m: 0.45,
                range_m: 16.0,
                contact_shadows: false,
            },
        ];
        let areas = crate::content::test_areas();
        assert_eq!(areas.expect(AreaId::OldRelay).point_lights.len(), 7);
        assert_eq!(areas.expect(AreaId::WormNest).point_lights.len(), 9);
        assert_eq!(areas.expect(AreaId::InnCellar).point_lights.len(), 5);

        let mut app = App::new();
        app.insert_resource(areas)
            .insert_resource(WorldLayout::Campaign)
            .add_observer(spawn_area_point_lights);
        for area in [AreaId::OldRelay, AreaId::WormNest, AreaId::InnCellar] {
            app.world_mut().trigger(SpawnAreaContent {
                area,
                seed_pickups: true,
            });
        }
        app.world_mut().flush();

        let mut query = app.world_mut().query::<(&Name, &PointLight, &Transform)>();
        let actual: std::collections::HashMap<_, _> = query
            .iter(app.world())
            .map(|(name, light, transform)| {
                (
                    name.as_str().to_owned(),
                    (
                        transform.translation,
                        light.color,
                        light.intensity,
                        light.radius,
                        light.range,
                        light.contact_shadows_enabled,
                    ),
                )
            })
            .collect();
        assert_eq!(actual.len(), expected.len());
        for expected in expected {
            let (position, color, lumens, radius, range, contact_shadows) = actual
                .get(expected.name)
                .unwrap_or_else(|| panic!("missing point light {}", expected.name));
            assert_vec3_close(*position, expected.position);
            assert_eq!(*color, expected.color, "{} tint", expected.name);
            assert_eq!(*lumens, expected.lumens, "{} lumens", expected.name);
            assert_eq!(*radius, expected.radius_m, "{} radius", expected.name);
            assert_eq!(*range, expected.range_m, "{} range", expected.name);
            assert_eq!(
                *contact_shadows, expected.contact_shadows,
                "{} contact shadows",
                expected.name
            );
        }
    }

    #[test]
    fn newly_authored_profile_and_site_follow_a_shifted_area_origin() {
        let mut areas = crate::content::test_areas();
        areas
            .point_light_profiles
            .push(PointLightProfileDefinition {
                id: ContentId::new("test_purple"),
                srgb: [0.73, 0.21, 0.91],
                radius_m: 0.8,
                contact_shadows: true,
            });
        let nest = areas
            .areas
            .iter_mut()
            .find(|area| area.id == AreaId::WormNest)
            .expect("shipped Worm Nest");
        nest.origin = [-90.0, -10.0, -60.0];
        nest.point_lights.push(AreaPointLightDefinition {
            profile: ContentId::new("test_purple"),
            position_local: [2.0, 3.0, -4.0],
            lumens: 23_000.0,
            range_m: 9.0,
            name: Some("Data-only test light".to_owned()),
        });

        let mut app = App::new();
        app.insert_resource(areas)
            .insert_resource(WorldLayout::Campaign)
            .add_observer(spawn_area_point_lights);
        app.world_mut().trigger(SpawnAreaContent {
            area: AreaId::WormNest,
            seed_pickups: true,
        });
        app.world_mut().flush();

        let mut lights = app.world_mut().query::<(&Name, &PointLight, &Transform)>();
        let (name, light, transform) = lights
            .iter(app.world())
            .find(|(name, _, _)| name.as_str() == "Data-only test light")
            .expect("new catalog site spawns");
        assert_eq!(name.as_str(), "Data-only test light");
        assert_vec3_close(transform.translation, Vec3::new(-88.0, -7.0, -64.0));
        assert_eq!(light.color, Color::srgb(0.73, 0.21, 0.91));
        assert_eq!(light.intensity, 23_000.0);
        assert_eq!(light.range, 9.0);
        assert_eq!(light.radius, 0.8);
        assert!(light.contact_shadows_enabled);
    }

    fn assert_vec3_close(actual: Vec3, expected: Vec3) {
        const EPS: f32 = 1e-4;
        assert!((actual - expected).abs().max_element() < EPS);
    }
}
