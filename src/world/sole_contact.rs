use bevy::{
    light::NotShadowCaster, pbr::MaterialPlugin, prelude::*, render::render_resource::AsBindGroup,
    shader::ShaderRef, world_serialization::WorldInstanceReady,
};

// The Plutonian rig's leg joints point down local +Y, with toes toward -Z.
const SOLE_CENTER: Vec3 = Vec3::new(0.0, 0.70, -0.09);
const CONTACT_RADII_M: Vec3 = Vec3::new(0.31, 0.09, 0.39);
const MAX_OPACITY: f32 = 0.82;

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub(super) struct SoleContact {
    #[uniform(0)]
    radii_and_opacity: Vec4,
}

impl Material for SoleContact {
    fn fragment_shader() -> ShaderRef {
        "shaders/sole_contact.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_shadows() -> bool {
        false
    }

    fn enable_prepass() -> bool {
        false
    }
}

pub(super) fn install(app: &mut App) {
    app.add_plugins(MaterialPlugin::<SoleContact>::default());
}

/// The volume bounds shading work around each animated sole. Its corners stay
/// outside the footprint even when the leg rotates during a stride.
pub(super) fn bind(
    event: On<WorldInstanceReady>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut materials: ResMut<Assets<SoleContact>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
    let material = materials.add(SoleContact {
        radii_and_opacity: CONTACT_RADII_M.extend(MAX_OPACITY),
    });
    let volume = meshes.add(Cuboid::from_length(2.0 * CONTACT_RADII_M.max_element()));
    for joint in children.iter_descendants(event.entity) {
        if names
            .get(joint)
            .is_ok_and(|name| matches!(name.as_str(), "leg1" | "leg-1"))
        {
            commands.spawn((
                ChildOf(joint),
                Mesh3d(volume.clone()),
                NotShadowCaster,
                MeshMaterial3d(material.clone()),
                Transform::from_translation(SOLE_CENTER),
            ));
        }
    }
}
