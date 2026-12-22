mod render;

use anyhow::Context;
use clap::Parser;
use engine_core::{ActionPhase, MapDocument, ModelPart, load_asset};
use game_audio::AudioSystem;
use game_runtime::{BOT_ID, Command, EYE_HEIGHT, STEP_SECONDS, Session};
use glam::Vec3;
use net_protocol::{LauncherState, PlayerState};
use render::{Camera, LauncherView, Renderer};
use std::{
    collections::{BTreeMap, HashSet},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, DeviceId, ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorGrabMode, Window, WindowId},
};

mod network;
use network::NetworkClient;

const LOCAL_ID: u32 = 1;

#[derive(Parser)]
#[command(about = "3D first person arena")]
struct Args {
    #[arg(long)]
    map: Option<PathBuf>,
    #[arg(long)]
    weapon: Option<PathBuf>,
    #[arg(long)]
    graph: Option<PathBuf>,
    #[arg(long = "mod")]
    module: Option<PathBuf>,
    #[arg(long)]
    server: Option<SocketAddr>,
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    smoke_frames: Option<u32>,
}

enum Game {
    Local(Box<Session>),
    Online(NetworkClient),
}

struct Client {
    window: Arc<Window>,
    graphics: Renderer,
    audio: AudioSystem,
    map_name: String,
    game: Game,
    camera: Camera,
    actors: Vec<PlayerState>,
    orbs: Vec<[f32; 3]>,
    keys: HashSet<KeyCode>,
    captured: bool,
    firing: bool,
    reload_requested: bool,
    inspecting: bool,
    launcher_view: LauncherView,
    last_frame: Instant,
    last_title: Instant,
    accumulated: f32,
    frames: u32,
    smoke_frames: Option<u32>,
}

impl Client {
    async fn new(
        window: Arc<Window>,
        map: MapDocument,
        root: &Path,
        game: Game,
        weapon_parts: &[ModelPart],
        smoke_frames: Option<u32>,
    ) -> anyhow::Result<Self> {
        let graphics = Renderer::new(window.clone(), &map, root, weapon_parts).await?;
        let camera = match &game {
            Game::Local(session) => {
                let actor = &session.arena.actors[&LOCAL_ID];
                Camera {
                    position: Vec3::from_array(actor.position) + Vec3::Y * EYE_HEIGHT,
                    yaw: actor.yaw,
                    pitch: 0.0,
                }
            }
            Game::Online(_) => Camera {
                position: Vec3::new(0.0, EYE_HEIGHT, 8.0),
                yaw: -std::f32::consts::FRAC_PI_2,
                pitch: 0.0,
            },
        };
        Ok(Self {
            window,
            graphics,
            audio: AudioSystem::new(),
            map_name: map.name,
            game,
            camera,
            actors: Vec::new(),
            orbs: Vec::new(),
            keys: HashSet::new(),
            captured: false,
            firing: false,
            reload_requested: false,
            inspecting: false,
            launcher_view: LauncherView::default(),
            last_frame: Instant::now(),
            last_title: Instant::now() - Duration::from_secs(1),
            accumulated: 0.0,
            frames: 0,
            smoke_frames,
        })
    }

    fn command(&self) -> Command {
        let axis = |positive, negative| {
            f32::from(u8::from(self.keys.contains(&positive)))
                - f32::from(u8::from(self.keys.contains(&negative)))
        };
        Command {
            strafe: axis(KeyCode::KeyD, KeyCode::KeyA),
            forward: axis(KeyCode::KeyW, KeyCode::KeyS),
            yaw: self.camera.yaw,
            pitch: self.camera.pitch,
            fire: self.firing,
            jump: self.keys.contains(&KeyCode::Space),
            reload: self.reload_requested,
        }
    }

    fn frame(&mut self) -> anyhow::Result<bool> {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.10);
        self.last_frame = now;
        self.accumulated += dt;
        let mut command = self.command();
        let alpha = 1.0 - (-22.0 * dt).exp();
        let local_id = match &mut self.game {
            Game::Local(session) => {
                while self.accumulated >= STEP_SECONDS {
                    session.step(&BTreeMap::from([(LOCAL_ID, command)]));
                    command.reload = false;
                    self.reload_requested = false;
                    self.accumulated -= STEP_SECONDS;
                }
                self.actors = session
                    .arena
                    .actors
                    .iter()
                    .map(|(&player_id, actor)| {
                        let action = actor.weapon.cycle_view();
                        PlayerState {
                            player_id,
                            position: actor.position,
                            velocity: actor.velocity,
                            yaw: actor.yaw,
                            health: actor.health,
                            heat: (actor.weapon.heat * 255.0).round() as u8,
                            wear: (actor.weapon.wear * 255.0).round() as u8,
                            action: LauncherState::new(
                                action.ammo,
                                action.capacity,
                                action.phase,
                                action.carrier_travel,
                                action.magazine_travel,
                            ),
                        }
                    })
                    .collect();
                self.orbs = session.arena.orbs.iter().map(|orb| orb.position).collect();
                Some(LOCAL_ID)
            }
            Game::Online(network) => {
                network.poll(now, &mut self.camera);
                if self.accumulated >= STEP_SECONDS {
                    network.send_command(self.camera.yaw, self.camera.pitch, command);
                    self.accumulated %= STEP_SECONDS;
                }
                if let Some(snapshot) = &network.snapshot {
                    let old = &self.actors;
                    self.actors = snapshot
                        .players
                        .iter()
                        .cloned()
                        .map(|mut actor| {
                            if let Some(previous) = old
                                .iter()
                                .find(|previous| previous.player_id == actor.player_id)
                            {
                                let previous = Vec3::from_array(previous.position);
                                let next = Vec3::from_array(actor.position);
                                if previous.distance(next) < 3.0 {
                                    actor.position = previous.lerp(next, alpha).to_array();
                                }
                            }
                            actor
                        })
                        .collect();
                    self.orbs.clone_from(&snapshot.orbs);
                } else {
                    self.actors.clear();
                    self.orbs.clear();
                }
                network.player_id
            }
        };
        let local = self
            .actors
            .iter()
            .find(|actor| Some(actor.player_id) == local_id);
        if let Some(actor) = local {
            let position = Vec3::from_array(actor.position) + Vec3::Y * EYE_HEIGHT;
            self.camera.position = match &self.game {
                Game::Local(_) if self.camera.position.distance(position) < 3.0 => {
                    self.camera.position.lerp(position, alpha)
                }
                _ => position,
            };
        }
        self.launcher_view.update(local, self.inspecting, dt);
        if let Some(actor) = local {
            let action = actor.action;
            self.audio.update(
                action.ammo,
                action.phase,
                action.carrier_travel(),
                action.magazine_travel(),
            );
        }
        if now.duration_since(self.last_title) >= Duration::from_millis(200) {
            self.last_title = now;
            let status = match &self.game {
                Game::Local(_) => "Local match",
                Game::Online(network) => network.status(),
            };
            let bot = self
                .actors
                .iter()
                .find(|actor| actor.player_id == BOT_ID)
                .map_or(0, |actor| actor.health);
            let launcher = local.map_or_else(String::new, |actor| {
                format!(
                    " · Ammo {}/{} · {} · HP {} · Bot {bot} · Heat {}% · Wear {:.1}%",
                    actor.action.ammo,
                    actor.action.capacity,
                    action_label(actor.action.phase),
                    actor.health,
                    u16::from(actor.heat) * 100 / 255,
                    f32::from(actor.wear) * 100.0 / 255.0,
                )
            });
            self.window.set_title(&format!(
                "{} · {status}{launcher} · R reload · I inspect · Esc release mouse",
                self.map_name
            ));
        }
        if self.graphics.render(
            self.camera,
            &self.actors,
            &self.orbs,
            local_id,
            self.launcher_view,
        )? && (local.is_some() || self.smoke_frames.is_none())
        {
            self.frames += 1;
            if self.smoke_frames.is_some_and(|count| self.frames >= count) {
                match &self.game {
                    Game::Local(_) => println!("Presented {} local 3D frames", self.frames),
                    Game::Online(network) => println!(
                        "Presented {} 3D frames after receiving authoritative state as player {}",
                        self.frames,
                        network.player_id.expect("online frame requires a player"),
                    ),
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn mouse(&mut self, state: ElementState, button: MouseButton) {
        if button != MouseButton::Left {
            return;
        }
        if state == ElementState::Released {
            self.firing = false;
        } else if self.captured {
            self.firing = true;
        } else if self
            .window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| self.window.set_cursor_grab(CursorGrabMode::Confined))
            .is_ok()
        {
            self.captured = true;
            self.window.set_cursor_visible(false);
        }
    }

    fn release(&mut self) {
        let _ = self.window.set_cursor_grab(CursorGrabMode::None);
        self.window.set_cursor_visible(true);
        self.captured = false;
        self.firing = false;
        self.reload_requested = false;
        self.keys.clear();
    }

    fn reload(&mut self) {
        match &mut self.game {
            Game::Local(_) => self.reload_requested = true,
            Game::Online(network) => network.request_reload(),
        }
    }
}

fn action_label(phase: ActionPhase) -> &'static str {
    match phase {
        ActionPhase::Ready => "Ready",
        ActionPhase::Cycling => "Cycling",
        ActionPhase::Reloading => "Reloading",
        ActionPhase::Empty => "Empty: press R",
        ActionPhase::Stalled => "Feed stalled: press R",
    }
}

struct Application {
    initial: Option<(MapDocument, PathBuf, Game, Vec<ModelPart>)>,
    client: Option<Client>,
    error: Option<anyhow::Error>,
    smoke_frames: Option<u32>,
}

impl ApplicationHandler for Application {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some((map, root, game, weapon_parts)) = self.initial.take() else {
            return;
        };
        let result = (|| {
            let window = Arc::new(
                event_loop.create_window(Window::default_attributes().with_title("Rust FPS"))?,
            );
            pollster::block_on(Client::new(
                window,
                map,
                &root,
                game,
                &weapon_parts,
                self.smoke_frames,
            ))
        })();
        match result {
            Ok(client) => self.client = Some(client),
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(client) = &mut self.client else {
            return;
        };
        if client.window.id() != id {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Focused(false) => client.release(),
            WindowEvent::Resized(size) => client.graphics.resize(size),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed if code == KeyCode::Escape => client.release(),
                        ElementState::Pressed if code == KeyCode::KeyR && !event.repeat => {
                            client.reload();
                            client.keys.insert(code);
                        }
                        ElementState::Pressed if code == KeyCode::KeyI && !event.repeat => {
                            client.inspecting = !client.inspecting;
                            client.keys.insert(code);
                        }
                        ElementState::Pressed => {
                            client.keys.insert(code);
                        }
                        ElementState::Released => {
                            client.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => client.mouse(state, button),
            WindowEvent::RedrawRequested => match client.frame() {
                Ok(true) => event_loop.exit(),
                Ok(false) => {}
                Err(error) => {
                    self.error = Some(error);
                    event_loop.exit();
                }
            },
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let Some(client) = &mut self.client
            && client.captured
            && let DeviceEvent::MouseMotion { delta: (x, y) } = event
        {
            client.camera.yaw =
                (client.camera.yaw + x as f32 * 0.0022).rem_euclid(std::f32::consts::TAU);
            client.camera.pitch = (client.camera.pitch - y as f32 * 0.0022).clamp(-1.48, 1.48);
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(client) = &self.client {
            client.window.request_redraw();
        }
    }
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let map_path = args.map.unwrap_or_else(engine_core::default_map_path);
    let root = map_path.parent().unwrap_or(Path::new(".")).to_owned();
    let (map, game, weapon_parts) = if let Some(server) = args.server {
        anyhow::ensure!(
            args.graph.is_none() && args.module.is_none(),
            "Set --graph and --mod on the dedicated server; --weapon selects the client's visual model"
        );
        let map = load_asset(&map_path, "fps-map").context("load online map")?;
        let visual_bake = match args.weapon.as_deref() {
            Some(path) => load_asset::<engine_core::WeaponBake>(path, "fps-weapon-bake")
                .with_context(|| format!("load visual launcher bake {}", path.display()))?,
            None => weapon_sim::bake(&weapon_sim::training_design())?,
        };
        weapon_sim::validate_bake(&visual_bake)?;
        (
            map,
            Game::Online(NetworkClient::connect(server)?),
            visual_bake.parts,
        )
    } else {
        let (map, mut game) = Session::load(
            &map_path,
            args.weapon.as_deref(),
            args.graph.as_deref(),
            args.module.as_deref(),
        )?;
        game.arena.add_player(LOCAL_ID, 0);
        let weapon_parts = game.arena.actors[&LOCAL_ID].weapon.bake.parts.clone();
        (map, Game::Local(Box::new(game)), weapon_parts)
    };
    let mut app = Application {
        initial: Some((map, root, game, weapon_parts)),
        client: None,
        error: None,
        smoke_frames: args.smoke_frames,
    };
    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}
