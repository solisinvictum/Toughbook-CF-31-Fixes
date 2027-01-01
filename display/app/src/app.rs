//! The user interface.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Button, CentralPanel, Color32, FontId, RichText, Slider, TextStyle, Ui, ViewportCommand,
    vec2,
};

use crate::fonts::{self, Fonts, Hinting, Smoothing};
use crate::lang::Lang;
use crate::screen::{self, Scale, Screen};
use crate::sharp::{self, Failure};
use crate::signals;
use crate::touch;

const ACCENT: Color32 = Color32::from_rgb(0x2f, 0x8f, 0xe0);
const GOOD: Color32 = Color32::from_rgb(0x2e, 0xa0, 0x5a);
const BAD: Color32 = Color32::from_rgb(0xd8, 0x4a, 0x3a);
const CONFIRM: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_secs(3);
/// KDE's default font of 10 pt at 96 dpi.
const TEXT_PIXELS: f32 = 13.3;
const TOUCH_APP: &str = "/usr/bin/cf31-touchscreen";

struct Note {
    good: bool,
    text: String,
}

/// A new scale that is taken back unless the user confirms it.
struct Trial {
    before: Screen,
    until: Instant,
}

pub struct App {
    lang: Lang,
    screen: Result<Screen, String>,
    wanted: Scale,
    trial: Option<Trial>,
    sharp: sharp::State,
    switching: Option<Receiver<Result<(), Failure>>>,
    fonts: Fonts,
    note: Option<Note>,
    /// Touchscreen calibration before the first change.
    calibration: Option<touch::Calibrations>,
    /// KWin has lost the calibration after a change.
    recalibrate: bool,
    /// The values that replaced it, until the user calibrates again.
    calibration_lost: Option<touch::Calibrations>,
    /// The calibration app is open, sends when it ends.
    calibrating: Option<Receiver<()>>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.all_styles_mut(|style| {
            let mut font = |style_name, size| {
                style
                    .text_styles
                    .insert(style_name, FontId::proportional(size));
            };
            font(TextStyle::Body, 16.0);
            font(TextStyle::Button, 17.0);
            font(TextStyle::Heading, 24.0);
            font(TextStyle::Small, 14.0);
            style.spacing.item_spacing = vec2(8.0, 8.0);
            style.spacing.interact_size.y = 36.0;
            style.spacing.icon_width = 26.0;
            style.spacing.icon_width_inner = 16.0;
        });
        let screen = screen::read();
        let wanted = screen.as_ref().map_or(Scale::FULL, |s| s.scale);
        Self {
            lang: Lang::detect(),
            screen,
            wanted,
            trial: None,
            sharp: sharp::state(),
            switching: None,
            fonts: fonts::read(),
            note: None,
            calibration: None,
            recalibrate: false,
            calibration_lost: None,
            calibrating: None,
        }
    }

    fn say(&mut self, good: bool, text: impl Into<String>) {
        self.note = Some(Note {
            good,
            text: text.into(),
        });
    }

    /// Sets a scale and checks that the touchscreen keeps its calibration.
    fn set_scale(&mut self, screen: &Screen, scale: Scale) -> bool {
        // An open warning stays until the first values are back.
        if !self.recalibrate {
            self.calibration = touch::calibrations();
        }
        let result = screen::set(screen, scale);
        self.recalibrate = self.calibration.is_some() && touch::calibrations() != self.calibration;
        self.screen = screen::read();
        if let Err(e) = &result {
            let text = self
                .lang
                .t("Umstellen fehlgeschlagen:", "Changing the scale failed:");
            self.say(false, format!("{text} {e}"));
        }
        result.is_ok()
    }

    fn apply(&mut self, ui: &Ui) {
        self.note = None;
        let Ok(before) = self.screen.clone() else {
            return;
        };
        signals::set_trial(Some(before.clone()));
        let applied = self.set_scale(&before, self.wanted);
        // A failed change may be applied partly, so it is taken back at once.
        let wait = if applied { CONFIRM } else { Duration::ZERO };
        self.trial = Some(Trial {
            before,
            until: Instant::now() + wait,
        });
        // The countdown starts with the next frame.
        ui.ctx().request_repaint();
    }

    fn take_back(&mut self) {
        let Some(before) = self.trial.as_ref().map(|t| t.before.clone()) else {
            return;
        };
        if !self.set_scale(&before, before.scale) {
            // Stays open and is tried again.
            if let Some(trial) = &mut self.trial {
                trial.until = Instant::now() + RETRY;
            }
        } else {
            self.trial = None;
            signals::set_trial(None);
            self.wanted = before.scale;
            let text = self.lang.t(
                "Die vorherige Skalierung gilt wieder.",
                "The previous scale is back.",
            );
            self.say(true, text);
        }
    }

    fn switch_sharp(&mut self, ui: &Ui, on: bool) {
        self.note = None;
        let (sender, receiver) = channel();
        self.switching = Some(receiver);
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = sender.send(sharp::switch(on));
            ctx.request_repaint();
        });
    }

    fn poll_switch(&mut self) {
        let Some(receiver) = &self.switching else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Failure::Other("internal error".into())),
        };
        self.switching = None;
        self.sharp = sharp::state();
        let l = self.lang;
        match result {
            Ok(()) => self.say(
                true,
                l.t(
                    "Gespeichert. Melde dich ab und wieder an, damit es überall gilt.",
                    "Saved. Log out and in again to apply it everywhere.",
                ),
            ),
            Err(Failure::NotAuthorised) => self.say(
                false,
                l.t(
                    "Nicht mit dem Passwort bestätigt, nichts geändert.",
                    "Not confirmed with the password, nothing changed.",
                ),
            ),
            Err(Failure::NotInstalled) => self.say(
                false,
                l.t(
                    "Das Hilfsprogramm fehlt, bitte das Paket neu installieren.",
                    "The helper program is missing, please reinstall the package.",
                ),
            ),
            Err(Failure::Other(e)) => {
                let text = l.t("Fehlgeschlagen:", "Failed:");
                self.say(false, format!("{text} {e}"));
            }
        }
    }

    fn show_note(&mut self, ui: &mut Ui) {
        if let Some(note) = &self.note {
            ui.label(RichText::new(&note.text).color(if note.good { GOOD } else { BAD }));
        }
        if self.recalibrate {
            let l = self.lang;
            ui.label(
                RichText::new(l.t(
                    "KDE nutzt für den Touchscreen jetzt andere Werte. Bitte neu kalibrieren.",
                    "KDE now uses other values for the touchscreen. Please calibrate it again.",
                ))
                .color(BAD),
            );
            let button = Button::new(l.t("Touchscreen kalibrieren", "Calibrate the touchscreen"));
            if std::path::Path::new(TOUCH_APP).exists()
                && ui.add_enabled(self.calibrating.is_none(), button).clicked()
            {
                self.calibrate(ui);
            }
        }
    }

    fn calibrate(&mut self, ui: &Ui) {
        let mut child = match std::process::Command::new(TOUCH_APP).spawn() {
            Ok(child) => child,
            Err(e) => return self.say(false, e.to_string()),
        };
        // To see later whether the user has really calibrated.
        self.calibration_lost = touch::calibrations();
        let (sender, receiver) = channel();
        self.calibrating = Some(receiver);
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            let _ = sender.send(());
            ctx.request_repaint();
        });
    }

    fn poll_calibration(&mut self) {
        let Some(receiver) = &self.calibrating else {
            return;
        };
        if receiver.try_recv() == Err(TryRecvError::Empty) {
            return;
        }
        self.calibrating = None;
        let now = touch::calibrations();
        if now.is_some() && now != self.calibration_lost {
            self.recalibrate = false;
        }
    }

    fn trial_page(&mut self, ui: &mut Ui, until: Instant) {
        let l = self.lang;
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.take_back();
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(250));
        let mut keep = None;
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            if let Ok(screen) = &self.screen {
                let (w, h) = screen.scale.virtual_size(screen.size);
                ui.heading(format!("{w} x {h}"));
            }
            ui.label(l.t("So lassen?", "Keep it like this?"));
            let seconds = left.as_secs() + 1;
            ui.label(match l {
                Lang::De => format!("Sonst geht es in {seconds} s zurück."),
                Lang::En => format!("Otherwise it goes back in {seconds} s."),
            });
            ui.add_space(12.0);
            let size = vec2(320.0, 60.0);
            let yes = Button::new(RichText::new(l.t("Behalten", "Keep")).color(Color32::WHITE))
                .fill(ACCENT)
                .min_size(size);
            if ui.add(yes).clicked() {
                keep = Some(true);
            }
            let no = Button::new(l.t("Zurück", "Go back")).min_size(size);
            if ui.add(no).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                keep = Some(false);
            }
        });
        match keep {
            Some(true) => {
                self.trial = None;
                signals::set_trial(None);
                self.say(true, l.t("Gespeichert.", "Saved."));
            }
            Some(false) => self.take_back(),
            None => {}
        }
    }

    fn scale_section(&mut self, ui: &mut Ui, screen: &Screen) {
        let l = self.lang;
        let (w, h) = self.wanted.virtual_size(screen.size);
        ui.horizontal(|ui| {
            ui.heading(format!("{w} x {h}"));
            ui.label(format!(
                "{} {} %, Panel {} x {}",
                l.t("bei", "at"),
                l.number(self.wanted.percent()),
                screen.size.0,
                screen.size.1
            ));
        });
        ui.horizontal_wrapped(|ui| {
            for scale in Scale::EVEN {
                let (w, h) = scale.virtual_size(screen.size);
                let text = format!("{} %\n{w} x {h}", l.number(scale.percent()));
                let button = Button::selectable(self.wanted == scale, RichText::new(text))
                    .frame_when_inactive(true)
                    .min_size(vec2(112.0, 52.0));
                if ui.add(button).clicked() {
                    self.wanted = scale;
                }
            }
        });
        ui.spacing_mut().slider_width = (ui.available_width() - 20.0).max(100.0);
        ui.add(
            Slider::new(
                &mut self.wanted.0,
                Scale::MIN.0..=Scale::FULL.0.max(screen.scale.0),
            )
            .show_value(false),
        );

        // Same number of panel pixels as after the change.
        let size = TEXT_PIXELS * self.wanted.factor() as f32 / ui.ctx().pixels_per_point();
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let sample = l.t(
                "So groß wird normale Schrift: Franz jagt im Taxi durch Bayern. 0123456789",
                "Normal text will be this big: the quick brown fox jumps over the lazy dog. 0123",
            );
            ui.label(RichText::new(sample).size(size));
        });

        let apply = Button::new(RichText::new(l.t("Anwenden", "Apply")).color(Color32::WHITE))
            .fill(ACCENT)
            .min_size(vec2(200.0, 44.0));
        if ui.add_enabled(self.wanted != screen.scale, apply).clicked() {
            self.apply(ui);
        }
    }

    fn sharp_section(&mut self, ui: &mut Ui) {
        let l = self.lang;
        let mut on = self.sharp.enabled;
        let toggle = egui::Checkbox::new(&mut on, l.t("KDE scharf zeichnen", "Draw KDE sharp"));
        let clicked = ui.add_enabled(self.switching.is_none(), toggle).clicked();
        ui.small(match (self.sharp.enabled, self.sharp.ready, self.sharp.session) {
            _ if self.switching.is_some() => l.t(
                "Bitte das Admin-Passwort eingeben.",
                "Please enter the administrator password.",
            ),
            (true, false, _) => l.t(
                "Passt nicht zur installierten Qt-Version. KDE läuft normal, ist unter 100 % aber weicher.",
                "Does not fit the installed Qt version. KDE works normally, but is softer below 100 %.",
            ),
            (true, true, true) => l.t("Aktiv.", "Active."),
            (true, true, false) => l.t(
                "Gilt nach dem nächsten Anmelden.",
                "Applies after the next login.",
            ),
            (false, _, true) => l.t(
                "Ausgeschaltet, gilt überall nach dem nächsten Anmelden.",
                "Switched off, applies everywhere after the next login.",
            ),
            (false, _, false) => l.t(
                "Aus: KDE und Qt-Programme sind unter 100 % etwas weich.",
                "Off: KDE and Qt programs are a bit soft below 100 %.",
            ),
        });
        if clicked {
            self.switch_sharp(ui, on);
        }
    }

    fn font_section(&mut self, ui: &mut Ui) {
        let l = self.lang;
        let mut fonts = self.fonts;
        let (smoothing, hinting) = fonts.unwrap_or((Smoothing::Grey, Hinting::Slight));
        ui.label(l.t("Schriftglättung", "Font smoothing"));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut fonts, None, l.t("Wie im System", "System default"));
            for s in Smoothing::ALL {
                let text = match s {
                    Smoothing::Grey => l.t("Graustufen", "Greyscale"),
                    Smoothing::Rgb => "Subpixel RGB",
                    Smoothing::Bgr => "Subpixel BGR",
                };
                ui.selectable_value(&mut fonts, Some((s, hinting)), text);
            }
        });
        if fonts.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.label(l.t("Ans Pixelraster anpassen:", "Fit to the pixel grid:"));
                for h in Hinting::ALL {
                    let text = match h {
                        Hinting::None => l.t("nicht", "not at all"),
                        Hinting::Slight => l.t("leicht", "slightly"),
                        Hinting::Full => l.t("voll", "fully"),
                    };
                    let smoothing = fonts.map_or(smoothing, |f| f.0);
                    ui.selectable_value(&mut fonts, Some((smoothing, h)), text);
                }
            });
        }
        if fonts != self.fonts {
            match fonts::write(fonts) {
                Ok(()) => self.say(
                    true,
                    l.t(
                        "Gespeichert, gilt für neu gestartete Programme.",
                        "Saved, applies to programs started from now on.",
                    ),
                ),
                Err(e) => self.say(false, e),
            }
            self.fonts = fonts::read();
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll_switch();
        self.poll_calibration();
        // A fixed place, so that a message does not move the buttons.
        egui::Panel::bottom("note")
            .min_size(48.0)
            .show(ui, |ui| self.show_note(ui));
        if let Some(until) = self.trial.as_ref().map(|t| t.until) {
            // Closing the window counts as not confirmed.
            if ui.input(|i| i.viewport().close_requested()) {
                self.take_back();
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
            CentralPanel::default().show(ui, |ui| self.trial_page(ui, until));
            return;
        }
        CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                match self.screen.clone() {
                    Ok(screen) => self.scale_section(ui, &screen),
                    Err(e) => {
                        let text = self.lang.t(
                            "Der eingebaute Bildschirm wurde nicht gefunden. Die App braucht KDE Plasma auf Wayland.",
                            "The built-in screen was not found. The app needs KDE Plasma on Wayland.",
                        );
                        ui.label(RichText::new(format!("{text} ({e})")).color(BAD));
                    }
                }
                ui.separator();
                self.sharp_section(ui);
                ui.separator();
                self.font_section(ui);
            });
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.take_back();
    }
}
