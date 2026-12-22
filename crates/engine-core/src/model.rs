//! Editable game geometry. Coordinates are in model space, with +Y up and +Z forward.
use crate::{ActionDesign, AmmunitionDesign, MaterialPart, WeaponDesign};
use serde::{Deserialize, Serialize};

pub const MAX_PARTS: usize = 48;
pub const MAX_MESH_VERTICES: usize = 30_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum PartRole {
    Receiver,
    Barrel,
    Carrier,
    Spring,
    Magwell,
    Magazine,
    Attachment,
}

impl PartRole {
    pub const REQUIRED: [Self; 6] = [
        Self::Receiver,
        Self::Barrel,
        Self::Carrier,
        Self::Spring,
        Self::Magwell,
        Self::Magazine,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Receiver => "Receiver",
            Self::Barrel => "Barrel",
            Self::Carrier => "Bolt carrier",
            Self::Spring => "Return spring",
            Self::Magwell => "Magwell",
            Self::Magazine => "Magazine",
            Self::Attachment => "Attachment",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum PartShape {
    Block,
    Bevel,
    Cylinder,
    Wedge,
    Coil,
    /// A triangle list, normalized into the unit box on import.
    Mesh(Vec<[f32; 3]>),
}

impl PartShape {
    pub const BUILT_INS: [Self; 5] = [
        Self::Block,
        Self::Bevel,
        Self::Cylinder,
        Self::Wedge,
        Self::Coil,
    ];
    pub fn label(&self) -> &'static str {
        match self {
            Self::Block => "Block",
            Self::Bevel => "Bevel",
            Self::Cylinder => "Cylinder",
            Self::Wedge => "Wedge",
            Self::Coil => "Coil",
            Self::Mesh(_) => "Imported mesh",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelPart {
    pub name: String,
    pub role: PartRole,
    pub shape: PartShape,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub size: [f32; 3],
    pub tint: [u8; 3],
    pub material: MaterialPart,
}

#[derive(Debug, Clone, Copy)]
pub enum Finish {
    Alloy,
    Ceramic,
    Polymer,
    Composite,
    Copper,
    Flux,
}

impl Finish {
    pub const ALL: [Self; 6] = [
        Self::Alloy,
        Self::Ceramic,
        Self::Polymer,
        Self::Composite,
        Self::Copper,
        Self::Flux,
    ];
    pub fn properties(self) -> (MaterialPart, [u8; 3]) {
        // Fictional material presets. The palette is independent of simulation properties.
        let (name, color, thermal_mass, cooling, wear_resistance, heat_tolerance) = match self {
            Self::Alloy => ("Foam alloy", [104, 142, 166], 0.45, 0.65, 0.62, 0.55),
            Self::Ceramic => ("Ceramite", [216, 225, 216], 0.65, 0.45, 0.72, 0.70),
            Self::Polymer => ("Flex polymer", [51, 66, 80], 0.25, 0.58, 0.36, 0.40),
            Self::Composite => ("Carbon weave", [71, 91, 116], 0.37, 0.76, 0.68, 0.58),
            Self::Copper => ("Sun alloy", [239, 155, 58], 0.73, 0.79, 0.48, 0.65),
            Self::Flux => ("Flux glass", [38, 227, 195], 0.34, 0.41, 0.84, 0.82),
        };
        (
            MaterialPart {
                material: name.into(),
                thermal_mass,
                cooling,
                wear_resistance,
                heat_tolerance,
            },
            color,
        )
    }
}

impl ModelPart {
    pub fn new(
        name: &str,
        role: PartRole,
        shape: PartShape,
        position: [f32; 3],
        size: [f32; 3],
        finish: Finish,
    ) -> Self {
        let (material, tint) = finish.properties();
        Self {
            name: name.into(),
            role,
            shape,
            position,
            rotation: [0.0; 3],
            size,
            tint,
            material,
        }
    }
}

/// A cutaway starter model. Each entry is an independent, editable scene object.
pub fn starter_parts() -> Vec<ModelPart> {
    use Finish::*;
    use PartRole::*;
    use PartShape::*;
    let p = ModelPart::new;
    let mut parts = vec![
        p(
            "Chassis",
            Receiver,
            Bevel,
            [0., 0., 0.],
            [0.95, 0.53, 2.76],
            Alloy,
        ),
        p(
            "Shroud",
            Barrel,
            Bevel,
            [0., 0.12, 1.63],
            [0.76, 0.64, 0.70],
            Ceramic,
        ),
        p(
            "Slider",
            Carrier,
            Bevel,
            [-0.15, 0.43, 0.26],
            [0.53, 0.30, 0.54],
            Copper,
        ),
        p(
            "Coil",
            Spring,
            Coil,
            [-0.19, 0.43, -0.53],
            [0.30, 0.30, 1.08],
            Copper,
        ),
        p(
            "Cell socket",
            Magwell,
            Bevel,
            [0., -0.36, 0.42],
            [0.78, 0.28, 0.88],
            Ceramic,
        ),
        p(
            "Cell pack",
            Magazine,
            Bevel,
            [0., -0.87, 0.42],
            [0.58, 0.89, 0.62],
            Composite,
        ),
        p(
            "Rear cap",
            Receiver,
            Bevel,
            [0., 0.32, -1.24],
            [0.80, 0.60, 0.34],
            Composite,
        ),
        p(
            "Side rail",
            Receiver,
            Bevel,
            [0.33, 0.36, 0.04],
            [0.16, 0.31, 2.27],
            Polymer,
        ),
        p(
            "Grip",
            Attachment,
            Bevel,
            [0., -0.65, -0.82],
            [0.54, 1.04, 0.56],
            Polymer,
        ),
        p(
            "Muzzle",
            Barrel,
            Cylinder,
            [0., 0.14, 2.21],
            [0.46, 0.46, 0.56],
            Composite,
        ),
        p(
            "Emitter ring",
            Barrel,
            Cylinder,
            [0., 0.14, 2.39],
            [0.54, 0.54, 0.11],
            Flux,
        ),
        p(
            "Cell stripe",
            Magazine,
            Block,
            [-0.294, -0.87, 0.42],
            [0.04, 0.61, 0.10],
            Flux,
        ),
        p(
            "Heel",
            Magazine,
            Bevel,
            [0., -1.30, 0.42],
            [0.67, 0.13, 0.70],
            Polymer,
        ),
        p(
            "Rail",
            Attachment,
            Bevel,
            [0., 0.39, 0.99],
            [0.80, 0.31, 0.64],
            Ceramic,
        ),
        p(
            "Sight",
            Attachment,
            Wedge,
            [0., 0.60, 1.06],
            [0.20, 0.19, 0.34],
            Flux,
        ),
        p(
            "Indicator",
            Carrier,
            Bevel,
            [-0.43, 0.43, 0.26],
            [0.10, 0.16, 0.27],
            Flux,
        ),
    ];
    parts[8].rotation[0] = 14.;
    parts
}

// Legacy projects kept only two material records. Import them into real model parts once.
#[derive(Deserialize)]
pub(crate) struct DesignSource {
    name: String,
    ammunition: AmmunitionDesign,
    rounds_per_second: f32,
    #[serde(default)]
    action: ActionDesign,
    #[serde(default, deserialize_with = "present")]
    parts: Option<Vec<ModelPart>>,
    #[serde(default, deserialize_with = "present")]
    barrel: Option<MaterialPart>,
    #[serde(default, deserialize_with = "present")]
    receiver: Option<MaterialPart>,
}

fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

impl TryFrom<DesignSource> for WeaponDesign {
    type Error = &'static str;
    fn try_from(source: DesignSource) -> Result<Self, Self::Error> {
        let parts = if let Some(parts) = source.parts {
            parts
        } else {
            let mut parts = starter_parts();
            parts[0].material = source.receiver.ok_or("missing receiver or model")?;
            parts[1].material = source.barrel.ok_or("missing barrel or model")?;
            parts
        };
        Ok(Self {
            name: source.name,
            parts,
            ammunition: source.ammunition,
            rounds_per_second: source.rounds_per_second,
            action: source.action,
        })
    }
}
