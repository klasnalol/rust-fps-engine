use engine_core::{
    ASSET_FORMAT_VERSION, ActionBake, ActionDesign, AmmunitionDesign, MAX_MESH_VERTICES, MAX_PARTS,
    MaterialPart, ModelPart, PartRole, PartShape, WeaponBake, WeaponDesign,
};
use thiserror::Error;

mod presets;
pub use presets::{ak_platform, ar15_platform};

#[derive(Debug, Error)]
pub enum BakeError {
    #[error("Add a part with the {0} role before playing")]
    Missing(&'static str),
    #[error("Invalid model part {0}: {1}")]
    Part(usize, &'static str),
    #[error("{0} is outside the supported gameplay range")]
    Range(&'static str),
    #[error("The {magazine} magazine does not fit the {magwell} magwell")]
    IncompatibleFeed {
        magazine: engine_core::FeedPattern,
        magwell: engine_core::FeedPattern,
    },
}

pub fn training_design() -> WeaponDesign {
    WeaponDesign {
        name: "Arc Carbine".into(),
        parts: engine_core::starter_parts(),
        ammunition: AmmunitionDesign {
            name: "Arc cell".into(),
            impulse: 0.55,
            heat: 0.50,
            abrasion: 0.45,
        },
        rounds_per_second: 8.0,
        action: ActionDesign::default(),
    }
}

/// Compiles normalized fictional material and ammunition properties into game coefficients.
pub fn bake(design: &WeaponDesign) -> Result<WeaponBake, BakeError> {
    let ammo = &design.ammunition;
    for (name, value) in [
        ("cell impulse", ammo.impulse),
        ("cell heat", ammo.heat),
        ("cell abrasion", ammo.abrasion),
    ] {
        unit(name, value)?;
    }
    validate_parts(&design.parts)?;
    if !(0.5..=20.0).contains(&design.rounds_per_second) {
        return Err(BakeError::Range("rounds per second"));
    }
    let mut action = bake_action(&design.action, ammo.impulse)?;
    // Bulkier objects have more inertia in the animated game action.
    for (role, duration) in [
        (PartRole::Carrier, &mut action.retreat_ticks),
        (PartRole::Spring, &mut action.return_ticks),
    ] {
        let inertia: f32 = design
            .parts
            .iter()
            .filter(|part| part.role == role)
            .map(|part| bulk(part) * (0.25 + part.material.thermal_mass))
            .sum();
        *duration = (*duration + inertia.round().min(3.0) as u8).min(12);
    }
    let mix = |property: fn(&MaterialPart) -> f32| {
        let mut sum = 0.0;
        let mut total = 0.0;
        for part in &design.parts {
            let weight = match part.role {
                PartRole::Barrel => 3.0,
                PartRole::Receiver => 2.0,
                PartRole::Attachment => 0.25,
                _ => 1.0,
            } * bulk(part);
            sum += property(&part.material) * weight;
            total += weight;
        }
        sum / total
    };
    let thermal_mass = mix(|part| part.thermal_mass);
    Ok(WeaponBake {
        design_name: design.name.clone(),
        parts: design.parts.clone(),
        projectile_speed: quantize(18.0 + 42.0 * ammo.impulse),
        damage: (14.0 + 24.0 * ammo.impulse).round() as u16,
        rounds_per_second: quantize(design.rounds_per_second),
        heat_per_shot: quantize((0.02 + 0.16 * ammo.heat) / (0.55 + thermal_mass)),
        cooling_per_second: quantize(0.07 + 0.28 * mix(|part| part.cooling)),
        wear_per_shot: quantize(0.005 * ammo.abrasion * (1.0 - mix(|part| part.wear_resistance))),
        wear_by_heat: std::array::from_fn(|i| {
            let heat = i as f32 * 0.25;
            quantize(1.0 + heat * heat * (2.0 - mix(|part| part.heat_tolerance)))
        }),
        heat_limit: quantize(0.50 + 0.48 * mix(|part| part.heat_tolerance)),
        source_format_version: ASSET_FORMAT_VERSION,
        action,
    })
}

/// A bounded size factor in model units. Shape and scale both affect game response.
pub fn bulk(part: &ModelPart) -> f32 {
    let fill = match part.shape {
        PartShape::Block | PartShape::Mesh(_) => 1.0,
        PartShape::Cylinder | PartShape::Bevel => 0.8,
        PartShape::Wedge => 0.5,
        PartShape::Coil => 0.25,
    };
    (part.size.iter().product::<f32>() * fill)
        .cbrt()
        .clamp(0.2, 2.0)
}

pub fn validate_parts(parts: &[ModelPart]) -> Result<(), BakeError> {
    if parts.len() > MAX_PARTS {
        return Err(BakeError::Range("model part count"));
    }
    for role in PartRole::REQUIRED {
        if !parts.iter().any(|p| p.role == role) {
            return Err(BakeError::Missing(role.label()));
        }
    }
    let mut vertices_left = MAX_MESH_VERTICES;
    for (index, part) in parts.iter().enumerate() {
        let error = |message| BakeError::Part(index + 1, message);
        if part.name.trim().is_empty() || part.material.material.trim().is_empty() {
            return Err(error("give the part and its material a name"));
        }
        if !part.position.iter().all(|v| (-10.0..=10.0).contains(v))
            || !part.rotation.iter().all(|v| (-360.0..=360.0).contains(v))
            || !part.size.iter().all(|v| (0.01..=10.0).contains(v))
        {
            return Err(error("invalid position, rotation or size"));
        }
        if let PartShape::Mesh(vertices) = &part.shape {
            if vertices.is_empty()
                || !vertices.len().is_multiple_of(3)
                || vertices.len() > vertices_left
                || vertices
                    .iter()
                    .flatten()
                    .any(|v| !(-0.501..=0.501).contains(v))
            {
                return Err(error(
                    "mesh must fit the 10,000 triangle budget and unit box",
                ));
            }
            vertices_left -= vertices.len();
        }
        let material = &part.material;
        for (name, v) in [
            ("thermal mass", material.thermal_mass),
            ("cooling", material.cooling),
            ("wear resistance", material.wear_resistance),
            ("heat tolerance", material.heat_tolerance),
        ] {
            unit(name, v)?;
        }
    }
    Ok(())
}

fn bake_action(design: &ActionDesign, impulse: f32) -> Result<ActionBake, BakeError> {
    let magazine = &design.magazine;
    if design.magwell != magazine.pattern {
        return Err(BakeError::IncompatibleFeed {
            magazine: magazine.pattern,
            magwell: design.magwell,
        });
    }
    unit("carrier response", design.carrier_response)?;
    unit("spring return", design.spring_return)?;
    unit("magazine feed stability", magazine.feed_stability)?;
    if !(1..=40).contains(&magazine.capacity) {
        return Err(BakeError::Range("magazine capacity"));
    }

    // All timings are game animation ticks. The inputs describe fictional parts.
    let retreat = 2.0 + (1.0 - design.carrier_response) * 7.0 + (impulse - 0.5).max(0.0) * 3.0;
    let returning = 2.0 + (1.0 - design.spring_return) * 7.0;
    let reload = 68.0 + f32::from(magazine.capacity) * 0.65 + (1.0 - magazine.feed_stability) * 8.0;
    let tolerance = 0.18 + magazine.feed_stability * 0.60 + design.spring_return * 0.22;
    Ok(ActionBake {
        retreat_ticks: retreat.round() as u8,
        return_ticks: returning.round() as u8,
        reload_ticks: reload.round() as u16,
        capacity: magazine.capacity,
        feed_tolerance: quantize(tolerance),
    })
}

pub fn validate_bake(bake: &WeaponBake) -> Result<(), BakeError> {
    validate_parts(&bake.parts)?;
    if bake.source_format_version != ASSET_FORMAT_VERSION {
        return Err(BakeError::Range("bake version"));
    }
    for (label, value) in [
        ("heat per shot", bake.heat_per_shot),
        ("cooling per second", bake.cooling_per_second),
        ("wear per shot", bake.wear_per_shot),
    ] {
        unit(label, value)?;
    }
    if !(0.1..=1.0).contains(&bake.heat_limit) {
        return Err(BakeError::Range("heat limit"));
    }
    if bake
        .wear_by_heat
        .iter()
        .any(|point| !(1.0..=3.0).contains(point))
    {
        return Err(BakeError::Range("heat wear curve"));
    }
    if !(1.0..=100.0).contains(&bake.projectile_speed) || !(1..=100).contains(&bake.damage) {
        return Err(BakeError::Range("projectile properties"));
    }
    if !(0.5..=20.0).contains(&bake.rounds_per_second) {
        return Err(BakeError::Range("rounds per second"));
    }
    let action = &bake.action;
    if !(2..=12).contains(&action.retreat_ticks) || !(2..=12).contains(&action.return_ticks) {
        return Err(BakeError::Range("carrier cycle duration"));
    }
    if !(60..=120).contains(&action.reload_ticks) || !(1..=40).contains(&action.capacity) {
        return Err(BakeError::Range("magazine settings"));
    }
    unit("feed tolerance", action.feed_tolerance)?;
    Ok(())
}

fn unit(description: &'static str, value: f32) -> Result<(), BakeError> {
    if (0.0..=1.0).contains(&value) {
        Ok(())
    } else {
        Err(BakeError::Range(description))
    }
}

fn quantize(value: f32) -> f32 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_core::FeedPattern;

    #[test]
    fn material_changes_baked_heat_and_wear() {
        let mut design = training_design();
        let initial = bake(&design).unwrap();
        assert_eq!(initial, bake(&design).unwrap());
        assert!(initial.wear_per_shot > 0.0);
        design.parts[1].material.thermal_mass = 1.0;
        design.parts[1].material.wear_resistance = 1.0;
        let changed = bake(&design).unwrap();
        assert!(changed.heat_per_shot < initial.heat_per_shot);
        assert!(changed.wear_per_shot < initial.wear_per_shot);
        validate_bake(&changed).unwrap();
        design.ammunition.impulse = f32::NAN;
        assert!(bake(&design).is_err());
    }

    #[test]
    fn action_parts_control_cycle_timing_and_magazine_fit() {
        let mut design = training_design();
        let original = bake(&design).unwrap().action;
        design.action.magwell = FeedPattern::Flux;
        assert!(matches!(
            bake(&design),
            Err(BakeError::IncompatibleFeed { .. })
        ));
        design.action.magazine.pattern = FeedPattern::Flux;
        design.action.magazine.capacity = 35;
        design.action.magazine.feed_stability = 0.6;
        design.action.carrier_response = 0.3;
        design.action.spring_return = 0.35;
        let revised = bake(&design).unwrap();
        validate_bake(&revised).unwrap();
        assert_eq!(revised.action.capacity, 35);
        assert!(revised.action.retreat_ticks > original.retreat_ticks);
        assert!(revised.action.return_ticks > original.return_ticks);
        assert!(revised.action.reload_ticks > original.reload_ticks);
        assert!(revised.action.feed_tolerance < original.feed_tolerance);
    }

    #[test]
    fn modeled_part_bulk_changes_its_simulated_action_timing() {
        let mut design = training_design();
        let initial = bake(&design).unwrap();
        assert_eq!(design.parts[2].role, PartRole::Carrier);
        design.parts[2].size = [2.0; 3];
        let larger_carrier = bake(&design).unwrap();
        assert!(larger_carrier.action.retreat_ticks > initial.action.retreat_ticks);

        assert_eq!(design.parts[3].role, PartRole::Spring);
        design.parts[3].size = [2.0; 3];
        let larger_spring = bake(&design).unwrap();
        assert!(larger_spring.action.return_ticks > larger_carrier.action.return_ticks);
    }

    #[test]
    fn geometry_and_missing_roles_are_checked_on_both_sides_of_the_bake() {
        let mut design = training_design();
        let mut saved = bake(&design).unwrap();
        assert_eq!(design.parts, saved.parts);
        saved.parts[0].position[0] = f32::NAN;
        assert!(validate_bake(&saved).is_err());
        design.parts[0].shape = PartShape::Mesh(vec![[0.; 3]; 4]);
        assert!(bake(&design).is_err());
        design.parts[0].shape = PartShape::Block;
        design.parts.retain(|part| part.role != PartRole::Spring);
        assert!(matches!(
            bake(&design),
            Err(BakeError::Missing("Return spring"))
        ));
    }
}
