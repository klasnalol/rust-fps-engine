use serde::{Deserialize, Serialize};
use thiserror::Error;

mod model;
pub use model::*;

pub const ASSET_FORMAT_VERSION: u32 = 1;

pub fn default_map_path() -> std::path::PathBuf {
    let relative = std::path::PathBuf::from("examples/arena.map.ron");
    if relative.is_file() {
        return relative;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|directory| directory.join(&relative)))
        .filter(|path| path.is_file())
        .unwrap_or(relative)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AssetFile<T> {
    pub format: String,
    pub version: u32,
    pub asset: T,
}

impl<T> AssetFile<T> {
    pub fn new(format: impl Into<String>, asset: T) -> Self {
        Self {
            format: format.into(),
            version: ASSET_FORMAT_VERSION,
            asset,
        }
    }
}

#[derive(Debug, Error)]
pub enum AssetError {
    #[error("could not read asset: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid RON asset: {0}")]
    Decode(#[from] ron::error::SpannedError),
    #[error("unsupported asset format `{0}`")]
    UnsupportedFormat(String),
    #[error("asset version {found} is unsupported (this build supports version {supported})")]
    UnsupportedVersion { found: u32, supported: u32 },
}

pub fn load_asset<T: for<'de> Deserialize<'de>>(
    path: impl AsRef<std::path::Path>,
    expected_format: &str,
) -> Result<T, AssetError> {
    let contents = std::fs::read_to_string(path)?;
    let file: AssetFile<T> = ron::from_str(&contents)?;
    if file.format != expected_format {
        return Err(AssetError::UnsupportedFormat(file.format));
    }
    if file.version != ASSET_FORMAT_VERSION {
        return Err(AssetError::UnsupportedVersion {
            found: file.version,
            supported: ASSET_FORMAT_VERSION,
        });
    }
    Ok(file.asset)
}

pub fn save_asset<T: Serialize>(
    path: impl AsRef<std::path::Path>,
    format: &str,
    asset: &T,
) -> Result<(), AssetError> {
    let file = AssetFile::new(format, asset);
    let contents = ron::ser::to_string_pretty(&file, ron::ser::PrettyConfig::default())
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    std::fs::write(path, contents)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MapDocument {
    pub name: String,
    pub spawn_points: Vec<[f32; 3]>,
    pub entities: Vec<MapEntity>,
    pub imported_models: Vec<ImportedModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MapEntity {
    pub name: String,
    pub kind: EntityKind,
    pub position: [f32; 3],
    #[serde(default)]
    pub size: Option<[f32; 3]>,
    #[serde(default)]
    pub color: Option<[f32; 3]>,
}

impl MapEntity {
    pub fn block_size(&self) -> [f32; 3] {
        self.size.unwrap_or([1.0; 3])
    }
}

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum EntityKind {
    Static,
    Spawn,
    AiStart,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImportedModel {
    pub source: String,
    pub position: [f32; 3],
    pub scale: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(try_from = "model::DesignSource")]
pub struct WeaponDesign {
    pub name: String,
    pub parts: Vec<ModelPart>,
    pub ammunition: AmmunitionDesign,
    pub rounds_per_second: f32,
    #[serde(default)]
    pub action: ActionDesign,
}

/// Fictional performance controls for a modular launcher.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActionDesign {
    pub carrier_response: f32,
    pub spring_return: f32,
    pub magwell: FeedPattern,
    pub magazine: MagazineDesign,
}

impl Default for ActionDesign {
    fn default() -> Self {
        Self {
            carrier_response: 0.85,
            spring_return: 0.70,
            magwell: FeedPattern::Arc,
            magazine: MagazineDesign {
                pattern: FeedPattern::Arc,
                capacity: 20,
                feed_stability: 0.80,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum FeedPattern {
    #[default]
    Arc,
    Flux,
}

impl std::fmt::Display for FeedPattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Arc => "Arc",
            Self::Flux => "Flux",
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MagazineDesign {
    pub pattern: FeedPattern,
    pub capacity: u8,
    pub feed_stability: f32,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum ActionPhase {
    #[default]
    Ready,
    Cycling,
    Reloading,
    Empty,
    Stalled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MaterialPart {
    pub material: String,
    pub thermal_mass: f32,
    pub cooling: f32,
    pub wear_resistance: f32,
    pub heat_tolerance: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AmmunitionDesign {
    pub name: String,
    pub impulse: f32,
    pub heat: f32,
    pub abrasion: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WeaponBake {
    pub design_name: String,
    #[serde(default = "starter_parts")]
    pub parts: Vec<ModelPart>,
    pub projectile_speed: f32,
    pub damage: u16,
    pub rounds_per_second: f32,
    pub heat_per_shot: f32,
    pub cooling_per_second: f32,
    pub wear_per_shot: f32,
    #[serde(default = "default_wear_curve")]
    pub wear_by_heat: [f32; 5],
    pub heat_limit: f32,
    pub source_format_version: u32,
    #[serde(default)]
    pub action: ActionBake,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActionBake {
    pub retreat_ticks: u8,
    pub return_ticks: u8,
    pub reload_ticks: u16,
    pub capacity: u8,
    pub feed_tolerance: f32,
}

impl Default for ActionBake {
    fn default() -> Self {
        Self {
            retreat_ticks: 3,
            return_ticks: 4,
            reload_ticks: 83,
            capacity: 20,
            feed_tolerance: 0.814,
        }
    }
}

fn default_wear_curve() -> [f32; 5] {
    [1.0; 5]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NodeGraph {
    pub name: String,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GraphNode {
    pub id: u32,
    pub kind: NodeKind,
    #[serde(default)]
    pub editor_position: Option<[f32; 2]>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum NodeKind {
    Start,
    SetAiAggression { value: f32 },
    SetWeaponHeat { value: f32 },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GraphEdge {
    pub from: u32,
    pub to: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_asset_round_trips_and_checks_its_format() {
        let path = std::env::temp_dir().join(format!("fps-map-{}.ron", std::process::id()));
        let map = MapDocument {
            name: "test".into(),
            spawn_points: vec![[1.0, 2.0, 3.0]],
            entities: vec![],
            imported_models: vec![],
        };
        save_asset(&path, "fps-map", &map).expect("save map");
        let loaded = load_asset::<MapDocument>(&path, "fps-map").expect("load map");
        assert_eq!(loaded, map);
        assert!(matches!(
            load_asset::<MapDocument>(&path, "wrong-format"),
            Err(AssetError::UnsupportedFormat(_))
        ));
        std::fs::remove_file(path).expect("remove temporary map");
    }

    #[test]
    fn existing_weapon_assets_use_the_default_action_when_missing() {
        let design: WeaponDesign = ron::from_str(r#"(
            name: "Saved design",
            barrel: (material: "Foam alloy", thermal_mass: 0.6, cooling: 0.4, wear_resistance: 0.8, heat_tolerance: 0.7),
            receiver: (material: "Ceramite", thermal_mass: 0.5, cooling: 0.5, wear_resistance: 0.7, heat_tolerance: 0.6),
            ammunition: (name: "Arc cell", impulse: 0.5, heat: 0.5, abrasion: 0.3),
            rounds_per_second: 8.0,
        )"#).unwrap();
        let bake: WeaponBake = ron::from_str(
            r#"(
            design_name: "Saved design", projectile_speed: 40.0, damage: 27,
            rounds_per_second: 8.0, heat_per_shot: 0.08, cooling_per_second: 0.15,
            wear_per_shot: 0.002, heat_limit: 0.75, source_format_version: 1,
        )"#,
        )
        .unwrap();
        assert_eq!(design.parts[1].material.material, "Foam alloy");
        assert_eq!(design.parts[0].material.material, "Ceramite");
        assert_eq!(bake.parts, starter_parts());
        assert_eq!(design.action, ActionDesign::default());
        assert_eq!(bake.action, ActionBake::default());
    }
}
