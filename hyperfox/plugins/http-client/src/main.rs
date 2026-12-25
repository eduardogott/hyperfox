/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#![cfg_attr(windows, windows_subsystem = "windows")]

mod request;
mod store;

use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui::{self, Color32, Key, RichText, TextEdit, ViewportCommand};
use hyperfox_plugin_sdk::{HostEvent, Session};

use request::{Header, Request, Response, METHODS};
use store::Store;

/// Laying out more text than this on every frame makes the window sluggish.
const MAX_SHOWN: usize = 256 * 1024;

const OK_COLOR: Color32 = Color32::from_rgb(0x2a, 0x9d, 0x5c);
const ERROR_COLOR: Color32 = Color32::from_rgb(0xe2, 0x4b, 0x4b);

#[derive(PartialEq)]
enum RequestTab {
    Headers,
    Body,
}

#[derive(PartialEq)]
enum ResponseTab {
    Body,
    Headers,
}

struct Pending {
    agent: ureq::Agent,
    result: Receiver<Result<Response, String>>,
}

struct HttpClient {
    session: Session,
    events: Receiver<HostEvent>,
    website: String,
    is_ready: bool,

    store: Result<Store, String>,
    name: String,
    request: Request,
    pending: Option<Pending>,
    response: Option<Result<Response, String>>,
    notice: Option<String>,
    request_tab: RequestTab,
    response_tab: ResponseTab,
}

impl HttpClient {
    fn new(ctx: &egui::Context) -> std::io::Result<Self> {
        let (sender, events) = mpsc::channel();
        let repaint = ctx.clone();
        let session = Session::start(move |event| {
            let _ = sender.send(event);
            repaint.request_repaint();
        })?;
        let init = session.init();
        let store = Store::load(Path::new(&init.data_dir))
            .map_err(|e| format!("Saved requests can't be read: {e}"));
        Ok(Self {
            website: init.url.clone(),
            session,
            events,
            is_ready: false,
            store,
            name: String::new(),
            request: Request::default(),
            pending: None,
            response: None,
            notice: None,
            request_tab: RequestTab::Headers,
            response_tab: ResponseTab::Body,
        })
    }

    fn send(&mut self, ctx: &egui::Context) {
        let request = self.request.clone();
        let agent = request::agent(&request);
        let (sender, result) = mpsc::channel();
        self.pending = Some(Pending {
            agent: agent.clone(),
            result,
        });
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = sender.send(request::send(&agent, &request));
            ctx.request_repaint();
        });
    }

    fn cancel(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending.agent.shutdown();
        }
    }

    fn receive(&mut self) {
        let Some(pending) = &self.pending else {
            return;
        };
        self.response = Some(match pending.result.try_recv() {
            Ok(response) => response,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The request failed unexpectedly.".into()),
        });
        self.pending = None;
    }

    fn saved_requests(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.heading("Saved");
            if ui.button("New").clicked() {
                self.cancel();
                self.name.clear();
                self.request = Request::default();
                self.response = None;
            }
        });
        let store = match &mut self.store {
            Ok(store) => store,
            Err(e) => {
                ui.colored_label(ERROR_COLOR, e.as_str());
                return;
            }
        };

        let mut result = Ok(());
        ui.horizontal(|ui| {
            let name = self.name.trim();
            if ui
                .add_enabled(!name.is_empty(), egui::Button::new("Save"))
                .clicked()
            {
                result = store.save(name, &self.request);
            }
            ui.add(TextEdit::singleline(&mut self.name).hint_text("Name"));
        });
        ui.separator();

        let mut deleted = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (index, saved) in store.requests.iter().enumerate() {
                let label = format!("{}  {}", saved.request.method, saved.name);
                let entry = ui.selectable_label(saved.name == self.name, label);
                if entry.clicked() {
                    self.name.clone_from(&saved.name);
                    self.request = saved.request.clone();
                }
                entry.context_menu(|ui| {
                    if ui.button("Delete").clicked() {
                        deleted = Some(index);
                        ui.close();
                    }
                });
            }
        });
        if let Some(index) = deleted {
            result = store.delete(index);
        }
        if let Err(e) = result {
            self.notice = Some(format!("Couldn't save: {e}"));
        }
    }

    fn address_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("method")
                .selected_text(&self.request.method)
                .width(90.0)
                .show_ui(ui, |ui| {
                    for method in METHODS {
                        ui.selectable_value(&mut self.request.method, method.into(), method);
                    }
                });
            let url = ui.add(
                TextEdit::singleline(&mut self.request.url)
                    .hint_text("https://api.example.com/items")
                    .desired_width(ui.available_width() - 80.0),
            );
            if self.pending.is_some() {
                if ui.button("Cancel").clicked() {
                    self.cancel();
                }
                ui.spinner();
                return;
            }
            let entered = url.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let can_send = !self.request.url.trim().is_empty();
            let clicked = ui
                .add_enabled(can_send, egui::Button::new("Send"))
                .clicked();
            if clicked || (entered && can_send) {
                self.send(ui.ctx());
            }
        });
    }

    fn request_editor(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.request_tab, RequestTab::Headers, "Headers");
            ui.selectable_value(&mut self.request_tab, RequestTab::Body, "Body");
            ui.checkbox(&mut self.request.follow_redirects, "Follow redirects");
        });
        egui::ScrollArea::vertical()
            .id_salt("request")
            .max_height(160.0)
            .show(ui, |ui| match self.request_tab {
                RequestTab::Headers => self.header_editor(ui),
                RequestTab::Body => {
                    ui.add(
                        TextEdit::multiline(&mut self.request.body)
                            .code_editor()
                            .desired_rows(6)
                            .desired_width(f32::INFINITY),
                    );
                }
            });
    }

    fn header_editor(&mut self, ui: &mut egui::Ui) {
        let headers = &mut self.request.headers;
        let mut removed = None;
        for (index, header) in headers.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut header.name)
                        .hint_text("Name")
                        .desired_width(180.0),
                );
                ui.add(
                    TextEdit::singleline(&mut header.value)
                        .hint_text("Value")
                        .desired_width(ui.available_width() - 70.0),
                );
                if ui.button("Remove").clicked() {
                    removed = Some(index);
                }
            });
        }
        if let Some(index) = removed {
            headers.remove(index);
        }
        if ui.button("Add header").clicked() {
            headers.push(Header::default());
        }
    }

    fn response_view(&mut self, ui: &mut egui::Ui) {
        let response = match &self.response {
            None => return,
            Some(Err(e)) => {
                ui.colored_label(ERROR_COLOR, e.as_str());
                return;
            }
            Some(Ok(response)) => response,
        };
        let mut shown = match self.response_tab {
            ResponseTab::Body => response.body.as_str(),
            ResponseTab::Headers => response.headers.as_str(),
        };
        ui.horizontal(|ui| {
            let color = if response.ok { OK_COLOR } else { ERROR_COLOR };
            ui.label(RichText::new(&response.status).color(color).strong());
            ui.label(format!("{} ms", response.elapsed.as_millis()));
            ui.label(format!("{} bytes", response.size));
            ui.selectable_value(&mut self.response_tab, ResponseTab::Body, "Body");
            ui.selectable_value(&mut self.response_tab, ResponseTab::Headers, "Headers");
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(shown.into());
            }
        });
        if shown.len() > MAX_SHOWN {
            shown = &shown[..shown.floor_char_boundary(MAX_SHOWN)];
            ui.label("Only the beginning is shown. Copy takes all of it.");
        }
        egui::ScrollArea::both()
            .id_salt("response")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut shown)
                        .code_editor()
                        .desired_width(f32::INFINITY),
                );
            });
    }
}

impl eframe::App for HttpClient {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !self.is_ready {
            self.is_ready = true;
            if self.session.ready().is_err() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        while let Ok(event) = self.events.try_recv() {
            match event {
                HostEvent::OpenUrl(url) => {
                    self.website = url;
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                // Only sent to plugins shown in a tab.
                HostEvent::View(_) => {}
                HostEvent::Shutdown => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
        self.receive();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        egui::Panel::left("saved")
            .default_size(220.0)
            .show(ui, |ui| self.saved_requests(ui));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Open original website").clicked() {
                    if let Err(e) = self.session.open_in_browser(&self.website) {
                        self.notice = Some(format!("Couldn't reach the browser: {e}"));
                    }
                }
                if let Some(notice) = &self.notice {
                    ui.colored_label(ERROR_COLOR, notice);
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            self.address_bar(ui);
            ui.separator();
            self.request_editor(ui);
            ui.separator();
            self.response_view(ui);
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("HTTP Client")
            .with_app_id("org.hyperfox.http-client")
            .with_inner_size([960.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "HTTP Client",
        options,
        Box::new(|cc| Ok(Box::new(HttpClient::new(&cc.egui_ctx)?))),
    )
}
