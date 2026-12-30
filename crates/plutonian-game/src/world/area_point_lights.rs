use crate::content::{AreaId, AreaPointLightDefinition, Areas, PointLightProfileDefinition};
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

fn spawn_point_light(
    commands: &mut Commands,
    areas: &Areas,
    area_id: AreaId,
    site: &AreaPointLightDefinition,
) {
    let profile = areas
        .point_light_profiles
        .iter()
        .find(|profile| profile.id == site.profile)
        .expect("validated point-light profile reference");
    let position = areas
        .local_to_world(area_id, site.position_local)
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
        spawn_point_light(&mut commands, &areas, event.area, site);
    }
}

/// Spawn the marked Nivalis outpost subset for standalone exterior art previews.
pub fn spawn_outpost_preview_lights(commands: &mut Commands, areas: &Areas) {
    let Some(area) = areas.get(AreaId::NivalisBasin) else {
        return;
    };
    for site in area.point_lights.iter().filter(|site| site.outpost_preview) {
        spawn_point_light(commands, areas, AreaId::NivalisBasin, site);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::ContentId;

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
            outpost_preview: false,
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
