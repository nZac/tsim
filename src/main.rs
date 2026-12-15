mod camera;
mod font;
mod game;
mod gfx;
mod render;
mod save;
mod world;

use game::{Command, Game, Key};
use gfx::Canvas;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

struct Gfx {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    gfx: Option<Gfx>,
    game: Game,
    canvas: Canvas,
    last: Instant,
    start_fullscreen: bool,
}

impl App {
    fn toggle_fullscreen(&self) {
        if let Some(g) = &self.gfx {
            let next = if g.window.fullscreen().is_some() {
                None
            } else {
                Some(Fullscreen::Borderless(None))
            };
            g.window.set_fullscreen(next);
        }
    }

    fn redraw(&mut self) {
        let Some(g) = &mut self.gfx else { return };
        let size = g.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if g.surface.resize(w, h).is_err() {
            return;
        }

        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.1);
        self.last = now;
        self.game.update(dt);

        if self.canvas.width != size.width as usize || self.canvas.height != size.height as usize {
            self.canvas
                .resize(size.width as usize, size.height as usize);
        }
        self.game.draw(&mut self.canvas);

        if let Ok(mut buf) = g.surface.buffer_mut() {
            let n = buf.len().min(self.canvas.pixels.len());
            buf[..n].copy_from_slice(&self.canvas.pixels[..n]);
            let _ = buf.present();
        }
        g.window.request_redraw();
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
        KeyCode::Equal | KeyCode::NumpadAdd => Key::Plus,
        KeyCode::Minus | KeyCode::NumpadSubtract => Key::Minus,
        KeyCode::Enter | KeyCode::NumpadEnter => Key::Enter,
        KeyCode::Escape => Key::Escape,
        KeyCode::F5 => Key::Save,
        _ => return None,
    })
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Transportation Sim")
            .with_inner_size(LogicalSize::new(1280.0, 720.0))
            .with_fullscreen(
                self.start_fullscreen
                    .then_some(Fullscreen::Borderless(None)),
            );
        let window = Rc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create window"),
        );
        let context =
            softbuffer::Context::new(window.clone()).expect("failed to create graphics context");
        let surface =
            softbuffer::Surface::new(&context, window.clone()).expect("failed to create surface");
        window.request_redraw();
        self.last = Instant::now();
        self.gfx = Some(Gfx { window, surface });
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
                let discrete =
                    matches!(key, Key::Enter | Key::Escape | Key::Save | Key::Q | Key::E);
                if event.repeat && discrete {
                    return;
                }
                match self.game.key_down(key) {
                    Command::Quit => event_loop.exit(),
                    Command::ToggleFullscreen => self.toggle_fullscreen(),
                    Command::None => {}
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.game.mouse_move(position.x as f32, position.y as f32)
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => self.game.mouse_button(state == ElementState::Pressed),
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
    let start_fullscreen = std::env::args().any(|a| a == "--fullscreen");
    let event_loop = EventLoop::new().expect("failed to create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        gfx: None,
        game: Game::new(),
        canvas: Canvas::new(1, 1),
        last: Instant::now(),
        start_fullscreen,
    };
    event_loop.run_app(&mut app).expect("event loop failed");
}
