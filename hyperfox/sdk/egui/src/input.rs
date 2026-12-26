/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

use egui::{
    vec2, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, Pos2, RawInput, Rect, Theme,
    TouchPhase, ViewportId,
};
use hyperfox_plugin_sdk::protocol::{PointerButton, ViewEvent};

/// Collects the browser's events for egui.
#[derive(Default)]
pub struct Input {
    /// In physical pixels, once known.
    pub size: Option<[u32; 2]>,
    scale: f32,
    theme: Option<Theme>,
    focused: bool,
    modifiers: Modifiers,
    events: Vec<Event>,
}

impl Input {
    pub fn add(&mut self, event: ViewEvent) {
        match event {
            ViewEvent::Resize {
                width,
                height,
                scale,
            } => {
                self.size = Some([width, height]);
                self.scale = scale as f32;
            }
            ViewEvent::Theme { dark } => {
                self.theme = Some(if dark { Theme::Dark } else { Theme::Light });
            }
            ViewEvent::FrameShown => {}
            ViewEvent::Focus { focused } => {
                self.focused = focused;
                // The keys may be released somewhere else.
                self.set_modifiers(Modifiers::NONE);
                self.events.push(Event::WindowFocused(focused));
            }
            ViewEvent::PointerMove { x, y } => {
                self.events.push(Event::PointerMoved(self.position(x, y)));
            }
            ViewEvent::PointerLeave => self.events.push(Event::PointerGone),
            ViewEvent::PointerButton {
                x,
                y,
                button,
                pressed,
            } => self.events.push(Event::PointerButton {
                pos: self.position(x, y),
                button: match button {
                    PointerButton::Primary => egui::PointerButton::Primary,
                    PointerButton::Middle => egui::PointerButton::Middle,
                    PointerButton::Secondary => egui::PointerButton::Secondary,
                },
                pressed,
                modifiers: self.modifiers,
            }),
            ViewEvent::Wheel {
                delta_x, delta_y, ..
            } => self.events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(-delta_x as f32, -delta_y as f32) / self.scale,
                phase: TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: self.modifiers,
            }),
            ViewEvent::Key {
                key,
                pressed,
                repeat,
                ctrl,
                shift,
                alt,
                meta,
            } => {
                let is_mac = cfg!(target_os = "macos");
                self.set_modifiers(Modifiers {
                    alt,
                    ctrl,
                    shift,
                    mac_cmd: is_mac && meta,
                    command: if is_mac { meta } else { ctrl },
                });
                if let Some(key) = Key::from_name(&key) {
                    self.events.push(Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat,
                        modifiers: self.modifiers,
                    });
                }
            }
            ViewEvent::Text { text } => self.events.push(Event::Text(text)),
            ViewEvent::Copy => self.events.push(Event::Copy),
            ViewEvent::Cut => self.events.push(Event::Cut),
            ViewEvent::Paste { text } => self.events.push(Event::Paste(text)),
        }
    }

    pub fn take(&mut self, time: f64) -> RawInput {
        let [width, height] = self.size.unwrap_or_default();
        let size = vec2(width as f32, height as f32) / self.scale;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(time),
            events: std::mem::take(&mut self.events),
            focused: self.focused,
            system_theme: self.theme,
            ..RawInput::default()
        };
        let viewport = input.viewports.entry(ViewportId::ROOT).or_default();
        viewport.native_pixels_per_point = Some(self.scale);
        input
    }

    fn position(&self, x: f64, y: f64) -> Pos2 {
        Pos2::new(x as f32, y as f32) / self.scale
    }

    fn set_modifiers(&mut self, modifiers: Modifiers) {
        if modifiers != self.modifiers {
            self.modifiers = modifiers;
            self.events.push(Event::ModifiersChanged(modifiers));
        }
    }
}
