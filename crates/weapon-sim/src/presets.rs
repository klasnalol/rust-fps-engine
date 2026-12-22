//! Complete, editable game-art platforms built from abstract model units.
//!
//! These silhouettes are fictional visual presets, not engineering models. All
//! material properties come from the fictional [`Finish`] presets.

use Finish::{Alloy, Ceramic, Composite, Copper, Flux, Polymer};
use PartRole::{Attachment, Barrel, Carrier, Magazine, Magwell, Receiver, Spring};
use PartShape::{Bevel, Block, Coil, Cylinder, Wedge};
use engine_core::{
    ActionDesign, AmmunitionDesign, FeedPattern, Finish, MagazineDesign, ModelPart, PartRole,
    PartShape, WeaponDesign,
};

const AR_METAL: [u8; 3] = [65, 73, 81];
const AR_POLYMER: [u8; 3] = [42, 49, 54];
const AR_DETAIL: [u8; 3] = [100, 112, 120];
const AK_METAL: [u8; 3] = [55, 61, 63];
const AK_DETAIL: [u8; 3] = [86, 94, 94];
const AK_MAGAZINE: [u8; 3] = [68, 62, 53];
const WOOD: [u8; 3] = [130, 75, 42];
const WOOD_LIGHT: [u8; 3] = [157, 91, 48];

/// An AR-15-inspired, straight-magazine platform with a rail-heavy silhouette.
pub fn ar15_platform() -> WeaponDesign {
    let p = ModelPart::new;
    let mut parts = vec![
        tinted(
            p(
                "AR upper receiver",
                Receiver,
                Bevel,
                [0.0, 0.18, -0.20],
                [0.78, 0.48, 1.85],
                Alloy,
            ),
            AR_METAL,
        ),
        tinted(
            p(
                "AR lower receiver",
                Receiver,
                Bevel,
                [0.0, -0.18, -0.35],
                [0.72, 0.38, 1.15],
                Alloy,
            ),
            AR_METAL,
        ),
        tinted(
            p(
                "AR rear receiver lug",
                Receiver,
                Block,
                [0.0, 0.02, -1.08],
                [0.62, 0.40, 0.25],
                Composite,
            ),
            AR_POLYMER,
        ),
        tinted(
            p(
                "AR free-float handguard",
                Barrel,
                Bevel,
                [0.0, 0.17, 1.22],
                [0.72, 0.62, 1.45],
                Composite,
            ),
            AR_POLYMER,
        ),
        tinted(
            p(
                "AR pencil barrel",
                Barrel,
                Cylinder,
                [0.0, 0.20, 2.43],
                [0.20, 0.20, 1.25],
                Alloy,
            ),
            AR_DETAIL,
        ),
        tinted(
            p(
                "AR muzzle collar",
                Barrel,
                Cylinder,
                [0.0, 0.20, 3.13],
                [0.32, 0.32, 0.28],
                Alloy,
            ),
            AR_METAL,
        ),
        p(
            "AR muzzle accent",
            Barrel,
            Cylinder,
            [0.0, 0.20, 3.29],
            [0.25, 0.25, 0.06],
            Flux,
        ),
        tinted(
            p(
                "AR sliding carrier",
                Carrier,
                Bevel,
                [0.0, 0.40, -0.25],
                [0.42, 0.20, 0.75],
                Copper,
            ),
            AR_DETAIL,
        ),
        tinted(
            p(
                "AR charging handle",
                Carrier,
                Block,
                [0.0, 0.43, -1.10],
                [0.86, 0.12, 0.18],
                Composite,
            ),
            AR_POLYMER,
        ),
        tinted(
            p(
                "AR carrier inspection panel",
                Carrier,
                Block,
                [0.40, 0.17, -0.12],
                [0.05, 0.17, 0.55],
                Ceramic,
            ),
            AR_DETAIL,
        ),
        p(
            "AR exposed return coil",
            Spring,
            Coil,
            [0.0, 0.18, -1.43],
            [0.34, 0.34, 1.00],
            Copper,
        ),
        tinted(
            p(
                "AR buffer sleeve",
                Attachment,
                Cylinder,
                [0.0, 0.18, -1.43],
                [0.24, 0.24, 1.12],
                Alloy,
            ),
            AR_METAL,
        ),
        tinted(
            p(
                "AR adjustable stock",
                Attachment,
                Bevel,
                [0.0, 0.01, -2.12],
                [0.70, 0.70, 0.90],
                Polymer,
            ),
            AR_POLYMER,
        ),
        tinted(
            p(
                "AR stock cheek rest",
                Attachment,
                Bevel,
                [0.0, 0.40, -2.06],
                [0.58, 0.16, 0.70],
                Polymer,
            ),
            AR_POLYMER,
        ),
        tinted(
            p(
                "AR stock butt pad",
                Attachment,
                Bevel,
                [0.0, -0.01, -2.62],
                [0.76, 0.86, 0.16],
                Polymer,
            ),
            AR_POLYMER,
        ),
        tinted(
            p(
                "AR flared magwell",
                Magwell,
                Wedge,
                [0.0, -0.42, 0.32],
                [0.74, 0.45, 0.74],
                Alloy,
            ),
            AR_METAL,
        ),
        angled_x(
            tinted(
                p(
                    "AR straight magazine",
                    Magazine,
                    Bevel,
                    [0.0, -1.00, 0.32],
                    [0.52, 0.82, 0.56],
                    Composite,
                ),
                AR_POLYMER,
            ),
            -4.0,
        ),
        angled_x(
            tinted(
                p(
                    "AR magazine baseplate",
                    Magazine,
                    Bevel,
                    [0.0, -1.43, 0.35],
                    [0.61, 0.12, 0.64],
                    Polymer,
                ),
                AR_METAL,
            ),
            -4.0,
        ),
        angled_x(
            tinted(
                p(
                    "AR swept grip",
                    Attachment,
                    Bevel,
                    [0.0, -0.84, -0.68],
                    [0.43, 0.90, 0.48],
                    Polymer,
                ),
                AR_POLYMER,
            ),
            18.0,
        ),
        tinted(
            p(
                "AR trigger guard lower",
                Attachment,
                Block,
                [0.0, -0.53, -0.40],
                [0.46, 0.08, 0.54],
                Alloy,
            ),
            AR_METAL,
        ),
        tinted(
            p(
                "AR continuous top rail",
                Attachment,
                Block,
                [0.0, 0.52, 0.25],
                [0.38, 0.10, 2.80],
                Alloy,
            ),
            AR_METAL,
        ),
        tinted(
            p(
                "AR rear sight",
                Attachment,
                Block,
                [0.0, 0.70, -0.85],
                [0.42, 0.28, 0.18],
                Alloy,
            ),
            AR_METAL,
        ),
        p(
            "AR rear sight aperture",
            Attachment,
            Cylinder,
            [0.0, 0.80, -0.85],
            [0.17, 0.17, 0.12],
            Flux,
        ),
        tinted(
            p(
                "AR front sight",
                Attachment,
                Wedge,
                [0.0, 0.65, 1.62],
                [0.24, 0.38, 0.22],
                Alloy,
            ),
            AR_METAL,
        ),
        p(
            "AR front sight dot",
            Attachment,
            Block,
            [0.0, 0.88, 1.62],
            [0.08, 0.13, 0.08],
            Flux,
        ),
        tinted(
            p(
                "AR left accessory rail",
                Attachment,
                Block,
                [-0.41, 0.17, 1.23],
                [0.10, 0.18, 0.88],
                Alloy,
            ),
            AR_METAL,
        ),
        tinted(
            p(
                "AR right accessory rail",
                Attachment,
                Block,
                [0.41, 0.17, 1.23],
                [0.10, 0.18, 0.88],
                Alloy,
            ),
            AR_METAL,
        ),
        tinted(
            p(
                "AR left handguard inset",
                Attachment,
                Block,
                [-0.37, 0.34, 1.23],
                [0.05, 0.09, 0.72],
                Ceramic,
            ),
            AR_DETAIL,
        ),
        tinted(
            p(
                "AR right handguard inset",
                Attachment,
                Block,
                [0.37, 0.34, 1.23],
                [0.05, 0.09, 0.72],
                Ceramic,
            ),
            AR_DETAIL,
        ),
        angled_y(
            tinted(
                p(
                    "AR side assist button",
                    Attachment,
                    Cylinder,
                    [0.45, 0.16, -0.72],
                    [0.18, 0.18, 0.22],
                    Alloy,
                ),
                AR_DETAIL,
            ),
            90.0,
        ),
    ];

    for (index, z) in [-0.65, -0.15, 0.35, 0.85, 1.35].into_iter().enumerate() {
        parts.push(tinted(
            p(
                &format!("AR rail lug {}", index + 1),
                Attachment,
                Block,
                [0.0, 0.60, z],
                [0.46, 0.09, 0.13],
                Alloy,
            ),
            AR_DETAIL,
        ));
    }

    WeaponDesign {
        name: "AR-15 Northstar".into(),
        parts,
        ammunition: AmmunitionDesign {
            name: "Northstar pulse".into(),
            impulse: 0.52,
            heat: 0.43,
            abrasion: 0.38,
        },
        rounds_per_second: 10.5,
        action: ActionDesign {
            carrier_response: 0.88,
            spring_return: 0.78,
            magwell: FeedPattern::Arc,
            magazine: MagazineDesign {
                pattern: FeedPattern::Arc,
                capacity: 30,
                feed_stability: 0.84,
            },
        },
    }
}

/// An AK-inspired platform with amberwood furniture and a faceted curved magazine.
pub fn ak_platform() -> WeaponDesign {
    let p = ModelPart::new;
    let parts = vec![
        tinted(
            p(
                "AK stamped receiver",
                Receiver,
                Bevel,
                [0.0, 0.0, -0.30],
                [0.84, 0.58, 1.70],
                Alloy,
            ),
            AK_METAL,
        ),
        tinted(
            p(
                "AK rounded top cover",
                Receiver,
                Bevel,
                [0.0, 0.38, -0.30],
                [0.74, 0.24, 1.50],
                Alloy,
            ),
            AK_DETAIL,
        ),
        tinted(
            p(
                "AK rear trunnion",
                Receiver,
                Block,
                [0.0, 0.02, -1.16],
                [0.70, 0.55, 0.28],
                Alloy,
            ),
            AK_METAL,
        ),
        tinted(
            p(
                "AK long barrel",
                Barrel,
                Cylinder,
                [0.0, 0.22, 1.92],
                [0.20, 0.20, 2.18],
                Alloy,
            ),
            AK_DETAIL,
        ),
        tinted(
            p(
                "AK slant-style muzzle",
                Barrel,
                Wedge,
                [0.0, 0.22, 3.08],
                [0.30, 0.30, 0.34],
                Alloy,
            ),
            AK_METAL,
        ),
        tinted(
            p(
                "AK front barrel band",
                Barrel,
                Cylinder,
                [0.0, 0.22, 2.63],
                [0.32, 0.32, 0.18],
                Alloy,
            ),
            AK_METAL,
        ),
        tinted(
            p(
                "AK raised gas tube",
                Barrel,
                Cylinder,
                [0.0, 0.55, 1.14],
                [0.30, 0.30, 1.40],
                Alloy,
            ),
            AK_METAL,
        ),
        tinted(
            p(
                "AK gas block",
                Attachment,
                Wedge,
                [0.0, 0.43, 1.91],
                [0.40, 0.62, 0.36],
                Alloy,
            ),
            AK_DETAIL,
        ),
        tinted(
            p(
                "AK sliding carrier",
                Carrier,
                Bevel,
                [0.18, 0.32, -0.18],
                [0.48, 0.20, 0.90],
                Copper,
            ),
            AK_DETAIL,
        ),
        tinted(
            p(
                "AK charging handle",
                Carrier,
                Block,
                [0.52, 0.34, -0.04],
                [0.34, 0.14, 0.16],
                Alloy,
            ),
            AK_METAL,
        ),
        p(
            "AK return coil",
            Spring,
            Coil,
            [0.0, 0.34, -0.79],
            [0.25, 0.25, 0.84],
            Copper,
        ),
        tinted(
            p(
                "AK magazine socket",
                Magwell,
                Wedge,
                [0.0, -0.35, 0.27],
                [0.76, 0.34, 0.74],
                Alloy,
            ),
            AK_METAL,
        ),
        magazine_segment(
            "AK curved magazine upper",
            [0.0, -0.67, 0.30],
            [0.53, 0.40, 0.58],
            -8.0,
        ),
        magazine_segment(
            "AK curved magazine second",
            [0.0, -0.98, 0.38],
            [0.53, 0.40, 0.56],
            -16.0,
        ),
        magazine_segment(
            "AK curved magazine middle",
            [0.0, -1.26, 0.53],
            [0.51, 0.40, 0.54],
            -25.0,
        ),
        magazine_segment(
            "AK curved magazine fourth",
            [0.0, -1.48, 0.75],
            [0.49, 0.38, 0.52],
            -34.0,
        ),
        magazine_segment(
            "AK curved magazine lower",
            [0.0, -1.62, 1.00],
            [0.47, 0.34, 0.50],
            -43.0,
        ),
        angled_x(
            tinted(
                p(
                    "AK curved magazine heel",
                    Magazine,
                    Bevel,
                    [0.0, -1.73, 1.24],
                    [0.57, 0.12, 0.58],
                    Polymer,
                ),
                AK_METAL,
            ),
            -43.0,
        ),
        angled_x(
            tinted(
                p(
                    "AK amberwood stock",
                    Attachment,
                    Bevel,
                    [0.0, -0.03, -1.66],
                    [0.68, 0.72, 1.08],
                    Composite,
                ),
                WOOD,
            ),
            -4.0,
        ),
        angled_x(
            tinted(
                p(
                    "AK amberwood butt pad",
                    Attachment,
                    Bevel,
                    [0.0, -0.09, -2.24],
                    [0.72, 0.82, 0.16],
                    Polymer,
                ),
                AK_METAL,
            ),
            -4.0,
        ),
        tinted(
            p(
                "AK amberwood upper handguard",
                Attachment,
                Cylinder,
                [0.0, 0.48, 1.10],
                [0.48, 0.38, 0.82],
                Composite,
            ),
            WOOD_LIGHT,
        ),
        tinted(
            p(
                "AK amberwood lower handguard",
                Attachment,
                Bevel,
                [0.0, 0.05, 1.08],
                [0.70, 0.52, 0.86],
                Composite,
            ),
            WOOD,
        ),
        tinted(
            p(
                "AK rear handguard band",
                Attachment,
                Bevel,
                [0.0, 0.09, 0.69],
                [0.74, 0.57, 0.10],
                Alloy,
            ),
            AK_METAL,
        ),
        tinted(
            p(
                "AK front handguard band",
                Attachment,
                Bevel,
                [0.0, 0.09, 1.47],
                [0.74, 0.57, 0.10],
                Alloy,
            ),
            AK_METAL,
        ),
        angled_x(
            tinted(
                p(
                    "AK amberwood grip",
                    Attachment,
                    Bevel,
                    [0.0, -0.73, -0.72],
                    [0.43, 0.82, 0.45],
                    Composite,
                ),
                WOOD_LIGHT,
            ),
            24.0,
        ),
        tinted(
            p(
                "AK rear sight leaf",
                Attachment,
                Wedge,
                [0.0, 0.63, 0.50],
                [0.38, 0.26, 0.34],
                Alloy,
            ),
            AK_DETAIL,
        ),
        p(
            "AK rear sight marker",
            Attachment,
            Block,
            [0.0, 0.78, 0.48],
            [0.17, 0.08, 0.10],
            Ceramic,
        ),
        tinted(
            p(
                "AK front sight tower",
                Attachment,
                Block,
                [0.0, 0.49, 2.59],
                [0.34, 0.54, 0.22],
                Alloy,
            ),
            AK_METAL,
        ),
        tinted(
            p(
                "AK front sight left ear",
                Attachment,
                Block,
                [-0.13, 0.82, 2.59],
                [0.08, 0.30, 0.10],
                Alloy,
            ),
            AK_METAL,
        ),
        tinted(
            p(
                "AK front sight right ear",
                Attachment,
                Block,
                [0.13, 0.82, 2.59],
                [0.08, 0.30, 0.10],
                Alloy,
            ),
            AK_METAL,
        ),
        p(
            "AK front sight insert",
            Attachment,
            Block,
            [0.0, 0.83, 2.59],
            [0.07, 0.20, 0.07],
            Ceramic,
        ),
        tinted(
            p(
                "AK under-barrel rod",
                Attachment,
                Cylinder,
                [0.0, -0.03, 1.93],
                [0.08, 0.08, 1.60],
                Copper,
            ),
            AK_DETAIL,
        ),
    ];

    WeaponDesign {
        name: "AK Emberline".into(),
        parts,
        ammunition: AmmunitionDesign {
            name: "Emberline charge".into(),
            impulse: 0.64,
            heat: 0.58,
            abrasion: 0.48,
        },
        rounds_per_second: 8.5,
        action: ActionDesign {
            carrier_response: 0.70,
            spring_return: 0.64,
            magwell: FeedPattern::Flux,
            magazine: MagazineDesign {
                pattern: FeedPattern::Flux,
                capacity: 28,
                feed_stability: 0.76,
            },
        },
    }
}

fn magazine_segment(name: &str, position: [f32; 3], size: [f32; 3], angle: f32) -> ModelPart {
    angled_x(
        tinted(
            ModelPart::new(name, Magazine, Bevel, position, size, Composite),
            AK_MAGAZINE,
        ),
        angle,
    )
}

fn tinted(mut part: ModelPart, tint: [u8; 3]) -> ModelPart {
    part.tint = tint;
    part
}

fn angled_x(mut part: ModelPart, degrees: f32) -> ModelPart {
    part.rotation[0] = degrees;
    part
}

fn angled_y(mut part: ModelPart, degrees: f32) -> ModelPart {
    part.rotation[1] = degrees;
    part
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bake, validate_bake, validate_parts};

    type Geometry = (PartRole, PartShape, [f32; 3], [f32; 3], [f32; 3]);

    fn validate_platform(design: &WeaponDesign) {
        assert!(!design.name.trim().is_empty());
        validate_parts(&design.parts).unwrap();
        for role in PartRole::REQUIRED {
            assert!(design.parts.iter().any(|part| part.role == role));
        }
        assert!(design.parts.iter().all(|part| {
            Finish::ALL.into_iter().any(|finish| {
                let (preset, _) = finish.properties();
                preset.material == part.material.material
            })
        }));

        let baked = bake(design).unwrap();
        validate_bake(&baked).unwrap();
        assert_eq!(baked.design_name, design.name);
        assert_eq!(baked.parts, design.parts);
    }

    #[test]
    fn ar15_platform_bakes_and_validates() {
        let design = ar15_platform();
        validate_platform(&design);
        assert_eq!(design.action.magwell, design.action.magazine.pattern);
        assert!(
            design
                .parts
                .iter()
                .any(|part| part.name == "AR adjustable stock")
        );
        assert!(
            design
                .parts
                .iter()
                .any(|part| part.name == "AR continuous top rail")
        );
    }

    #[test]
    fn ak_platform_bakes_and_validates() {
        let design = ak_platform();
        validate_platform(&design);
        assert_eq!(design.action.magwell, design.action.magazine.pattern);

        let segments: Vec<_> = design
            .parts
            .iter()
            .filter(|part| {
                part.name.starts_with("AK curved magazine ")
                    && part.name != "AK curved magazine heel"
            })
            .collect();
        assert_eq!(segments.len(), 5);
        assert!(segments.windows(2).all(|pair| {
            pair[1].position[2] > pair[0].position[2] && pair[1].rotation[0] < pair[0].rotation[0]
        }));
        assert!(design.parts.iter().any(|part| part.tint == WOOD));
    }

    #[test]
    fn platforms_have_distinct_names_and_geometry() {
        let ar = ar15_platform();
        let ak = ak_platform();
        assert_ne!(ar.name, ak.name);

        fn geometry(design: &WeaponDesign) -> Vec<Geometry> {
            design
                .parts
                .iter()
                .map(|part| {
                    (
                        part.role,
                        part.shape.clone(),
                        part.position,
                        part.rotation,
                        part.size,
                    )
                })
                .collect()
        }

        assert_ne!(geometry(&ar), geometry(&ak));
    }
}
