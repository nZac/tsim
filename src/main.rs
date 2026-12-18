mod agent;
mod agent_server;
mod debug;
mod game;
mod headless;
mod render;
mod save;
mod settings;
mod sim;
mod ui;
mod world;

use game::{Command, Game, Key};
use std::sync::Arc;
use std::time::Instant;
use ui::gfx::Canvas;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

struct App {
    gpu: Option<render::gpu::Gpu>,
    game: Game,
    canvas: Canvas,
    /// UI state and canvas size at the last draw; the UI is redrawn only when it changes.
    ui_key: Option<(u64, usize, usize)>,
    last: Instant,
    start_fullscreen: bool,
    /// Dev `--screenshot PATH`: frames to draw first, and where to save.
    screenshot: Option<(u32, std::path::PathBuf)>,
}

impl App {
    fn toggle_fullscreen(&self) {
        if let Some(g) = &self.gpu {
            let next = if g.window.fullscreen().is_some() {
                None
            } else {
                Some(Fullscreen::Borderless(None))
            };
            g.window.set_fullscreen(next);
        }
    }

    fn redraw(&mut self) {
        let Some(gpu) = &mut self.gpu else { return };
        let size = gpu.window.inner_size();

        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.1);
        self.last = now;
        self.game.set_view(size.width as f32, size.height as f32);
        self.game.update(dt);

        let key = (
            self.game.ui_state(),
            size.width as usize,
            size.height as usize,
        );
        let ui_changed = self.ui_key != Some(key);
        if ui_changed {
            self.canvas
                .resize(size.width as usize, size.height as usize);
            self.game.draw(&mut self.canvas);
            self.ui_key = Some(key);
        }
        let mut quit = false;
        if let Some((frames, path)) = &mut self.screenshot {
            // Let the camera settle for a few frames, then save one and quit.
            *frames = frames.saturating_sub(1);
            if *frames == 0 {
                gpu.screenshot = Some(path.clone());
                quit = true;
            }
        }
        gpu.render(self.game.frame(), &self.canvas, ui_changed);
        if quit {
            std::process::exit(0);
        }
        gpu.window.request_redraw();
    }
}

fn map_key(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::ArrowUp => Key::Up,
        KeyCode::ArrowDown => Key::Down,
        KeyCode::ArrowLeft => Key::Left,
        KeyCode::ArrowRight => Key::Right,
        KeyCode::KeyW => Key::W,
        KeyCode::KeyA => Key::A,
        KeyCode::KeyS => Key::S,
        KeyCode::KeyD => Key::D,
        KeyCode::KeyQ => Key::Q,
        KeyCode::KeyE => Key::E,
        KeyCode::KeyR => Key::PitchUp,
        KeyCode::KeyF => Key::PitchDown,
        KeyCode::Equal | KeyCode::NumpadAdd => Key::Plus,
        KeyCode::Minus | KeyCode::NumpadSubtract => Key::Minus,
        KeyCode::Enter | KeyCode::NumpadEnter => Key::Enter,
        KeyCode::Escape => Key::Escape,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::F5 => Key::Save,
        KeyCode::Space => Key::Space,
        KeyCode::Comma => Key::Comma,
        KeyCode::Period => Key::Period,
        KeyCode::KeyC => Key::C,
        KeyCode::Digit1 | KeyCode::Numpad1 => Key::Tool(1),
        KeyCode::Digit2 | KeyCode::Numpad2 => Key::Tool(2),
        KeyCode::Digit3 | KeyCode::Numpad3 => Key::Tool(3),
        KeyCode::Digit4 | KeyCode::Numpad4 => Key::Tool(4),
        KeyCode::Digit5 | KeyCode::Numpad5 => Key::Tool(5),
        KeyCode::KeyN => Key::N,
        KeyCode::Delete => Key::Delete,
        KeyCode::KeyL => Key::L,
        KeyCode::KeyT => Key::T,
        KeyCode::KeyV => Key::V,
        KeyCode::KeyI => Key::I,
        _ => return None,
    })
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Transportation Sim")
            .with_inner_size(LogicalSize::new(1280.0, 720.0))
            .with_fullscreen(
                self.start_fullscreen
                    .then_some(Fullscreen::Borderless(None)),
            );
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create window"),
        );
        let gpu = render::gpu::Gpu::new(window.clone(), event_loop.owned_display_handle());
        window.request_redraw();
        self.last = Instant::now();
        self.gpu = Some(gpu);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let pressed = event.state == ElementState::Pressed;
                if pressed && let Some(text) = &event.text {
                    self.game.text_input(text);
                }
                if code == KeyCode::F11 {
                    if pressed && !event.repeat {
                        self.toggle_fullscreen();
                    }
                    return;
                }
                let Some(key) = map_key(code) else { return };
                if !pressed {
                    self.game.key_up(key);
                    return;
                }
                let discrete = matches!(
                    key,
                    Key::Enter
                        | Key::Escape
                        | Key::Save
                        | Key::Q
                        | Key::E
                        | Key::Space
                        | Key::Comma
                        | Key::Period
                        | Key::C
                        | Key::Tool(_)
                        | Key::N
                        | Key::Delete
                        | Key::L
                        | Key::T
                        | Key::V
                        | Key::I
                );
                if event.repeat && discrete {
                    return;
                }
                match self.game.key_down(key) {
                    Command::Quit => event_loop.exit(),
                    Command::ToggleFullscreen => self.toggle_fullscreen(),
                    Command::None => {}
                }
            }
            WindowEvent::CursorLeft { .. } => self.game.mouse_left(),
            WindowEvent::CursorMoved { position, .. } => {
                self.game.mouse_move(position.x as f32, position.y as f32)
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => self.game.mouse_button(state == ElementState::Pressed),
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => self.game.mouse_right(state == ElementState::Pressed),
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                self.game.scroll(lines);
            }
            _ => {}
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // `--debug` (or SIM_DEBUG=1): crash reports also carry a save from just before the last command.
    debug::install(&args);
    let start_fullscreen = args.iter().any(|a| a == "--fullscreen");
    // Dev shortcuts: `--new-world [--seed HEX] [--size 0-4] [--water 0-4] [--flat]` skips the menus.
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
    };
    // `--difficulty easy|normal|hard` for `--new-world` and `--headless`.
    let difficulty = value("--difficulty")
        .and_then(|v| sim::Difficulty::parse(v))
        .unwrap_or_default();
    if args.iter().any(|a| a == "--headless") {
        let num = |flag: &str, default: usize| {
            value(flag).and_then(|v| v.parse().ok()).unwrap_or(default)
        };
        headless::run(headless::Options {
            seed: value("--seed")
                .and_then(|v| u64::from_str_radix(v, 16).ok())
                .unwrap_or_else(world::random_seed),
            size_step: num("--size", world::DEFAULT_SIZE_STEP),
            water_step: num("--water", world::DEFAULT_WATER_STEP),
            flat: args.iter().any(|a| a == "--flat"),
            rivals: num("--rivals", 1),
            company: num("--as", 1) as u8,
            difficulty,
        });
        return;
    }
    let mut game = Game::new();
    game.load_settings();
    if args.iter().any(|a| a == "--new-world") {
        let seed = value("--seed")
            .and_then(|v| u64::from_str_radix(v, 16).ok())
            .unwrap_or_else(world::random_seed);
        let step = |flag: &str, default: usize| {
            value(flag).and_then(|v| v.parse().ok()).unwrap_or(default)
        };
        let terrain = if args.iter().any(|a| a == "--flat") {
            world::Terrain::Flat
        } else {
            world::Terrain::Generated
        };
        game.start_world(
            terrain,
            seed,
            step("--size", world::DEFAULT_SIZE_STEP),
            step("--water", world::DEFAULT_WATER_STEP),
            step("--rivals", difficulty.rules().rivals),
            difficulty,
        );
    }
    if args.iter().any(|a| a == "--list-towns") {
        game.dev_list_towns();
        return;
    }
    // Dev shortcuts, run in order: `--cmd JSON` runs a sim command for the
    // player; `--connect X1,Z1,X2,Z2` plans and builds a road between two tiles.
    for (i, a) in args.iter().enumerate() {
        let Some(v) = args.get(i + 1) else { continue };
        let result = match a.as_str() {
            "--cmd" => game.dev_command(v),
            "--days" => game.dev_days(v),
            "--town" => game.dev_select_town(v),
            "--connect" => {
                let n: Vec<u32> = v.split(',').filter_map(|p| p.parse().ok()).collect();
                match n[..] {
                    [x1, z1, x2, z2] => game.dev_connect((x1, z1), (x2, z2)),
                    _ => Err("expected X1,Z1,X2,Z2".into()),
                }
            }
            _ => Ok(()),
        };
        if let Err(e) = result {
            eprintln!("{a} {v}: {e}");
        }
    }
    // `--agent-port N [--agent-company ID]`: an agent on this port plays a rival.
    if let Some(port) = value("--agent-port").and_then(|v| v.parse().ok()) {
        let company = value("--agent-company")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        match game.listen_for_agent(port, company) {
            Ok(()) => eprintln!("agent: listening on 127.0.0.1:{port} for company {company}"),
            Err(e) => eprintln!("agent: can't listen on port {port}: {e}"),
        }
    }
    // `--look X,Z,ZOOM` points the camera.
    if let Some(look) = value("--look") {
        let v: Vec<f32> = look.split(',').filter_map(|p| p.parse().ok()).collect();
        if let [x, z, zoom] = v[..] {
            game.dev_look(x, z, zoom);
        }
    }
    if let Some(id) = value("--follow").and_then(|v| v.parse().ok()) {
        game.dev_follow(id);
    }
    // Dev shortcut: `--press c,space` presses keys once the world is open (for screenshots).
    if let Some(keys) = value("--press") {
        for name in keys.split(',') {
            if let Some(k) = Key::from_name(name) {
                game.key_down(k);
                game.key_up(k);
            }
        }
    }
    let event_loop = EventLoop::new().expect("failed to create event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        gpu: None,
        game,
        canvas: Canvas::new(1, 1),
        ui_key: None,
        last: Instant::now(),
        start_fullscreen,
        screenshot: value("--screenshot").map(|p| (30, p.into())),
    };
    event_loop.run_app(&mut app).expect("event loop failed");
}
