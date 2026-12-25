/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::num::NonZeroU32;
use std::rc::Rc;

use font8x8::UnicodeFonts;
use hyperfox_plugin_sdk::{HostEvent, Session};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

const BACKGROUND: u32 = 0x1c1b22;
const TEXT: u32 = 0xfbfbfe;
const MUTED: u32 = 0xb0aebb;
const ACCENT: u32 = 0x00ddff;
const BUTTON_TEXT: u32 = 0x15141a;
const MARGIN: i32 = 24;

struct Rect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Rect {
    fn contains(&self, p: PhysicalPosition<f64>) -> bool {
        let (x, y) = (p.x as i32, p.y as i32);
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: i32,
    height: i32,
}

impl Canvas<'_> {
    fn fill(&mut self, rect: &Rect, color: u32) {
        for y in rect.y.max(0)..(rect.y + rect.height).min(self.height) {
            for x in rect.x.max(0)..(rect.x + rect.width).min(self.width) {
                self.pixels[(y * self.width + x) as usize] = color;
            }
        }
    }

    /// Draws wrapped text and returns the y coordinate below it.
    fn text(&mut self, text: &str, x: i32, mut y: i32, scale: i32, color: u32) -> i32 {
        let columns = ((self.width - x - MARGIN) / (8 * scale)).max(1) as usize;
        let chars: Vec<char> = text.chars().collect();
        for line in chars.chunks(columns) {
            for (column, c) in line.iter().enumerate() {
                let glyph = font8x8::BASIC_FONTS.get(*c).unwrap_or([0x7e; 8]);
                for (row, bits) in glyph.iter().enumerate() {
                    for bit in (0..8).filter(|bit| bits & (1 << bit) != 0) {
                        let dot = Rect {
                            x: x + (column as i32 * 8 + bit) * scale,
                            y: y + row as i32 * scale,
                            width: scale,
                            height: scale,
                        };
                        self.fill(&dot, color);
                    }
                }
            }
            y += 10 * scale;
        }
        y
    }
}

struct Surface {
    window: Rc<Window>,
    buffer: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

struct Demo {
    session: Session,
    url: String,
    opened: u32,
    surface: Option<Surface>,
    cursor: PhysicalPosition<f64>,
    button: Rect,
}

impl Demo {
    fn draw(&mut self) {
        let Some(surface) = &mut self.surface else {
            return;
        };
        let size = surface.window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return;
        };
        surface.buffer.resize(width, height).unwrap();
        let mut buffer = surface.buffer.buffer_mut().unwrap();
        buffer.fill(BACKGROUND);
        let mut canvas = Canvas {
            pixels: &mut buffer,
            width: size.width as i32,
            height: size.height as i32,
        };

        let y = canvas.text("Native Demo", MARGIN, MARGIN, 3, ACCENT);
        let y = canvas.text(
            "This window is a separate native process.",
            MARGIN,
            y + 8,
            1,
            MUTED,
        );
        let y = canvas.text("Opened for:", MARGIN, y + 20, 1, MUTED);
        let y = canvas.text(&self.url, MARGIN, y + 4, 2, TEXT);
        let y = canvas.text(
            &format!("Addresses received: {}", self.opened),
            MARGIN,
            y + 12,
            1,
            MUTED,
        );

        let label = "Open original website (Enter)";
        self.button = Rect {
            x: MARGIN,
            y: y + 16,
            width: label.len() as i32 * 8 + 32,
            height: 40,
        };
        canvas.fill(&self.button, ACCENT);
        canvas.text(
            label,
            self.button.x + 16,
            self.button.y + 16,
            1,
            BUTTON_TEXT,
        );
        buffer.present().unwrap();
    }

    fn open_original(&self) {
        if let Err(e) = self.session.open_in_browser(&self.url) {
            eprintln!("demo: {e}");
        }
    }
}

impl ApplicationHandler<HostEvent> for Demo {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.surface.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Native Demo")
            .with_inner_size(LogicalSize::new(520.0, 280.0));
        let window = Rc::new(event_loop.create_window(attributes).unwrap());
        let context = softbuffer::Context::new(window.clone()).unwrap();
        let buffer = softbuffer::Surface::new(&context, window.clone()).unwrap();
        self.surface = Some(Surface { window, buffer });
        if self.session.ready().is_err() {
            event_loop.exit();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: HostEvent) {
        match event {
            HostEvent::OpenUrl(url) => {
                self.url = url;
                self.opened += 1;
                if let Some(surface) = &self.surface {
                    surface.window.focus_window();
                    surface.window.request_redraw();
                }
            }
            HostEvent::Shutdown => event_loop.exit(),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::CursorMoved { position, .. } => self.cursor = position,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } if self.button.contains(self.cursor) => self.open_original(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::Enter),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => self.open_original(),
            _ => {}
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::<HostEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let session = Session::start(move |event| {
        let _ = proxy.send_event(event);
    })?;
    let mut demo = Demo {
        url: session.init().url.clone(),
        session,
        opened: 1,
        surface: None,
        cursor: PhysicalPosition::default(),
        button: Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
    };
    event_loop.run_app(&mut demo)?;
    Ok(())
}
