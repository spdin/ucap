//! The dictation window. Recording starts when it opens and ends when it closes.

use crate::dictation::{Dictation, State};
use crate::paths;
use eframe::egui::{self, Align, Button, Color32, Key, Layout, RichText, Sense, Stroke, Vec2, ViewportCommand, vec2};
use std::collections::VecDeque;

pub const SIZE: [f32; 2] = [420.0, 340.0];
const BARS: usize = 48;
const ORANGE: Color32 = Color32::from_rgb(0xd9, 0x48, 0x15);

/// What to do once the current recording has ended.
enum Next {
    Copy,
    Restart,
}

struct Panel {
    dictation: Dictation,
    language: &'static str,
    levels: VecDeque<f32>,
    next: Option<Next>,
    copied: bool,
}

/// Opens the window at `at` (in points) and returns when it closes.
pub fn run(at: Option<[f32; 2]>) -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Ucap")
        .with_app_id("ucap")
        .with_inner_size(SIZE)
        .with_resizable(false)
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false);
    if let Some(at) = at {
        viewport = viewport.with_position(at);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "ucap",
        options,
        Box::new(|cc| {
            let ctx = cc.egui_ctx.clone();
            let mut dictation = Dictation::new(paths::helper, move || ctx.request_repaint());
            let language = paths::language();
            dictation.start(language);
            Ok(Box::new(Panel { dictation, language, levels: VecDeque::from(vec![0.0; BARS]), next: None, copied: false }))
        }),
    )
}

impl Panel {
    fn start(&mut self) {
        self.copied = false;
        self.dictation.start(self.language);
    }

    fn then(&mut self, next: Next) {
        self.next = Some(next);
        self.dictation.stop();
    }

    fn update(&mut self, ctx: &egui::Context) {
        for v in self.dictation.poll() {
            self.levels.pop_front();
            self.levels.push_back(v);
        }
        if self.dictation.active() {
            return;
        }
        self.levels.iter_mut().for_each(|v| *v = 0.0);
        match self.next.take() {
            Some(Next::Restart) if self.dictation.state != State::Error => self.start(),
            Some(Next::Copy) if !self.dictation.text().is_empty() => {
                ctx.copy_text(self.dictation.text());
                self.copied = true;
            }
            _ => {}
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let status = match self.dictation.state {
            State::Idle if self.dictation.timed_out => "Stopped after 15 seconds of silence",
            State::Idle => "Done",
            State::Loading => "Getting ready…",
            State::Recording => "Listening",
            State::Finishing => "Finishing the text…",
            State::Error => "Something went wrong",
        };
        ui.horizontal(|ui| {
            let title = ui.add(egui::Label::new(RichText::new(status).strong().size(15.0)).selectable(false).sense(Sense::drag()));
            if title.drag_started() {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                for (code, label) in [("en", "EN"), ("id", "ID")] {
                    if choice(ui, label, self.language == code).clicked() && self.language != code {
                        self.language = code;
                        paths::set_language(code);
                        if self.dictation.active() {
                            self.then(Next::Restart);
                        }
                    }
                }
            });
        });
    }

    fn wave(&self, ui: &mut egui::Ui) {
        let (area, painter) = ui.allocate_painter(vec2(ui.available_width(), 48.0), Sense::hover());
        let step = area.rect.width() / BARS as f32;
        for (i, v) in self.levels.iter().enumerate() {
            let center = area.rect.left_center() + vec2((i as f32 + 0.5) * step, 0.0);
            let size = vec2(step * 0.6, (v * area.rect.height()).max(2.0));
            painter.rect_filled(egui::Rect::from_center_size(center, size), 1.0, ORANGE);
        }
    }

    fn text(&self, ui: &mut egui::Ui) {
        let height = ui.available_height() - 46.0;
        egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).max_height(height).show(ui, |ui| {
            let text = self.dictation.text();
            if !text.is_empty() {
                ui.label(RichText::new(&text).size(16.0).color(ui.visuals().strong_text_color()));
            }
            if !self.dictation.message.is_empty() {
                ui.label(&self.dictation.message);
            } else if text.is_empty() {
                ui.weak(if self.dictation.active() { "Start talking…" } else { "No speech was recognized." });
            }
        });
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let size = vec2((ui.available_width() - ui.spacing().item_spacing.x) / 2.0, 34.0);
        ui.horizontal(|ui| {
            let finishing = self.dictation.state == State::Finishing;
            let active = self.dictation.active();
            if ui.add_enabled(!finishing, Button::new(if active { "Stop" } else { "Continue" }).min_size(size)).clicked() {
                if active { self.dictation.stop() } else { self.start() }
            }
            let label = RichText::new(if self.copied { "Copied" } else { "Copy" }).color(Color32::WHITE);
            let copy = Button::new(label).fill(ORANGE).min_size(size);
            if ui.add_enabled(!finishing && !self.dictation.text().is_empty(), copy).clicked() {
                self.then(Next::Copy);
            }
        });
    }
}

fn choice(ui: &mut egui::Ui, label: &str, chosen: bool) -> egui::Response {
    let button = if chosen { Button::new(RichText::new(label).color(Color32::WHITE)).fill(ORANGE) } else { Button::new(label) };
    ui.add(button.min_size(Vec2::new(34.0, 24.0)))
}

impl eframe::App for Panel {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.update(&ctx);
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let border = Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
        egui::Frame::new().fill(ui.visuals().panel_fill).stroke(border).inner_margin(20.0).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
            self.header(ui);
            self.wave(ui);
            self.text(ui);
            self.footer(ui);
        });
        // a copy that waited for nothing is done in the next frame
        if self.next.is_some() {
            ctx.request_repaint();
        }
    }
}
