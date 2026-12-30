//! The user interface.

use std::time::{Duration, Instant};

use cf31_battery_core::reading::load_history;
use cf31_battery_core::report::{self, HistoryRow};
use cf31_battery_core::{Battery, Date, Entry, Lang, Problem, Reading};
use eframe::egui::{
    self, Align, CentralPanel, Color32, FontId, Grid, Layout, ProgressBar, RichText, ScrollArea,
    TextStyle, Ui, vec2,
};

const ACCENT: Color32 = Color32::from_rgb(0x2f, 0x8f, 0xe0);
const GOOD: Color32 = Color32::from_rgb(0x2e, 0xa0, 0x5a);
const WARN: Color32 = Color32::from_rgb(0xc8, 0x82, 0x14);
const BAD: Color32 = Color32::from_rgb(0xd8, 0x4a, 0x3a);
const REFRESH: Duration = Duration::from_secs(2);

pub struct App {
    lang: Lang,
    reading: Result<Reading, Problem>,
    history: Vec<Entry>,
    today: Option<Date>,
    loaded: Instant,
    copied: Option<Instant>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.all_styles_mut(|style| {
            let mut font = |style_name, size| {
                style.text_styles.insert(style_name, FontId::proportional(size));
            };
            font(TextStyle::Body, 16.0);
            font(TextStyle::Button, 17.0);
            font(TextStyle::Heading, 24.0);
            font(TextStyle::Small, 14.0);
            style.spacing.item_spacing = vec2(8.0, 8.0);
            style.spacing.interact_size.y = 36.0;
        });
        Self {
            lang: Lang::detect(),
            reading: Reading::load(),
            history: load_history(),
            today: Date::today().ok(),
            loaded: Instant::now(),
            copied: None,
        }
    }

    fn refresh(&mut self, ui: &Ui) {
        if self.loaded.elapsed() >= REFRESH {
            self.reading = Reading::load();
            self.history = load_history();
            self.today = Date::today().ok();
            self.loaded = Instant::now();
        }
        ui.ctx().request_repaint_after(REFRESH);
    }

    fn footer(&mut self, ui: &mut Ui) {
        let l = self.lang;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Ok(reading) = &self.reading {
                let recent = self.copied.is_some_and(|c| c.elapsed() < Duration::from_secs(4));
                let label = if recent {
                    l.t("Kopiert", "Copied")
                } else {
                    l.t("Als Text kopieren", "Copy as text")
                };
                if ui.button(label).clicked() {
                    ui.ctx().copy_text(report::text(l, reading, self.today));
                    self.copied = Some(Instant::now());
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.label(RichText::new(report::read_ago(l, reading.age)).small());
                });
            }
        });
    }

    fn battery(&self, ui: &mut Ui, index: usize, power_supply: bool, b: &Battery) {
        let l = self.lang;
        ui.heading(report::title(l, index, b));
        if let Some(level) = b.level() {
            let color = match level {
                0..=10 => BAD,
                11..=25 => WARN,
                _ => ACCENT,
            };
            bar(ui, l.t("Ladestand", "Charge"), level, color);
        }
        if let Some(health) = b.health() {
            let color = match health {
                _ if b.health_doubtful() => WARN,
                0..=49 => BAD,
                50..=74 => WARN,
                _ => GOOD,
            };
            bar(ui, l.t("Zustand", "Health"), health, color);
        }
        if b.health_doubtful() {
            ui.label(RichText::new(report::doubt(l)).color(WARN));
        }
        Grid::new(("values", index)).num_columns(2).striped(true).min_row_height(24.0).show(ui, |ui| {
            // Known values are already shown as bars.
            let bars = [
                b.level().map(|_| l.t("Ladestand", "Charge")),
                b.health().map(|_| l.t("Zustand", "Health")),
            ];
            let rows = report::rows(l, power_supply, b, self.today);
            for row in rows.into_iter().filter(|r| !bars.contains(&Some(r.label))) {
                ui.label(row.label);
                ui.label(RichText::new(row.value).strong());
                ui.end_row();
            }
        });
        let Some(entry) = self.today.and_then(|t| Entry::new(t, b)) else { return };
        let rows = report::history_rows(l, &self.history, &entry);
        if rows.is_empty() {
            return;
        }
        ui.add_space(8.0);
        ui.label(RichText::new(l.t("Verlauf", "History")).size(19.0));
        ui.label(
            RichText::new(report::wear(l, &self.history, &entry).unwrap_or_else(|| {
                l.t(
                    "Die Aufzeichnung hat begonnen. Hier erscheint jeder Tag, an dem sich etwas ändert.",
                    "Recording has started. Every day with a change will appear here.",
                )
                .to_string()
            }))
            .small(),
        );
        Grid::new(("history", index)).num_columns(4).striped(true).min_row_height(22.0).show(ui, |ui| {
            let mut line = |r: HistoryRow, head: bool| {
                for text in [r.date, r.cycles, r.full, r.health] {
                    let text = RichText::new(text);
                    ui.label(if head { text } else { text.strong() });
                }
                ui.end_row();
            };
            line(report::history_head(l), true);
            // The newest first.
            for row in rows.into_iter().rev() {
                line(row, false);
            }
        });
    }
}

fn bar(ui: &mut Ui, label: &str, percent: u32, color: Color32) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(90.0, 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(90.0);
            ui.label(label);
        });
        ui.add(
            ProgressBar::new(percent as f32 / 100.0)
                .fill(color)
                .desired_height(24.0)
                .text(RichText::new(format!("{percent} %")).strong()),
        );
    });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.refresh(ui);
        egui::Panel::bottom("footer").min_size(48.0).show(ui, |ui| self.footer(ui));
        CentralPanel::default().show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let l = self.lang;
                let reading = match &self.reading {
                    Ok(reading) => reading,
                    Err(problem) => {
                        ui.label(RichText::new(problem.text(l)).color(BAD));
                        return;
                    }
                };
                if reading.is_old() {
                    ui.label(RichText::new(report::old_data(l)).color(BAD));
                }
                let snapshot = &reading.snapshot;
                if snapshot.batteries.iter().all(Option::is_none) {
                    ui.label(report::no_battery(l));
                }
                let mut first = true;
                for (i, battery) in snapshot.batteries.iter().enumerate() {
                    if let Some(battery) = battery {
                        if !std::mem::take(&mut first) {
                            ui.separator();
                        }
                        self.battery(ui, i, snapshot.power_supply, battery);
                    }
                }
            });
        });
    }
}
