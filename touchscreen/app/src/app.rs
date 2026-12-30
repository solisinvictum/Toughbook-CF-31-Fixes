//! The user interface.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use cf31_calib::Fit;
use cf31_calib::panel::FindError;
use eframe::egui::{
    self, Align2, Button, CentralPanel, Color32, CursorIcon, FontId, Key, Pos2, Rect, RichText,
    Sense, Stroke, TextStyle, Ui, Vec2, ViewportCommand, vec2,
};

use crate::lang::Lang;
use crate::save::{self, Calibration, Failure, KwinDiffers};
use crate::session::{GRIDS, Session, Step};
use crate::touch::{self, Event, Reader};

const ACCENT: Color32 = Color32::from_rgb(0x2f, 0x8f, 0xe0);
const GOOD: Color32 = Color32::from_rgb(0x2e, 0xa0, 0x5a);
const BAD: Color32 = Color32::from_rgb(0xd8, 0x4a, 0x3a);
/// Width of the visible area in millimetres, for the error display.
const WIDTH_MM: f64 = 264.0;
const FULLSCREEN_TIMEOUT: Duration = Duration::from_secs(3);

type Saved = Result<Result<(), KwinDiffers>, Failure>;

struct Note {
    good: bool,
    text: String,
}

enum Page {
    Start,
    Targets {
        session: Session,
        reader: Reader,
        hint: String,
        /// Start of the wait for the full screen, `None` once it is reached.
        waiting: Option<Instant>,
    },
    Saving {
        result: Receiver<Saved>,
        /// Set after a calibration, missing for reset and restore.
        fit: Option<Fit>,
    },
    Test {
        strokes: Vec<Vec<Pos2>>,
        drawing: bool,
    },
}

pub struct App {
    lang: Lang,
    grid: usize,
    page: Page,
    note: Option<Note>,
    current: Calibration,
    previous: Option<Calibration>,
}

/// Index and size in pixels of the built-in screen.
fn builtin_screen(frame: &eframe::Frame) -> Option<(usize, Vec2)> {
    let monitors: Vec<_> = frame.winit_window()?.available_monitors().collect();
    let index = monitors
        .iter()
        .position(|m| m.name().is_some_and(|n| n.starts_with("LVDS")))
        // A single screen without a name can only be the built-in one.
        .or((monitors.len() == 1 && monitors[0].name().is_none()).then_some(0))?;
    let size = monitors[index].size();
    Some((index, vec2(size.width as f32, size.height as f32)))
}

fn covers(ui: &Ui, frame: &eframe::Frame) -> bool {
    let Some((index, screen)) = builtin_screen(frame) else {
        return false;
    };
    let Some(window) = frame.winit_window() else {
        return false;
    };
    // Another screen may have the same size.
    if window
        .current_monitor()
        .is_some_and(|m| window.available_monitors().nth(index) != Some(m))
    {
        return false;
    }
    let size = ui.ctx().viewport_rect().size() * ui.ctx().pixels_per_point();
    (size.x - screen.x).abs() <= screen.x * 0.005 && (size.y - screen.y).abs() <= screen.y * 0.005
}

fn at(rect: Rect, (x, y): (f64, f64)) -> Pos2 {
    rect.lerp_inside(vec2(x as f32, y as f32))
}

fn cross(ui: &Ui, center: Pos2, radius: f32, stroke: Stroke) {
    let painter = ui.painter();
    painter.line_segment(
        [center - vec2(radius, 0.0), center + vec2(radius, 0.0)],
        stroke,
    );
    painter.line_segment(
        [center - vec2(0.0, radius), center + vec2(0.0, radius)],
        stroke,
    );
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.all_styles_mut(|style| {
            style
                .text_styles
                .insert(TextStyle::Body, FontId::proportional(17.0));
            style
                .text_styles
                .insert(TextStyle::Button, FontId::proportional(18.0));
            style
                .text_styles
                .insert(TextStyle::Heading, FontId::proportional(26.0));
            style.spacing.item_spacing = vec2(10.0, 10.0);
        });
        let mut app = Self {
            lang: Lang::detect(),
            grid: 3,
            page: Page::Start,
            note: None,
            current: None,
            previous: None,
        };
        app.reload();
        if let Err(e) = touch::node() {
            app.note = Some(app.bad(app.touch_error(&e)));
        }
        app
    }

    fn reload(&mut self) {
        self.current = save::current();
        self.previous = save::previous();
    }

    fn good(&self, text: impl Into<String>) -> Note {
        Note {
            good: true,
            text: text.into(),
        }
    }

    fn bad(&self, text: impl Into<String>) -> Note {
        Note {
            good: false,
            text: text.into(),
        }
    }

    fn touch_error(&self, error: &touch::Error) -> String {
        let l = self.lang;
        match error {
            touch::Error::Panel(FindError::MouseMode) => l
                .t(
                    "Das Panel arbeitet als Maus. Stell im BIOS unter „Main“ den „Touchscreen Mode“ auf „Tablet Mode“.",
                    "The panel works as a mouse. In the BIOS under \"Main\", set \"Touchscreen Mode\" to \"Tablet Mode\".",
                )
                .into(),
            touch::Error::Panel(FindError::NotFound) => l
                .t(
                    "Kein CF-31-Touchscreen gefunden.",
                    "No CF-31 touchscreen found.",
                )
                .into(),
            touch::Error::Panel(FindError::Ambiguous) => l
                .t(
                    "Mehr als ein passender Touchscreen gefunden.",
                    "More than one matching touchscreen found.",
                )
                .into(),
            touch::Error::Denied => l
                .t(
                    "Kein Leserecht auf den Touchscreen. Das haben nur Administratoren (Gruppe „wheel“).",
                    "No read access to the touchscreen. Only administrators have it (group \"wheel\").",
                )
                .into(),
            touch::Error::Panel(FindError::Io(e)) | touch::Error::Io(e) => format!(
                "{} {e}",
                l.t("Der Touchscreen antwortet nicht:", "The touchscreen does not respond:")
            ),
        }
    }

    fn failure(&self, failure: &Failure) -> String {
        let l = self.lang;
        match failure {
            Failure::NotAuthorised => l
                .t(
                    "Nicht mit dem Passwort bestätigt, nichts geändert.",
                    "Not confirmed with the password, nothing changed.",
                )
                .into(),
            Failure::NotInstalled => l
                .t(
                    "Das Hilfsprogramm fehlt, bitte das Paket neu installieren.",
                    "The helper program is missing, please reinstall the package.",
                )
                .into(),
            Failure::Unchanged(e) => {
                format!("{} {e}", l.t("Nichts geändert:", "Nothing changed:"))
            }
            Failure::RolledBack(e) => format!(
                "{} {e}",
                l.t(
                    "Speichern fehlgeschlagen, der alte Stand gilt weiter:",
                    "Saving failed, the old state still applies:"
                )
            ),
            Failure::Broken(e) => format!(
                "{} {e}",
                l.t(
                    "Speichern fehlgeschlagen. Starte neu und prüfe den Touchscreen:",
                    "Saving failed. Restart and check the touchscreen:"
                )
            ),
        }
    }

    fn fullscreen(&mut self, ui: &Ui, frame: &eframe::Frame) -> bool {
        let Some((index, _)) = builtin_screen(frame) else {
            self.note = Some(self.bad(self.lang.t(
                "Der eingebaute Bildschirm ist aus oder wurde nicht gefunden.",
                "The built-in screen is off or was not found.",
            )));
            return false;
        };
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::SetMonitor(index));
        true
    }

    fn show_start(&mut self, ui: &Ui) {
        self.page = Page::Start;
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Fullscreen(false));
    }

    fn calibrate(&mut self, ui: &Ui, frame: &eframe::Frame) {
        self.note = None;
        if self.fullscreen(ui, frame) {
            let ctx = ui.ctx().clone();
            self.page = Page::Targets {
                session: Session::new(self.grid),
                reader: Reader::start(move || ctx.request_repaint()),
                hint: String::new(),
                waiting: Some(Instant::now()),
            };
        }
    }

    fn test(&mut self, ui: &Ui, frame: &eframe::Frame) {
        if self.fullscreen(ui, frame) {
            self.page = Page::Test {
                strokes: Vec::new(),
                drawing: false,
            };
        }
    }

    /// Replacing the page also releases the panel, which the helper reconnects.
    fn save(&mut self, ui: &Ui, wanted: Calibration, fit: Option<Fit>) {
        self.note = None;
        if ui.input(|i| i.viewport().close_requested()) {
            ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
        }
        let (sender, result) = channel();
        self.page = Page::Saving { result, fit };
        // The password dialog must not end up behind a full screen window.
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Fullscreen(false));
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = sender.send(save::store(&wanted));
            ctx.request_repaint();
        });
    }

    fn start_page(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let l = self.lang;
        let mut chosen = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                ui.heading(l.t("Touchscreen kalibrieren", "Calibrate the touchscreen"));
                ui.label(if self.current.is_some() {
                    l.t(
                        "Eine Kalibrierung ist gespeichert.",
                        "A calibration is stored.",
                    )
                } else {
                    l.t(
                        "Werkszustand, keine Kalibrierung.",
                        "Factory state, no calibration.",
                    )
                });
                ui.add_space(8.0);
                ui.label(l.t(
                    "Anzahl der Punkte (mehr Punkte messen genauer):",
                    "Number of points (more points measure better):",
                ));
                ui.horizontal(|ui| {
                    let width = 84.0;
                    let gaps = ui.spacing().item_spacing.x * (GRIDS.len() - 1) as f32;
                    let used = width * GRIDS.len() as f32 + gaps;
                    ui.add_space(((ui.available_width() - used) / 2.0).max(0.0));
                    for grid in GRIDS {
                        let button = Button::selectable(
                            self.grid == grid,
                            RichText::new((grid * grid).to_string()).size(22.0),
                        )
                        .frame_when_inactive(true)
                        .min_size(vec2(width, 52.0));
                        if ui.add(button).clicked() {
                            self.grid = grid;
                        }
                    }
                });
                ui.add_space(4.0);
                let wide = |text: RichText| Button::new(text).min_size(vec2(400.0, 50.0));
                let main = wide(
                    RichText::new(l.t("Kalibrieren", "Calibrate"))
                        .size(22.0)
                        .color(Color32::WHITE),
                )
                .fill(ACCENT);
                if ui.add(main).clicked() {
                    chosen = Some(0);
                }
                if ui
                    .add(wide(l.t("Testfläche", "Test area").into()))
                    .clicked()
                {
                    chosen = Some(1);
                }
                let previous = self.previous.is_some_and(|p| p != self.current);
                if ui
                    .add_enabled(
                        previous,
                        wide(l.t("Vorherige Kalibrierung", "Previous calibration").into()),
                    )
                    .clicked()
                {
                    chosen = Some(2);
                }
                if ui
                    .add_enabled(
                        self.current.is_some(),
                        wide(l.t("Zurücksetzen", "Reset").into()),
                    )
                    .clicked()
                {
                    chosen = Some(3);
                }
                if let Some(note) = &self.note {
                    ui.add_space(4.0);
                    ui.colored_label(if note.good { GOOD } else { BAD }, &note.text);
                }
            });
        });
        match chosen {
            Some(0) => self.calibrate(ui, frame),
            Some(1) => {
                self.note = None;
                self.test(ui, frame);
            }
            Some(2) => {
                if let Some(previous) = self.previous {
                    self.save(ui, previous, None);
                }
            }
            Some(3) => self.save(ui, None, None),
            _ => {}
        }
    }

    fn targets_page(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let l = self.lang;
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.show_start(ui);
            self.note = Some(self.good(l.t(
                "Abgebrochen, nichts geändert.",
                "Cancelled, nothing changed.",
            )));
            return;
        }
        let covered = covers(ui, frame);
        let Page::Targets {
            session,
            reader,
            hint,
            waiting,
        } = &mut self.page
        else {
            return;
        };

        let mut failed = None;
        let mut done = None;
        if covered {
            *waiting = None;
        } else {
            let since = *waiting.get_or_insert_with(Instant::now);
            if since.elapsed() > FULLSCREEN_TIMEOUT {
                failed = Some(None);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        while let Some(event) = reader.next() {
            match event {
                Event::Failed(e) => failed = Some(Some(e)),
                // The targets are not where they belong yet.
                _ if !covered || done.is_some() => {}
                Event::Unsteady => {
                    *hint = l
                        .t(
                            "Nicht erkannt: ruhig und etwas länger drücken.",
                            "Not recognised: press steadily and a little longer.",
                        )
                        .into();
                }
                Event::Tap(raw) => match session.tap(raw) {
                    Step::Next => hint.clear(),
                    Step::Repeat(1) => {
                        *hint = l
                            .t(
                                "Ein Punkt lag daneben, bitte noch einmal.",
                                "One point was off, please tap it again.",
                            )
                            .into();
                    }
                    Step::Repeat(n) => {
                        *hint = match l {
                            Lang::De => format!("{n} Punkte lagen daneben, bitte noch einmal."),
                            Lang::En => format!("{n} points were off, please tap them again."),
                        };
                    }
                    Step::RepeatAll => {
                        *hint = l
                            .t(
                                "Die Punkte passen nicht zusammen, bitte alle noch einmal.",
                                "The points do not match, please tap all of them again.",
                            )
                            .into();
                    }
                    Step::Implausible => {
                        *hint = l
                            .t(
                                "Das Ergebnis kann nicht stimmen, bitte alle noch einmal.",
                                "The result cannot be right, please tap all points again.",
                            )
                            .into();
                    }
                    Step::Done(fit) => done = Some(fit),
                },
            }
        }
        if let Some(error) = failed {
            let text = match error {
                Some(e) => self.touch_error(&e),
                None => l
                    .t(
                        "Das Vollbild auf dem eingebauten Bildschirm kam nicht zustande.",
                        "Could not fill the built-in screen.",
                    )
                    .into(),
            };
            self.show_start(ui);
            self.note = Some(self.bad(text));
            return;
        }
        if let Some(fit) = done {
            self.save(ui, Some(fit.matrix), Some(fit));
            return;
        }

        ui.ctx().set_cursor_icon(CursorIcon::None);
        let rect = ui.ctx().viewport_rect();
        ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
        if !covered {
            return;
        }
        if let Some(target) = session.target() {
            let center = at(rect, target);
            ui.painter()
                .circle_stroke(center, 26.0, Stroke::new(3.0, ACCENT));
            cross(ui, center, 40.0, Stroke::new(1.5, Color32::BLACK));
            ui.painter().circle_filled(center, 3.0, BAD);
        }
        // Between two rows of targets.
        let y = match session.grid() {
            3 => 0.3,
            5 => 0.4,
            _ => 0.5,
        };
        let middle = at(rect, (0.5, y));
        let (number, total) = session.progress();
        let text = match l {
            Lang::De => format!("Punkt {number} von {total}: Mitte des Kreuzes drücken"),
            Lang::En => format!("Point {number} of {total}: press the centre of the cross"),
        };
        let painter = ui.painter();
        painter.text(
            middle - vec2(0.0, 26.0),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(22.0),
            Color32::BLACK,
        );
        painter.text(
            middle,
            Align2::CENTER_CENTER,
            l.t("Esc bricht ab", "Esc cancels"),
            FontId::proportional(16.0),
            Color32::DARK_GRAY,
        );
        painter.text(
            middle + vec2(0.0, 26.0),
            Align2::CENTER_CENTER,
            hint.as_str(),
            FontId::proportional(18.0),
            BAD,
        );
    }

    fn saving_page(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let l = self.lang;
        let Page::Saving { result, fit } = &self.page else {
            return;
        };
        let fit = *fit;
        let saved = match result.try_recv() {
            Ok(saved) => saved,
            Err(TryRecvError::Disconnected) => Err(Failure::Broken("internal error".into())),
            Err(TryRecvError::Empty) => {
                // The helper would go on alone and nobody would see the result.
                if ui.input(|i| i.viewport().close_requested()) {
                    ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
                }
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.35);
                    ui.add(egui::Spinner::new().size(48.0));
                    ui.label(l.t(
                        "Speichern: bitte das Admin-Passwort eingeben.",
                        "Saving: please enter the administrator password.",
                    ));
                });
                return;
            }
        };
        self.reload();
        self.page = Page::Start;
        let stored = matches!(saved, Ok(Ok(())));
        self.note = Some(match saved {
            Err(failure) => self.bad(self.failure(&failure)),
            Ok(Err(KwinDiffers)) => self.bad(l.t(
                "Gespeichert, aber KDE übernimmt den Wert nicht. Melde dich ab und wieder an.",
                "Saved, but KDE does not use the value. Log out and in again.",
            )),
            Ok(Ok(())) => {
                let text = match fit {
                    Some(fit) => {
                        let mm = |e: f64| l.number(e * WIDTH_MM);
                        let (mean, max) = (mm(fit.mean_error), mm(fit.max_error));
                        match l {
                            Lang::De => format!(
                                "Gespeichert und aktiv. Abweichung im Schnitt {mean} mm, höchstens {max} mm."
                            ),
                            Lang::En => format!(
                                "Saved and active. Deviation {mean} mm on average, {max} mm at most."
                            ),
                        }
                    }
                    None => l.t("Gespeichert und aktiv.", "Saved and active.").into(),
                };
                self.good(text)
            }
        });
        // May replace the note if the screen is gone.
        if stored && fit.is_some() {
            self.test(ui, frame);
        }
        ui.ctx().request_repaint();
    }

    fn test_page(&mut self, ui: &mut Ui) {
        let l = self.lang;
        let mut leave = ui.input(|i| i.key_pressed(Key::Escape));
        let Page::Test { strokes, drawing } = &mut self.page else {
            return;
        };
        let rect = ui.ctx().viewport_rect();
        let area = ui.interact(rect, ui.scope_id().with("canvas"), Sense::drag());
        ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
        for y in [0.1, 0.5, 0.9] {
            for x in [0.1, 0.5, 0.9] {
                cross(ui, at(rect, (x, y)), 14.0, Stroke::new(1.0, Color32::GRAY));
            }
        }
        // Every event counts, one frame may contain several movements.
        ui.input(|i| {
            for event in &i.events {
                match *event {
                    egui::Event::PointerButton { pos, pressed, .. } => {
                        *drawing = pressed && area.is_pointer_button_down_on();
                        if *drawing {
                            strokes.push(vec![pos]);
                        }
                    }
                    egui::Event::PointerMoved(pos) if *drawing => {
                        if let Some(stroke) = strokes.last_mut() {
                            stroke.push(pos);
                        }
                    }
                    _ => {}
                }
            }
        });
        for stroke in strokes.iter() {
            if let Some(&first) = stroke.first() {
                ui.painter().circle_filled(first, 3.0, ACCENT);
            }
            ui.painter().line(stroke.clone(), Stroke::new(3.0, ACCENT));
        }

        let mut clear = false;
        let bar = Rect::from_center_size(at(rect, (0.5, 0.3)), vec2(rect.width() * 0.7, 120.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
            ui.vertical_centered(|ui| {
                let dark = |text: &str| RichText::new(text).color(Color32::BLACK);
                if let Some(note) = &self.note {
                    ui.add(
                        egui::Label::new(RichText::new(&note.text).color(GOOD)).selectable(false),
                    );
                }
                ui.add(
                    egui::Label::new(dark(l.t(
                        "Male mit dem Finger und triff die Kreuze.",
                        "Draw with your finger and hit the crosses.",
                    )))
                    .selectable(false),
                );
                ui.horizontal(|ui| {
                    let size = vec2(150.0, 48.0);
                    ui.add_space((ui.available_width() - 2.0 * size.x - 10.0) / 2.0);
                    let button = |text| {
                        Button::new(RichText::new(text).color(Color32::WHITE))
                            .fill(ACCENT)
                            .min_size(size)
                    };
                    clear = ui.add(button(l.t("Leeren", "Clear"))).clicked();
                    leave |= ui.add(button(l.t("Fertig", "Done"))).clicked();
                });
            });
        });
        if clear {
            strokes.clear();
            *drawing = false;
        }
        if leave {
            self.show_start(ui);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        CentralPanel::default().show(ui, |ui| match self.page {
            Page::Start => self.start_page(ui, frame),
            Page::Targets { .. } => self.targets_page(ui, frame),
            Page::Saving { .. } => self.saving_page(ui, frame),
            Page::Test { .. } => self.test_page(ui),
        });
    }
}
