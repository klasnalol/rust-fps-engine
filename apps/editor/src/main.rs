mod graph_editor;
mod graphics_smoke;
mod map_editor;
mod weapon_preview;
mod weapon_workbench;

use anyhow::{Context, bail};
use clap::Parser;
use eframe::egui;
use engine_core::{
    AssetError, EntityKind, GraphEdge, GraphNode, ImportedModel, MapDocument, MapEntity, NodeGraph,
    NodeKind, WeaponBake, WeaponDesign, load_asset, save_asset,
};
use engine_renderer::GraphicsBackend;
use game_runtime::{AiState, RuntimeWeapon, evaluate_graph};
use graph_editor::GraphEditor;
use graphics_smoke::{GraphicsSmoke, SmokeResult};
use map_editor::{MapEditor, migrate_spawns, sync_spawns};
use mod_runtime::ModHost;
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use weapon_sim::{bake, training_design};
use weapon_workbench::WeaponWorkbench;

#[derive(Parser)]
#[command(about = "Custom FPS engine content editor")]
struct Args {
    #[arg(long, help = "Map document (defaults to examples/arena.map.ron)")]
    map: Option<PathBuf>,
    #[arg(long, hide = true)]
    smoke_graphics: bool,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let map_path = std::path::absolute(args.map.unwrap_or_else(engine_core::default_map_path))?;
    let smoke_result = if args.smoke_graphics {
        load_asset::<MapDocument>(&map_path, "fps-map")
            .with_context(|| format!("Could not load smoke map {}", map_path.display()))?;
        Some(SmokeResult::default())
    } else {
        None
    };
    let mut options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1150.0, 720.0])
            .with_min_inner_size([780.0, 510.0]),
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.instance_descriptor.backends = eframe::wgpu::Backends::from_env()
            .unwrap_or_else(|| GraphicsBackend::preferred_for_current_platform().wgpu_backends());
    }
    let app_smoke_result = smoke_result.clone();
    eframe::run_native(
        "Rust FPS Engine Editor",
        options,
        Box::new(move |_cc| {
            let mut editor = EditorApp::new(map_path);
            if let Some(result) = app_smoke_result {
                editor.tab = Tab::Weapons;
                editor.graphics_smoke = Some(GraphicsSmoke::new(result));
            }
            Ok(Box::new(editor))
        }),
    )?;
    if let Some(result) = smoke_result {
        match result.get() {
            Some(Ok(details)) => println!("{details}"),
            Some(Err(error)) => bail!("{error}"),
            None => bail!("Editor closed before returning a rendered frame."),
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Map,
    Weapons,
    Graph,
    Mods,
}

struct ProjectPaths {
    map: PathBuf,
    design: PathBuf,
    baked: PathBuf,
    graph: PathBuf,
    package: PathBuf,
}

impl ProjectPaths {
    fn new(map: PathBuf) -> Self {
        let filename = map
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("project");
        let stem = filename.strip_suffix(".map.ron").unwrap_or(filename);
        Self {
            design: map.with_file_name(format!("{stem}.weapon.ron")),
            baked: map.with_file_name(format!("{stem}.weapon-bake.ron")),
            graph: map.with_file_name(format!("{stem}.logic.ron")),
            package: map.with_file_name(format!("{stem}.mod.ron")),
            map,
        }
    }
}

struct EditorApp {
    paths: ProjectPaths,
    tab: Tab,
    map: MapDocument,
    map_editor: MapEditor,
    design: WeaponDesign,
    baked: Option<WeaponBake>,
    weapon_workbench: WeaponWorkbench,
    graph: NodeGraph,
    graph_editor: GraphEditor,
    import_path: String,
    wasm_path: String,
    mod_name: String,
    status: String,
    preview: Option<Playtest>,
    graphics_smoke: Option<GraphicsSmoke>,
}

impl EditorApp {
    fn new(map_path: PathBuf) -> Self {
        let paths = ProjectPaths::new(map_path);
        let mut issues = Vec::new();
        let mut map = open_or(&paths.map, "fps-map", sample_map, &mut issues);
        migrate_spawns(&mut map);
        let design = open_or(&paths.design, "fps-weapon", training_design, &mut issues);
        let graph = open_or(&paths.graph, "fps-node-graph", sample_graph, &mut issues);
        let wasm_path = if paths.package.is_file() {
            paths.package.clone()
        } else {
            paths.map.with_file_name("patrol.wat")
        };
        Self {
            paths,
            tab: Tab::Map,
            map,
            map_editor: MapEditor::default(),
            baked: bake(&design).ok(),
            design,
            weapon_workbench: WeaponWorkbench::default(),
            graph,
            graph_editor: GraphEditor::default(),
            import_path: String::new(),
            wasm_path: if wasm_path.is_file() {
                wasm_path.to_string_lossy().into_owned()
            } else {
                String::new()
            },
            mod_name: "Arena logic mod".into(),
            status: issues.into_iter().next().unwrap_or_else(|| "Ready".into()),
            preview: None,
            graphics_smoke: None,
        }
    }

    fn save_project(&mut self) -> anyhow::Result<()> {
        // Check every source before opening it for writing. An incompatible or damaged
        // project can still be previewed using the editor defaults.
        check_source::<MapDocument>(&self.paths.map, "fps-map")?;
        check_source::<WeaponDesign>(&self.paths.design, "fps-weapon")?;
        check_source::<NodeGraph>(&self.paths.graph, "fps-node-graph")?;
        let baked = bake(&self.design)?;
        validate_graph(&self.graph, &baked)?;
        sync_spawns(&mut self.map);
        std::fs::create_dir_all(parent(&self.paths.map))?;
        save_asset(&self.paths.map, "fps-map", &self.map)?;
        save_asset(&self.paths.design, "fps-weapon", &self.design)?;
        save_asset(&self.paths.baked, "fps-weapon-bake", &baked)?;
        save_asset(&self.paths.graph, "fps-node-graph", &self.graph)?;
        self.baked = Some(baked);
        Ok(())
    }

    fn import_gltf(&mut self) -> anyhow::Result<()> {
        let raw_path = self.import_path.trim();
        if raw_path.is_empty() {
            bail!("Enter a .gltf or .glb path.");
        }
        let project_dir = parent(&self.paths.map);
        let stored = scene_assets::import_model(raw_path, project_dir.join("assets"))?;
        let relative = stored.strip_prefix(project_dir).unwrap_or(&stored);
        let source = relative
            .to_str()
            .context("The imported model path is not valid UTF-8.")?
            .replace('\\', "/");
        self.map.imported_models.push(ImportedModel {
            source: source.clone(),
            position: [0.0; 3],
            scale: [1.0; 3],
        });
        self.map_editor
            .select_model(self.map.imported_models.len() - 1);
        self.import_path.clear();
        self.status = format!("Imported {source}");
        Ok(())
    }

    fn package_mod(&mut self) -> anyhow::Result<()> {
        let source = self.wasm_path.trim();
        if source.is_empty() {
            bail!("Enter a mod module path.");
        }
        if std::path::absolute(source)? == self.paths.package {
            bail!("The selected package is already the project's mod asset.");
        }
        std::fs::create_dir_all(parent(&self.paths.package))?;
        ModHost::new()?.package(source, &self.paths.package, self.mod_name.trim())?;
        self.wasm_path = self.paths.package.to_string_lossy().into_owned();
        Ok(())
    }

    fn launch_preview(&mut self) -> anyhow::Result<()> {
        if self.preview.is_some() {
            bail!("A preview is already running.");
        }

        let baked = bake(&self.design)?;
        validate_graph(&self.graph, &baked)?;
        self.baked = Some(baked.clone());

        let files = PreviewFiles::new()?;
        let map_file = files.0.join("arena.map.ron");
        let baked_file = files.0.join("weapon-bake.ron");
        let graph_file = files.0.join("logic.ron");
        let mut map = self.map.clone();
        sync_spawns(&mut map);
        let project_dir = parent(&self.paths.map);
        for model in &mut map.imported_models {
            model.source = project_dir
                .join(&model.source)
                .into_os_string()
                .into_string()
                .map_err(|_| anyhow::anyhow!("The model path is not valid UTF-8."))?;
        }
        save_asset(&map_file, "fps-map", &map)?;
        save_asset(&baked_file, "fps-weapon-bake", &baked)?;
        save_asset(&graph_file, "fps-node-graph", &self.graph)?;

        let mut command = client_command()?;
        command
            .args(["--map"])
            .arg(map_file)
            .args(["--weapon"])
            .arg(baked_file)
            .args(["--graph"])
            .arg(graph_file);
        let selected_mod = self.wasm_path.trim();
        if !selected_mod.is_empty() {
            let path = std::path::absolute(selected_mod)?;
            let host = ModHost::new()?;
            host.load(&path)
                .with_context(|| format!("Could not load {}", path.display()))?;
            command.args(["--mod"]).arg(path);
        }
        let child = command
            .spawn()
            .context("Could not launch the game client")?;
        self.preview = Some(Playtest {
            child,
            _files: files,
        });
        Ok(())
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Save project").clicked() {
                self.status = match self.save_project() {
                    Ok(()) => format!("Saved {}", self.paths.map.display()),
                    Err(error) => format!("Save failed: {error:#}"),
                };
            }
            if self.preview.is_some() {
                if ui.button("Stop preview").clicked() {
                    self.preview = None;
                    self.status = "Preview stopped.".into();
                }
            } else if ui.button("Play 3D").clicked() {
                self.status = match self.launch_preview() {
                    Ok(()) => {
                        "3D preview launched. Click the game window to capture the mouse.".into()
                    }
                    Err(error) => format!("Preview failed: {error:#}"),
                };
            }
            ui.separator();
            for (tab, label) in [
                (Tab::Map, "Map"),
                (Tab::Weapons, "Weapons"),
                (Tab::Graph, "Logic"),
                (Tab::Mods, "Mods"),
            ] {
                ui.selectable_value(&mut self.tab, tab, label);
            }
        });
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            Tab::Map => {
                self.map_editor.inspector(ui, &mut self.map);
                ui.separator();
                ui.label("glTF / GLB path");
                ui.text_edit_singleline(&mut self.import_path);
                if ui.button("Import model").clicked()
                    && let Err(error) = self.import_gltf()
                {
                    self.status = format!("Import failed: {error:#}");
                }
            }
            Tab::Weapons => {
                if self.weapon_workbench.inspector(ui, &mut self.design) {
                    self.baked = None;
                }
                let compatible = self.design.action.magwell == self.design.action.magazine.pattern;
                if ui
                    .add_enabled(compatible, egui::Button::new("Bake weapon"))
                    .clicked()
                {
                    self.status = match bake(&self.design) {
                        Ok(bake) => {
                            self.baked = Some(bake);
                            "Weapon bake ready for playtest.".into()
                        }
                        Err(error) => format!("Bake failed: {error}"),
                    };
                }
            }
            Tab::Graph => {
                self.graph_editor
                    .inspector(ui, &mut self.graph, &mut self.status);
                ui.separator();
                if ui.button("Validate graph").clicked() {
                    self.status = match bake(&self.design)
                        .map_err(anyhow::Error::from)
                        .and_then(|bake| validate_graph(&self.graph, &bake))
                    {
                        Ok(()) => "Match Start graph ran successfully.".into(),
                        Err(error) => format!("Graph failed: {error:#}"),
                    };
                }
            }
            Tab::Mods => {
                ui.label("Wasm module or package path");
                ui.text_edit_singleline(&mut self.wasm_path);
                ui.label("Package name");
                ui.text_edit_singleline(&mut self.mod_name);
                if ui.button("Run one tick").clicked() {
                    let result =
                        ModHost::new().and_then(|host| host.run_tick(self.wasm_path.trim()));
                    self.status = match result {
                        Ok(()) => "Mod loaded and completed its first tick.".into(),
                        Err(error) => format!("Mod rejected or failed: {error}"),
                    };
                }
                if ui.button("Save mod package").clicked() {
                    self.status = match self.package_mod() {
                        Ok(()) => format!("Saved {}", self.paths.package.display()),
                        Err(error) => format!("Package failed: {error:#}"),
                    };
                }
            }
        }
    }
}

impl eframe::App for EditorApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(preview) = &mut self.preview {
            match preview.child.try_wait() {
                Ok(Some(status)) => {
                    self.preview = None;
                    self.status = if status.success() {
                        "Preview closed.".into()
                    } else {
                        format!("The game client exited with {status}. Check the terminal output.")
                    };
                }
                Ok(None) => ui.ctx().request_repaint_after(Duration::from_millis(300)),
                Err(error) => self.status = format!("Preview status check failed: {error}"),
            }
        }
        egui::Panel::top("toolbar")
            .resizable(false)
            .show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status")
            .resizable(false)
            .show(ui, |ui| {
                ui.label(&self.status);
            });
        egui::Panel::left("tools")
            .default_size(310.0)
            .min_size(250.0)
            .resizable(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.inspector(ui));
            });
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Map => self.map_editor.canvas(ui, &mut self.map),
            Tab::Graph => self.graph_editor.canvas(ui, &mut self.graph, &mut self.status),
            Tab::Weapons => {
                if self.weapon_workbench.canvas(ui, &mut self.design, self.baked.as_ref()) {
                    self.baked = None;
                }
            }
            Tab::Mods => {
                ui.heading("Playtest mod");
                ui.label("The selected module or package runs with the playtest. Clear its path to play without it.");
                ui.label(format!("Package destination: {}", self.paths.package.display()));
            }
        });
        if let Some(smoke) = &mut self.graphics_smoke {
            smoke.observe(ui.ctx(), frame);
        }
    }
}

fn open_or<T>(path: &Path, format: &str, default: impl FnOnce() -> T, issues: &mut Vec<String>) -> T
where
    T: for<'de> serde::Deserialize<'de>,
{
    match load_asset::<T>(path, format) {
        Ok(asset) => asset,
        Err(AssetError::Io(error)) if error.kind() == ErrorKind::NotFound => default(),
        Err(error) => {
            issues.push(format!("Could not load {}: {error}", path.display()));
            default()
        }
    }
}

fn check_source<T>(path: &Path, format: &str) -> anyhow::Result<()>
where
    T: for<'de> serde::Deserialize<'de>,
{
    match load_asset::<T>(path, format) {
        Ok(_) => Ok(()),
        Err(AssetError::Io(error)) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => {
            Err(error).with_context(|| format!("Existing {} could not be opened", path.display()))
        }
    }
}

fn validate_graph(graph: &NodeGraph, baked: &WeaponBake) -> anyhow::Result<()> {
    let mut ai = AiState::default();
    let mut weapon = RuntimeWeapon::new(baked.clone());
    evaluate_graph(graph, &mut ai, &mut weapon)?;
    Ok(())
}

struct PreviewFiles(PathBuf);

impl PreviewFiles {
    fn new() -> std::io::Result<Self> {
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp = std::env::temp_dir();
        // create_dir is exclusive. Retry if a previous preview already owns the candidate.
        for attempt in 0..8 {
            let dir = temp.join(format!(
                "fps-preview-{}-{epoch}-{attempt}",
                std::process::id()
            ));
            #[cfg(unix)]
            let builder = {
                use std::os::unix::fs::DirBuilderExt;
                let mut builder = std::fs::DirBuilder::new();
                builder.mode(0o700);
                builder
            };
            #[cfg(not(unix))]
            let builder = std::fs::DirBuilder::new();
            match builder.create(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            ErrorKind::AlreadyExists,
            "No free preview directory",
        ))
    }
}

impl Drop for PreviewFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Playtest {
    child: Child,
    _files: PreviewFiles,
}

impl Drop for Playtest {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn client_command() -> anyhow::Result<Command> {
    if let Some(executable) = std::env::var_os("GAME_CLIENT") {
        return Ok(Command::new(executable));
    }
    let binary = format!("game-client{}", std::env::consts::EXE_SUFFIX);
    let sibling = std::env::current_exe()?.with_file_name(binary);
    if sibling.is_file() {
        return Ok(Command::new(sibling));
    }
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if workspace.join("Cargo.toml").is_file() {
        let mut cargo = Command::new("cargo");
        cargo
            .args(["run", "-p", "game-client", "--"])
            .current_dir(workspace);
        return Ok(cargo);
    }
    bail!("Put game-client beside the editor or set GAME_CLIENT to its executable path.")
}

fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or_else(|| Path::new("."))
}

fn sample_map() -> MapDocument {
    let boxes = [
        ("Arena floor", [0.0, -0.25, 0.0], [20.0, 0.5, 24.0]),
        ("North wall", [0.0, 2.0, -12.0], [20.0, 4.0, 0.5]),
        ("South wall", [0.0, 2.0, 12.0], [20.0, 4.0, 0.5]),
        ("West wall", [-10.0, 2.0, 0.0], [0.5, 4.0, 24.0]),
        ("East wall", [10.0, 2.0, 0.0], [0.5, 4.0, 24.0]),
        ("Cover", [-3.0, 0.8, -1.0], [1.5, 1.6, 1.5]),
    ];
    let mut entities = boxes
        .into_iter()
        .map(|(name, position, size)| MapEntity {
            name: name.into(),
            kind: EntityKind::Static,
            position,
            size: Some(size),
            color: None,
        })
        .collect::<Vec<_>>();
    let spawn = [0.0, 0.0, 5.0];
    entities.push(MapEntity {
        name: "Player spawn".into(),
        kind: EntityKind::Spawn,
        position: spawn,
        size: None,
        color: None,
    });
    entities.push(MapEntity {
        name: "Bot spawn".into(),
        kind: EntityKind::AiStart,
        position: [0.0, 0.0, -6.0],
        size: None,
        color: None,
    });
    MapDocument {
        name: "Greybox Arena".into(),
        spawn_points: vec![spawn],
        entities,
        imported_models: Vec::new(),
    }
}

fn sample_graph() -> NodeGraph {
    NodeGraph {
        name: "Arena AI Setup".into(),
        nodes: vec![
            GraphNode {
                id: 1,
                kind: NodeKind::Start,
                editor_position: None,
            },
            GraphNode {
                id: 2,
                kind: NodeKind::SetAiAggression { value: 0.65 },
                editor_position: None,
            },
        ],
        edges: vec![GraphEdge { from: 1, to: 2 }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_save_reopens_authored_map_graph_and_bake() {
        let workspace = PreviewFiles::new().expect("temporary project");
        let map_path = workspace.0.join("sample.map.ron");
        let mut editor = EditorApp::new(map_path.clone());
        editor.map.entities[0].color = Some([0.2, 0.4, 0.6]);
        editor.graph.nodes[1].editor_position = Some([295.0, 96.0]);
        editor.design.ammunition.abrasion = 0.84;
        editor.design.parts[2].position[2] = 0.61;
        editor.design.parts[2].size = [0.62, 0.35, 0.70];
        editor.design.parts[2].material = engine_core::Finish::Flux.properties().0;
        editor.design.action.carrier_response = 0.37;
        editor.design.action.spring_return = 0.82;
        editor.design.action.magwell = engine_core::FeedPattern::Flux;
        editor.design.action.magazine.pattern = engine_core::FeedPattern::Flux;
        editor.design.action.magazine.capacity = 16;
        editor.design.action.magazine.feed_stability = 0.91;
        editor.save_project().expect("save authored project");

        let reopened = EditorApp::new(map_path);
        assert_eq!(reopened.map, editor.map);
        assert_eq!(reopened.graph, editor.graph);
        assert_eq!(reopened.design, editor.design);
        let bake_file = reopened.paths.baked;
        let saved_bake: WeaponBake = load_asset(bake_file, "fps-weapon-bake").expect("saved bake");
        assert_eq!(saved_bake.action.capacity, 16);
        assert_eq!(saved_bake.parts, editor.design.parts);
        assert_eq!(Some(saved_bake), reopened.baked);
    }

    #[test]
    fn incompatible_magazine_leaves_existing_bake_intact() {
        let workspace = PreviewFiles::new().expect("temporary project");
        let mut editor = EditorApp::new(workspace.0.join("mismatch.map.ron"));
        editor.save_project().expect("save compatible design");
        let previous = std::fs::read(&editor.paths.baked).expect("original bake");

        editor.design.action.magazine.pattern = match editor.design.action.magwell {
            engine_core::FeedPattern::Arc => engine_core::FeedPattern::Flux,
            engine_core::FeedPattern::Flux => engine_core::FeedPattern::Arc,
        };

        assert!(editor.save_project().is_err());
        assert_eq!(std::fs::read(&editor.paths.baked).unwrap(), previous);
    }
}
