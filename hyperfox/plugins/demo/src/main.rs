/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Draws its interface into a tab of the browser, without any window system.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io;
use std::sync::mpsc;

use font8x8::UnicodeFonts;
use hyperfox_plugin_sdk::protocol::{PointerButton, ViewEvent};
use hyperfox_plugin_sdk::{HostEvent, Session, Surface};

type Color = [u8; 4];

const BACKGROUND: Color = [0x1c, 0x1b, 0x22, 0xff];
const FIELD: Color = [0x42, 0x41, 0x4d, 0xff];
const TEXT: Color = [0xfb, 0xfb, 0xfe, 0xff];
const MUTED: Color = [0xb0, 0xae, 0xbb, 0xff];
const ACCENT: Color = [0x00, 0xdd, 0xff, 0xff];
const HOVER: Color = [0x80, 0xeb, 0xff, 0xff];
const BUTTON_TEXT: Color = [0x15, 0x14, 0x1a, 0xff];
const MARGIN: i32 = 24;

#[derive(Default)]
struct Rect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Rect {
    fn contains(&self, (x, y): (i32, i32)) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// Coordinates are in units of `scale` pixels.
#[derive(Default)]
struct Canvas {
    pixels: Vec<Color>,
    width: i32,
    height: i32,
    scale: i32,
}

impl Canvas {
    fn fill(&mut self, rect: &Rect, color: Color) {
        let clamp = |value: i32, max| (value * self.scale).clamp(0, max) as usize;
        let columns = clamp(rect.x, self.width)..clamp(rect.x + rect.width, self.width);
        for y in clamp(rect.y, self.height)..clamp(rect.y + rect.height, self.height) {
            let row = y * self.width as usize;
            self.pixels[row + columns.start..row + columns.end].fill(color);
        }
    }

    /// Draws wrapped text and returns the y coordinate below it.
    fn text(&mut self, text: &str, x: i32, mut y: i32, size: i32, color: Color) -> i32 {
        let columns = ((self.width / self.scale - x - MARGIN) / (8 * size)).max(1) as usize;
        let chars: Vec<char> = text.chars().collect();
        for line in chars.chunks(columns) {
            for (column, c) in line.iter().enumerate() {
                let glyph = font8x8::BASIC_FONTS
                    .get(*c)
                    .or_else(|| font8x8::LATIN_FONTS.get(*c))
                    .unwrap_or([0x7e; 8]);
                for (row, bits) in glyph.iter().enumerate() {
                    for bit in (0..8).filter(|bit| bits & (1 << bit) != 0) {
                        let dot = Rect {
                            x: x + (column as i32 * 8 + bit) * size,
                            y: y + row as i32 * size,
                            width: size,
                            height: size,
                        };
                        self.fill(&dot, color);
                    }
                }
            }
            y += 10 * size;
        }
        y
    }
}

struct Demo {
    session: Session,
    surface: Surface,
    url: String,
    canvas: Canvas,
    /// Whether the picture is out of date.
    dirty: bool,
    pointer: (i32, i32),
    button: Rect,
    cursor: &'static str,
    focused: bool,
    input: String,
}

impl Demo {
    fn draw(&mut self) -> io::Result<()> {
        let canvas = &mut self.canvas;
        canvas.pixels.fill(BACKGROUND);
        let y = canvas.text("Native Demo", MARGIN, MARGIN, 3, ACCENT);
        let y = canvas.text(
            "A separate, isolated process draws this part of the tab.",
            MARGIN,
            y + 8,
            1,
            MUTED,
        );
        let y = canvas.text("Opened for:", MARGIN, y + 20, 1, MUTED);
        let y = canvas.text(&self.url, MARGIN, y + 4, 2, TEXT);

        let field = Rect {
            x: MARGIN,
            y: y + 20,
            width: 400,
            height: 40,
        };
        canvas.fill(&field, FIELD);
        let start = self.input.chars().count().saturating_sub(23);
        let visible: String = self.input.chars().skip(start).collect();
        if visible.is_empty() && !self.focused {
            canvas.text("Type something", MARGIN + 12, field.y + 12, 2, MUTED);
        } else {
            canvas.text(&visible, MARGIN + 12, field.y + 12, 2, TEXT);
        }
        if self.focused {
            let caret = Rect {
                x: MARGIN + 12 + visible.chars().count() as i32 * 16,
                y: field.y + 10,
                width: 2,
                height: 20,
            };
            canvas.fill(&caret, ACCENT);
        }

        let label = "Open original website (Enter)";
        self.button = Rect {
            x: MARGIN,
            y: field.y + field.height + 20,
            width: label.len() as i32 * 8 + 32,
            height: 40,
        };
        let hovered = self.button.contains(self.pointer);
        canvas.fill(&self.button, if hovered { HOVER } else { ACCENT });
        canvas.text(
            label,
            self.button.x + 16,
            self.button.y + 16,
            1,
            BUTTON_TEXT,
        );

        let cursor = if hovered { "pointer" } else { "default" };
        if cursor != self.cursor {
            self.cursor = cursor;
            self.session.set_cursor(cursor)?;
        }
        self.dirty = false;
        self.surface.present(
            &self.session,
            canvas.pixels.as_flattened(),
            canvas.width as u32,
            canvas.height as u32,
        )
    }

    fn move_pointer(&mut self, x: f64, y: f64) {
        let was_hovered = self.button.contains(self.pointer);
        let scale = f64::from(self.canvas.scale);
        self.pointer = ((x / scale) as i32, (y / scale) as i32);
        self.dirty |= was_hovered != self.button.contains(self.pointer);
    }

    fn on_view_event(&mut self, event: ViewEvent) -> io::Result<()> {
        match event {
            ViewEvent::Resize {
                width,
                height,
                scale,
            } => {
                self.canvas = Canvas {
                    pixels: vec![BACKGROUND; (width * height) as usize],
                    width: width as i32,
                    height: height as i32,
                    scale: scale.round().max(1.0) as i32,
                };
                self.dirty = true;
            }
            ViewEvent::FrameShown => self.surface.frame_shown(),
            ViewEvent::Focus { focused } => {
                self.focused = focused;
                self.dirty = true;
            }
            ViewEvent::PointerMove { x, y } => self.move_pointer(x, y),
            ViewEvent::PointerLeave => self.move_pointer(-1.0, -1.0),
            ViewEvent::PointerButton {
                x,
                y,
                button: PointerButton::Primary,
                pressed: true,
            } => {
                self.move_pointer(x, y);
                if self.button.contains(self.pointer) {
                    self.session.open_in_browser(&self.url)?;
                }
            }
            ViewEvent::Text { text } | ViewEvent::Paste { text } => {
                self.input.extend(text.chars().filter(|c| !c.is_control()));
                self.dirty = true;
            }
            ViewEvent::Copy => self.session.copy(&self.input)?,
            ViewEvent::Cut => {
                self.session.copy(&self.input)?;
                self.input.clear();
                self.dirty = true;
            }
            ViewEvent::Key {
                key, pressed: true, ..
            } => match key.as_str() {
                "Backspace" => {
                    self.input.pop();
                    self.dirty = true;
                }
                "Enter" => self.session.open_in_browser(&self.url)?,
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
}

fn main() -> io::Result<()> {
    let (events, inbox) = mpsc::channel();
    let session = Session::start(move |event| {
        let _ = events.send(event);
    })?;
    let mut demo = Demo {
        url: session.init().url.clone(),
        // SAFETY: nothing else does this.
        surface: unsafe { Surface::new(&session)? },
        session,
        canvas: Canvas::default(),
        dirty: false,
        pointer: (-1, -1),
        button: Rect::default(),
        cursor: "default",
        focused: false,
        input: String::new(),
    };
    demo.session.ready()?;
    while let Ok(event) = inbox.recv() {
        // Handle everything that piled up before drawing once.
        for event in std::iter::once(event).chain(inbox.try_iter()) {
            match event {
                HostEvent::View(event) => demo.on_view_event(event)?,
                HostEvent::Shutdown => return Ok(()),
            }
        }
        if demo.dirty && demo.surface.is_ready() {
            demo.draw()?;
        }
    }
    Ok(())
}
