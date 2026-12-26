/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Runs an [egui] interface as a plugin. The processor draws it, so it needs
//! neither a window nor access to the graphics card.

mod input;
mod painter;

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

pub use egui;
use egui::epaint::ClippedShape;
use egui::{CursorIcon, OutputCommand, ViewportId};
use hyperfox_plugin_sdk::protocol::ViewEvent;
use hyperfox_plugin_sdk::{HostEvent, Session, Surface};

use input::Input;
use painter::Painter;

pub trait App {
    fn ui(&mut self, ui: &mut egui::Ui, session: &Session);
}

enum Event {
    Host(HostEvent),
    Repaint(Duration),
}

/// Connects to the host and runs until the plugin has to exit. Nothing else in
/// the plugin may use the host's shared memory.
pub fn run<A: App>(create: impl FnOnce(&egui::Context, &Session) -> A) -> io::Result<()> {
    let (events, inbox) = mpsc::channel();
    let ctx = egui::Context::default();
    let repaint = events.clone();
    ctx.set_request_repaint_callback(move |info| {
        let _ = repaint.send(Event::Repaint(info.delay));
    });
    let session = Session::start(move |event| {
        let _ = events.send(Event::Host(event));
    })?;
    // SAFETY: this function's documentation reserves the memory.
    let surface = unsafe { Surface::new(&session)? };
    let app = create(&ctx, &session);
    session.ready()?;
    Runner {
        ctx,
        session,
        surface,
        app,
        input: Input::default(),
        painter: Painter::default(),
        shown: None,
        cursor: "default",
        started: Instant::now(),
        next_pass: None,
    }
    .run(&inbox)
}

struct Runner<A> {
    ctx: egui::Context,
    session: Session,
    surface: Surface,
    app: A,
    input: Input,
    painter: Painter,
    /// What the last frame consists of.
    shown: Option<Vec<ClippedShape>>,
    cursor: &'static str,
    started: Instant,
    next_pass: Option<Instant>,
}

impl<A: App> Runner<A> {
    fn run(mut self, inbox: &Receiver<Event>) -> io::Result<()> {
        loop {
            // Without a frame to fill, only an event can change anything.
            let can_draw = self.input.size.is_some() && self.surface.is_ready();
            let first = match self.next_pass.filter(|_| can_draw) {
                Some(time) => {
                    match inbox.recv_timeout(time.saturating_duration_since(Instant::now())) {
                        Ok(event) => Some(event),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => return Ok(()),
                    }
                }
                None => match inbox.recv() {
                    Ok(event) => Some(event),
                    Err(_) => return Ok(()),
                },
            };
            // Handle everything that piled up before drawing once.
            for event in first.into_iter().chain(inbox.try_iter()) {
                match event {
                    Event::Repaint(delay) => self.schedule(delay),
                    Event::Host(HostEvent::Shutdown) => return Ok(()),
                    Event::Host(HostEvent::View(ViewEvent::FrameShown)) => {
                        self.surface.frame_shown();
                    }
                    Event::Host(HostEvent::View(event)) => {
                        if matches!(event, ViewEvent::Resize { .. }) {
                            self.shown = None;
                        }
                        self.input.add(event);
                        self.schedule(Duration::ZERO);
                    }
                }
            }
            if self.surface.is_ready() && self.next_pass.is_some_and(|time| time <= Instant::now())
            {
                self.next_pass = None;
                self.pass()?;
            }
        }
    }

    fn schedule(&mut self, delay: Duration) {
        // Some callers ask for a time that will never come.
        let Some(time) = Instant::now().checked_add(delay) else {
            return;
        };
        self.next_pass = Some(self.next_pass.map_or(time, |next| next.min(time)));
    }

    fn pass(&mut self) -> io::Result<()> {
        let Some([width, height]) = self.input.size else {
            return Ok(());
        };
        let input = self.input.take(self.started.elapsed().as_secs_f64());
        let output = self.ctx.run_ui(input, |ui| self.app.ui(ui, &self.session));

        for command in output.platform_output.commands {
            match command {
                OutputCommand::CopyText(text) => self.session.copy(&text)?,
                OutputCommand::OpenUrl(open) => self.session.open_in_browser(&open.url)?,
                _ => {}
            }
        }
        let cursor = css_cursor(output.platform_output.cursor_icon);
        if cursor != self.cursor {
            self.cursor = cursor;
            self.session.set_cursor(cursor)?;
        }
        if let Some(viewport) = output.viewport_output.get(&ViewportId::ROOT) {
            self.schedule(viewport.repaint_delay);
        }

        let changed = self.shown.as_ref() != Some(&output.shapes);
        if !changed && output.textures_delta.is_empty() {
            return Ok(());
        }
        self.shown = Some(output.shapes.clone());
        self.painter.set_textures(&output.textures_delta);
        let scale = output.pixels_per_point;
        let primitives = self.ctx.tessellate(output.shapes, scale);
        let pixels = self.painter.paint(&primitives, scale, width, height);
        self.surface
            .present(&self.session, pixels.as_flattened(), width, height)?;
        self.painter.free_textures(&output.textures_delta);
        Ok(())
    }
}

fn css_cursor(icon: CursorIcon) -> &'static str {
    match icon {
        CursorIcon::Default => "default",
        CursorIcon::None => "none",
        CursorIcon::ContextMenu => "context-menu",
        CursorIcon::Help => "help",
        CursorIcon::PointingHand => "pointer",
        CursorIcon::Progress => "progress",
        CursorIcon::Wait => "wait",
        CursorIcon::Cell => "cell",
        CursorIcon::Crosshair => "crosshair",
        CursorIcon::Text => "text",
        CursorIcon::VerticalText => "vertical-text",
        CursorIcon::Alias => "alias",
        CursorIcon::Copy => "copy",
        CursorIcon::Move => "move",
        CursorIcon::NoDrop => "no-drop",
        CursorIcon::NotAllowed => "not-allowed",
        CursorIcon::Grab => "grab",
        CursorIcon::Grabbing => "grabbing",
        CursorIcon::AllScroll => "all-scroll",
        CursorIcon::ResizeHorizontal => "ew-resize",
        CursorIcon::ResizeNeSw => "nesw-resize",
        CursorIcon::ResizeNwSe => "nwse-resize",
        CursorIcon::ResizeVertical => "ns-resize",
        CursorIcon::ResizeEast => "e-resize",
        CursorIcon::ResizeSouthEast => "se-resize",
        CursorIcon::ResizeSouth => "s-resize",
        CursorIcon::ResizeSouthWest => "sw-resize",
        CursorIcon::ResizeWest => "w-resize",
        CursorIcon::ResizeNorthWest => "nw-resize",
        CursorIcon::ResizeNorth => "n-resize",
        CursorIcon::ResizeNorthEast => "ne-resize",
        CursorIcon::ResizeColumn => "col-resize",
        CursorIcon::ResizeRow => "row-resize",
        CursorIcon::ZoomIn => "zoom-in",
        CursorIcon::ZoomOut => "zoom-out",
    }
}
