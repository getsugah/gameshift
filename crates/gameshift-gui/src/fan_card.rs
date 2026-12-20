//! Home « Ventilation GPU » card: five plain modes instead of driver vocabulary.
//!
//! - Cards with a firmware curve (RX 7000 and newer): the quiet/balanced/cool modes
//!   tune the firmware's own automatic mode (target temperature, acoustic limit),
//!   so its protections stay active; a fixed speed is a flat firmware curve.
//! - Cards with classic `pwm1` control (RX 6000 and older): the controller follows
//!   a software curve; it gives the fan back to the driver when GameShift stops.
//!
//! Nothing is sent before « Appliquer ».
use adw::prelude::*;
use gameshift_control::{
    check_request, Catalog, FanRecovery, FanSetting, Operation, Point, Request, ScalarTarget,
};
use gameshift_profiles::{Config, Mode, Profile};
use gtk::glib;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FanMode {
    Automatic,
    Quiet,
    Balanced,
    Cool,
    Fixed,
}
pub(crate) const MODES: [(FanMode, &str); 5] = [
    (FanMode::Automatic, "Automatique"),
    (FanMode::Quiet, "Silencieux"),
    (FanMode::Balanced, "Équilibré"),
    (FanMode::Cool, "Frais"),
    (FanMode::Fixed, "Vitesse fixe"),
];
/// Why the fan cannot be adjusted, in plain words, with the way out when there is one.
pub(crate) fn unavailable_reason(catalog: &Catalog) -> &'static str {
    if catalog.unavailable.iter().any(|u| u == gameshift_control::OVERDRIVE_FAN_ONLY) {
        "Sur cette carte, la ventilation se règle par l’OverDrive du pilote AMD, désactivé sur ce système. \
         GameShift peut l’activer (redémarrage nécessaire). En attendant, la carte gère seule sa ventilation."
    } else {
        "Le pilote de cette carte ne permet pas de régler la ventilation. La carte la gère seule."
    }
}
/// Lowest fixed speed offered: below, some fans stall or stop.
pub const FIXED_FLOOR: i64 = 30;
pub(crate) const FIXED_DEFAULT: i64 = 50;

/// How this GPU's fan can be driven.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control {
    /// Firmware curve and, when exposed, target temperature / acoustic limit.
    Firmware,
    /// Classic `pwm1`, software curve run by the controller.
    Software,
    None,
}
pub fn control(catalog: &Catalog) -> Control {
    if catalog.curve.as_ref().is_some_and(|c| c.temperature.is_some() && c.pwm_percent.is_some()) {
        Control::Firmware
    } else if catalog.hwmon_fan.is_some() {
        Control::Software
    } else {
        Control::None
    }
}

/// Software curves (junction °C → %), also the shape used for firmware curves when the
/// firmware does not expose its target temperature.
fn preset_points(mode: FanMode) -> &'static [(i64, i64)] {
    match mode {
        FanMode::Quiet => &[(50, 25), (70, 40), (85, 70), (92, 100)],
        FanMode::Balanced => &[(45, 30), (65, 45), (80, 75), (90, 100)],
        FanMode::Cool => &[(40, 45), (60, 65), (75, 90), (85, 100)],
        _ => &[],
    }
}
fn points(raw: &[(i64, i64)]) -> Vec<Point> {
    raw.iter().map(|&(temperature, pwm_percent)| Point { temperature, pwm_percent }).collect()
}
/// Firmware tuning: (target junction °C, share of the acoustic range allowed).
fn firmware_tuning(mode: FanMode) -> Option<(i64, i64)> {
    match mode {
        FanMode::Quiet => Some((95, 45)),
        FanMode::Balanced => Some((85, 75)),
        FanMode::Cool => Some((75, 100)),
        _ => None,
    }
}
fn scalar(catalog: &Catalog, setting: FanSetting) -> Option<&gameshift_control::Scalar> {
    catalog
        .scalars
        .iter()
        .find(|s| s.target == ScalarTarget::Fan { setting } && s.limits.is_some())
}

/// The driver's curve when valid. In automatic mode RX 7000+ firmware reports every
/// point as 0 °C / 0 %, outside its own ranges: the points are then spread evenly over
/// the exposed ranges, keeping the driver's point count.
pub(crate) fn usable_points(curve: &gameshift_control::Curve) -> Option<Vec<Point>> {
    if curve.validate(&curve.points).is_ok() {
        return Some(curve.points.clone());
    }
    let (t, p) = (curve.temperature?, curve.pwm_percent?);
    let count = curve.points.len().max(1);
    let step = |l: gameshift_control::Limits, i: usize| {
        if count == 1 { l.minimum } else { l.minimum + (l.maximum - l.minimum) * i as i64 / (count as i64 - 1) }
    };
    let points: Vec<Point> = (0..count).map(|i| Point { temperature: step(t, i), pwm_percent: step(p, i) }).collect();
    curve.validate(&points).ok().map(|()| points)
}
/// Driver curve with the same number of points, sampled from a shape and clamped.
fn firmware_curve(catalog: &Catalog, shape: &[Point]) -> Option<Vec<Point>> {
    let curve = catalog.curve.as_ref()?;
    let (t, p) = (curve.temperature?, curve.pwm_percent?);
    let count = curve.points.len();
    let low = t.minimum.max(shape.first()?.temperature.min(t.maximum));
    let high = t.maximum.min(shape.last()?.temperature.max(low));
    let mut out: Vec<Point> = (0..count)
        .map(|i| {
            let temperature = if count == 1 { low } else { low + (high - low) * i as i64 / (count as i64 - 1) };
            let percent = gameshift_control::software_fan_percent(shape, temperature);
            Point { temperature, pwm_percent: percent.clamp(p.minimum, p.maximum) }
        })
        .collect();
    for i in 1..out.len() {
        out[i].pwm_percent = out[i].pwm_percent.max(out[i - 1].pwm_percent);
    }
    curve.validate(&out).ok().map(|()| out)
}

/// Operations for a mode, or a plain-language reason why it is not possible.
pub fn operations(catalog: &Catalog, mode: FanMode, fixed: i64) -> Result<Vec<Operation>, String> {
    let fixed = fixed.clamp(FIXED_FLOOR, 100);
    match (control(catalog), mode) {
        (Control::None, _) => Err("La ventilation de cette carte n’est pas pilotable.".into()),
        (_, FanMode::Automatic) => Ok(vec![Operation::FanAutomatic {}]),
        (Control::Software, FanMode::Fixed) => {
            Ok(vec![Operation::FanSoftware { points: vec![Point { temperature: 0, pwm_percent: fixed }] }])
        }
        (Control::Software, preset) => Ok(vec![Operation::FanSoftware { points: points(preset_points(preset)) }]),
        (Control::Firmware, FanMode::Fixed) => {
            let curve = catalog.curve.as_ref().ok_or("Courbe indisponible")?;
            let limits = curve.pwm_percent.ok_or("Plage de vitesse non exposée")?;
            let value = fixed.clamp(limits.minimum, limits.maximum);
            let points = usable_points(curve).ok_or("Plage de température de la courbe non exposée")?;
            let mut out = vec![Operation::FanCurve {
                points: points.iter().map(|p| Point { temperature: p.temperature, pwm_percent: value }).collect(),
            }];
            // Otherwise the firmware keeps the fan stopped below its Zero RPM threshold.
            if scalar(catalog, FanSetting::ZeroRpm).is_some_and(|s| s.current == 1) {
                out.push(Operation::Scalar { target: ScalarTarget::Fan { setting: FanSetting::ZeroRpm }, value: 0 });
            }
            Ok(out)
        }
        (Control::Firmware, preset) => {
            let (target, share) = firmware_tuning(preset).ok_or("Mode inconnu")?;
            let mut out = Vec::new();
            if let Some(s) = scalar(catalog, FanSetting::TargetTemperature) {
                let l = s.limits.unwrap();
                out.push(Operation::Scalar { target: s.target, value: target.clamp(l.minimum, l.maximum) });
            }
            if let Some(s) = scalar(catalog, FanSetting::AcousticLimit) {
                let l = s.limits.unwrap();
                let limit = l.minimum + (l.maximum - l.minimum) * share / 100;
                out.push(Operation::Scalar { target: s.target, value: limit });
                if let Some(t) = scalar(catalog, FanSetting::AcousticTarget) {
                    if t.current > limit {
                        let tl = t.limits.unwrap();
                        out.push(Operation::Scalar { target: t.target, value: limit.clamp(tl.minimum, tl.maximum) });
                    }
                }
            }
            if out.is_empty() {
                // Firmware without exposed tuning: a curve of the same shape instead.
                let curve = firmware_curve(catalog, &points(preset_points(preset)))
                    .ok_or("La courbe du pilote ne permet pas ce mode.")?;
                out.push(Operation::FanCurve { points: curve });
            }
            Ok(out)
        }
    }
}

pub(crate) fn fan_operation(operation: &Operation) -> bool {
    matches!(
        operation,
        Operation::FanCurve { .. }
            | Operation::FanAutomatic {}
            | Operation::FanSoftware { .. }
            | Operation::Scalar { target: ScalarTarget::Fan { .. }, .. }
    )
}

/// Mode recorded in the active manual profile, when it is GameShift's own.
pub(crate) fn recognise(catalog: &Catalog, request: &Request) -> Option<(FanMode, i64)> {
    let fan: Vec<&Operation> = request.operations.iter().filter(|o| fan_operation(o)).collect();
    if fan.is_empty() {
        return None;
    }
    if fan.iter().any(|o| matches!(o, Operation::FanAutomatic {})) {
        return Some((FanMode::Automatic, FIXED_DEFAULT));
    }
    for (mode, _) in MODES {
        if matches!(mode, FanMode::Automatic | FanMode::Fixed) {
            continue;
        }
        if operations(catalog, mode, FIXED_DEFAULT).is_ok_and(|ops| same(&ops, &fan)) {
            return Some((mode, FIXED_DEFAULT));
        }
    }
    let flat = fan.iter().find_map(|o| match o {
        Operation::FanSoftware { points } if points.len() == 1 => Some(points[0].pwm_percent),
        Operation::FanCurve { points } if points.windows(2).all(|w| w[0].pwm_percent == w[1].pwm_percent) => {
            points.first().map(|p| p.pwm_percent)
        }
        _ => None,
    });
    flat.map(|value| (FanMode::Fixed, value))
}
/// Same main fan operations; the acoustic target and Zero RPM only follow them and
/// depend on the values read back after the last apply.
fn same(a: &[Operation], b: &[&Operation]) -> bool {
    let secondary = |o: &Operation| {
        matches!(
            o,
            Operation::Scalar {
                target: ScalarTarget::Fan { setting: FanSetting::AcousticTarget | FanSetting::ZeroRpm },
                ..
            }
        )
    };
    let text = |o: &Operation| serde_json::to_string(o).unwrap_or_default();
    let mut left: Vec<String> = a.iter().filter(|o| !secondary(o)).map(text).collect();
    let mut right: Vec<String> = b.iter().filter(|o| !secondary(o)).map(|o| text(o)).collect();
    left.sort();
    right.sort();
    left == right
}

pub(crate) fn explanation(control: Control, mode: FanMode) -> &'static str {
    match (control, mode) {
        (_, FanMode::Automatic) => "La carte gère seule sa ventilation. C’est le réglage conseillé.",
        (Control::Firmware, FanMode::Quiet) => {
            "Le moins de bruit possible : la carte laisse monter la température (jusqu’à environ 95 °C) avant d’accélérer."
        }
        (Control::Firmware, FanMode::Balanced) => {
            "Compromis bruit / température : la carte vise environ 85 °C et peut accélérer davantage."
        }
        (Control::Firmware, FanMode::Cool) => {
            "Températures plus basses : la carte vise environ 75 °C et peut utiliser toute la vitesse. Plus bruyant."
        }
        (Control::Software, FanMode::Quiet) => {
            "Le moins de bruit possible : vitesse basse jusqu’à 70 °C, puis montée progressive."
        }
        (Control::Software, FanMode::Balanced) => "Compromis bruit / température, montée régulière avec la chaleur.",
        (Control::Software, FanMode::Cool) => "Températures plus basses : la vitesse monte tôt. Plus bruyant.",
        (_, FanMode::Fixed) => {
            "Toujours la même vitesse, quelle que soit la température. Par sécurité, la vitesse passe au maximum au-delà de 95 °C."
        }
        (Control::None, _) => "",
    }
}
pub(crate) fn fixed_explanation(control: Control) -> &'static str {
    match control {
        // The firmware keeps its own protections; the 95 °C rule is the software curve's.
        Control::Firmware => "Toujours la même vitesse, quelle que soit la température. La carte passe en ventilation manuelle : sa température visée et sa vitesse max (modes Silencieux, Équilibré, Frais) ne s’appliquent plus.",
        _ => explanation(control, FanMode::Fixed),
    }
}

#[derive(Clone)]
pub struct FanCard {
    pub widget: gtk::Box,
    speed: gtk::Label,
    body: gtk::Box,
    buttons: Vec<(FanMode, gtk::ToggleButton)>,
    explanation: gtk::Label,
    slider_row: gtk::Box,
    slider: gtk::Scale,
    slider_value: gtk::Label,
    apply: gtk::Button,
    status: gtk::Label,
    unavailable: gtk::Label,
    overdrive: gtk::Button,
    pci: Rc<RefCell<Option<Option<String>>>>,
    catalog: Rc<RefCell<Option<Catalog>>>,
    /// Mode and fixed speed currently in force (as far as GameShift knows).
    applied: Rc<Cell<(FanMode, i64)>>,
    selected: Rc<Cell<FanMode>>,
    rpm: Rc<Cell<Option<f64>>>,
    /// Speed before the last apply, shown with the new one a few seconds later.
    feedback: Rc<Cell<Option<(Instant, Option<f64>)>>>,
    updating: Rc<Cell<bool>>,
}

impl FanCard {
    pub fn new(stack: &gtk::Stack) -> Self {
        let (widget, heading) = crate::home_cards::card("Ventilation GPU", "fan-symbolic", "gs-dash-fan");
        let speed = crate::home_cards::text("— tr/min", "gs-dash-row-value");
        speed.add_css_class("gs-game-tnum");
        speed.set_xalign(1.);
        heading.append(&speed);
        let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let modes = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        modes.set_homogeneous(true);
        let mut buttons = Vec::new();
        let mut group: Option<gtk::ToggleButton> = None;
        for (mode, name) in MODES {
            let button = gtk::ToggleButton::with_label(name);
            button.add_css_class("gs-dash-tile");
            if let Some(first) = &group {
                button.set_group(Some(first));
            } else {
                group = Some(button.clone());
            }
            modes.append(&button);
            buttons.push((mode, button));
        }
        body.append(&modes);
        let explanation = crate::home_cards::text("", "gs-dash-muted");
        explanation.set_wrap(true);
        explanation.set_lines(3);
        body.append(&explanation);
        let slider_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        slider_row.add_css_class("gs-dash-slider-row");
        slider_row.append(&crate::home_cards::text("Vitesse", "gs-dash-row-title"));
        let slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, FIXED_FLOOR as f64, 100., 1.);
        slider.set_hexpand(true);
        slider.set_draw_value(false);
        slider.set_value(FIXED_DEFAULT as f64);
        slider_row.append(&slider);
        let slider_value = crate::home_cards::text(&format!("{FIXED_DEFAULT} %"), "gs-dash-row-value");
        slider_value.add_css_class("gs-game-tnum");
        slider_value.set_width_chars(5);
        slider_value.set_xalign(1.);
        slider_row.append(&slider_value);
        body.append(&slider_row);
        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let status = crate::home_cards::text("", "gs-dash-muted");
        status.set_wrap(true);
        status.set_lines(2);
        status.set_ellipsize(gtk::pango::EllipsizeMode::End);
        status.set_hexpand(true);
        footer.append(&status);
        let apply = gtk::Button::with_label("Appliquer");
        apply.add_css_class("gs-dash-apply");
        apply.set_valign(gtk::Align::Center);
        footer.append(&apply);
        body.append(&footer);
        widget.append(&body);
        let unavailable = crate::home_cards::text("Lecture de la ventilation…", "gs-dash-muted");
        unavailable.set_wrap(true);
        widget.append(&unavailable);
        let overdrive = gtk::Button::with_label("Activer l’OverDrive…");
        overdrive.add_css_class("gs-dash-apply");
        overdrive.set_halign(gtk::Align::Start);
        overdrive.set_visible(false);
        widget.append(&overdrive);
        let advanced = gtk::Button::with_label("Réglages avancés →");
        advanced.add_css_class("gs-dash-link");
        advanced.set_halign(gtk::Align::End);
        let weak = stack.downgrade();
        advanced.connect_clicked(move |_| {
            if let Some(stack) = weak.upgrade() {
                stack.set_visible_child_name("Carte graphique");
                crate::gpu_page::show_controls();
            }
        });
        widget.append(&advanced);
        let card = Self {
            widget,
            speed,
            body,
            buttons,
            explanation,
            slider_row,
            slider,
            slider_value,
            apply,
            status,
            unavailable,
            overdrive,
            pci: Rc::default(),
            catalog: Rc::default(),
            applied: Rc::new(Cell::new((FanMode::Automatic, FIXED_DEFAULT))),
            selected: Rc::new(Cell::new(FanMode::Automatic)),
            rpm: Rc::default(),
            feedback: Rc::default(),
            updating: Rc::default(),
        };
        card.body.set_visible(false);
        for (mode, button) in &card.buttons {
            let (this, mode) = (card.clone(), *mode);
            button.connect_toggled(move |button| {
                if button.is_active() && !this.updating.get() {
                    this.selected.set(mode);
                    this.status.set_text("");
                    this.refresh();
                }
            });
        }
        let this = card.clone();
        card.slider.connect_value_changed(move |slider| {
            this.slider_value.set_text(&format!("{:.0} %", slider.value()));
            this.refresh();
        });
        let this = card.clone();
        card.apply.connect_clicked(move |_| this.submit());
        let status = card.unavailable.clone();
        card.overdrive.connect_clicked(move |button| crate::overdrive_ui::confirm(button, true, &status));
        card
    }

    fn control(&self) -> Control {
        self.catalog.borrow().as_ref().map_or(Control::None, control)
    }
    fn refresh(&self) {
        let mode = self.selected.get();
        let control = self.control();
        self.explanation.set_text(if mode == FanMode::Fixed {
            fixed_explanation(control)
        } else {
            explanation(control, mode)
        });
        self.slider_row.set_visible(mode == FanMode::Fixed);
        let fixed = self.slider.value().round() as i64;
        let (applied, applied_fixed) = self.applied.get();
        let changed = mode != applied || mode == FanMode::Fixed && fixed != applied_fixed;
        self.apply.set_sensitive(
            changed
                && control != Control::None
                && !crate::profiles_page::pending_apply()
                && !crate::live_settings::benchmark_running(),
        );
    }
    fn show(&self, mode: FanMode, fixed: i64) {
        self.updating.set(true);
        self.selected.set(mode);
        for (m, button) in &self.buttons {
            button.set_active(*m == mode);
        }
        self.slider.set_value(fixed as f64);
        self.updating.set(false);
        self.refresh();
    }

    /// Live fan reading and junction temperature from the home collector.
    pub fn update(&self, rpm: Option<f64>, pwm: Option<f64>, junction: Option<f64>) {
        self.rpm.set(rpm);
        // A stopped fan at idle is normal (Zero RPM); « 0 % » would look like a fault.
        let mut text = match rpm {
            Some(r) if r < 1. => "À l’arrêt (repos)".to_owned(),
            _ => {
                let mut t = crate::home_cards::number(rpm, 0, "tr/min");
                if let (Some(p), Some(_)) = (pwm, rpm) {
                    t.push_str(&format!(" · {p:.0} %"));
                }
                t
            }
        };
        if let Some(t) = junction {
            text.push_str(&format!(" · {t:.0} °C"));
        }
        self.speed.set_text(&text);
        if let Some((since, before)) = self.feedback.get() {
            // Fans ramp slowly: judge after ~12 s. The driver may store a setting the
            // firmware then ignores, so a fixed speed is checked against the measure.
            if since.elapsed() >= Duration::from_secs(12) {
                self.feedback.set(None);
                let now = crate::home_cards::number(rpm, 0, "tr/min");
                let (mode, fixed) = self.applied.get();
                let ignored = mode == FanMode::Fixed && pwm.is_some_and(|p| (p - fixed as f64).abs() > 15.);
                self.status.remove_css_class("gs-dash-warning");
                self.status.set_text(&if ignored {
                    self.status.add_css_class("gs-dash-warning");
                    format!(
                        "⚠ La carte n’a pas suivi : {:.0} % mesuré pour {fixed} % demandé. Son firmware ignore ce réglage avec ce noyau.",
                        pwm.unwrap_or_default()
                    )
                } else {
                    match before {
                        Some(_) => format!("✓ Appliqué · {} → {now}", crate::home_cards::number(before, 0, "tr/min")),
                        None => format!("✓ Appliqué · {now}"),
                    }
                });
                self.status.set_tooltip_text(Some(&self.status.text()));
            }
        }
    }

    /// Selected AMDGPU (PCI address); reads its capabilities once per device.
    pub fn set_gpu(&self, pci: Option<&str>) {
        if self.pci.borrow().as_ref().map(|p| p.as_deref()) == Some(pci) {
            return;
        }
        *self.pci.borrow_mut() = Some(pci.map(str::to_owned));
        *self.catalog.borrow_mut() = None;
        self.body.set_visible(false);
        self.unavailable.set_visible(true);
        let Some(pci) = pci.map(str::to_owned) else {
            self.unavailable.set_text("Aucun GPU AMD détecté : la ventilation n’est pas réglable ici.");
            return;
        };
        self.unavailable.set_text("Lecture de la ventilation…");
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let _ = tx.send(Catalog::discover(&pci).map_err(|e| e.to_string()));
        });
        let this = self.clone();
        glib::timeout_add_local(Duration::from_millis(100), move || match rx.try_recv() {
            Ok(result) => {
                this.build(result);
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        });
    }
    #[cfg(test)]
    pub fn build_for_capture(&self, catalog: Catalog) {
        self.build(Ok(catalog));
    }
    fn build(&self, result: Result<Catalog, String>) {
        let catalog = match result {
            Ok(catalog) => catalog,
            Err(error) => {
                self.unavailable.set_text(&format!("Ventilation illisible : {error}"));
                return;
            }
        };
        self.overdrive.set_visible(false);
        if control(&catalog) == Control::None {
            self.unavailable.set_text(unavailable_reason(&catalog));
            let blocked = catalog.unavailable.iter().any(|u| u == gameshift_control::OVERDRIVE_FAN_ONLY);
            self.overdrive.set_visible(
                blocked && gameshift_control::overdrive::state() == gameshift_control::overdrive::State::Inactive,
            );
            return;
        }
        // The GameShift manual profile for this GPU tells which mode is in force.
        let id = manual_id(&catalog.identity.pci);
        let current = Config::load().ok().and_then(|config| {
            let active = matches!(&config.mode, Mode::Manual { profile } if *profile == id);
            config
                .profiles
                .into_iter()
                .find(|p| p.id == id)
                .filter(|_| active)
                .and_then(|p| recognise(&catalog, &p.request))
        });
        let current = current.unwrap_or_else(|| match catalog.hwmon_fan.as_ref() {
            // Without a GameShift profile, only the driver's own state is known.
            Some(fan) if catalog.curve.is_none() && fan.mode == 1 => {
                (FanMode::Fixed, fan.manual_pwm.map_or(FIXED_DEFAULT, |raw| raw * 100 / fan.pwm_maximum.max(1)))
            }
            _ => (FanMode::Automatic, FIXED_DEFAULT),
        });
        *self.catalog.borrow_mut() = Some(catalog);
        self.applied.set((current.0, current.1.clamp(FIXED_FLOOR, 100)));
        self.unavailable.set_visible(false);
        self.body.set_visible(true);
        self.show(current.0, current.1.clamp(FIXED_FLOOR, 100));
    }

    fn submit(&self) {
        if crate::live_settings::benchmark_running() {
            self.status.set_text("Attendre la fin du benchmark.");
            return;
        }
        let Some(catalog) = self.catalog.borrow().clone() else {
            return;
        };
        let mode = self.selected.get();
        let fixed = self.slider.value().round() as i64;
        let fan = match operations(&catalog, mode, fixed) {
            Ok(ops) => ops,
            Err(error) => {
                self.status.set_text(&error);
                return;
            }
        };
        let id = manual_id(&catalog.identity.pci);
        let existing = Config::load().ok().and_then(|c| c.profiles.into_iter().find(|p| p.id == id));
        // Other settings of the manual profile (clocks, power…) are kept.
        let mut merged: Vec<Operation> = existing
            .as_ref()
            .map(|p| p.request.operations.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|o| !fan_operation(o))
            .collect();
        merged.extend(fan);
        let request = Request {
            schema_version: 1,
            advanced_confirmed: existing.as_ref().is_some_and(|p| p.request.advanced_confirmed),
            identity: catalog.identity.clone(),
            fan_recovery: FanRecovery::Automatic,
            operations: merged,
        };
        if let Err(error) = check_request(&catalog, &request) {
            self.status.set_text(&format!("Réglage refusé : {error}"));
            return;
        }
        let profile = Profile {
            id: id.clone(),
            name: existing.map(|p| p.name).unwrap_or_else(|| "Réglages rapides".into()),
            request,
        };
        self.applied.set((mode, fixed));
        self.apply.set_sensitive(false);
        self.feedback.set(None);
        let before = self.rpm.get();
        let (feedback, status) = (self.feedback.clone(), self.status.clone());
        crate::profiles_page::profile_task(&self.status, move || {
            gameshift_profiles::component()?;
            gameshift_profiles::start()?;
            crate::profiles_page::update(move |config| {
                match config.profiles.iter_mut().find(|p| p.id == profile.id) {
                    Some(old) => *old = profile,
                    None => config.profiles.push(profile),
                }
                config.mode = Mode::Manual { profile: id };
                Ok(())
            })?;
            gameshift_profiles::wait_transition()?;
            Ok("✓ Appliqué · mesure de la nouvelle vitesse…".into())
        });
        // The measured speed is compared a few seconds later, once the fan has reacted.
        let this = self.clone();
        glib::timeout_add_local(Duration::from_millis(250), move || {
            if crate::profiles_page::pending_apply() {
                return glib::ControlFlow::Continue;
            }
            if status.text().starts_with('✓') {
                feedback.set(Some((Instant::now(), before)));
            } else {
                // Refused or failed: show the real state again.
                this.applied.set((FanMode::Automatic, FIXED_DEFAULT));
                *this.pci.borrow_mut() = None;
            }
            this.refresh();
            glib::ControlFlow::Break
        });
    }
}

pub(crate) fn manual_id(pci: &str) -> String {
    format!("manual-{}", pci.replace([':', '.'], "_"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gameshift_control::{Curve, HwmonFan, Identity, Limits, Scalar};
    fn catalog(firmware: bool) -> Catalog {
        let mut scalars = Vec::new();
        let mut curve = None;
        let mut hwmon_fan = None;
        if firmware {
            curve = Some(Curve {
                points: (0..5).map(|i| Point { temperature: 40 + i * 10, pwm_percent: 20 + i * 15 }).collect(),
                temperature: Some(Limits { minimum: 25, maximum: 100 }),
                pwm_percent: Some(Limits { minimum: 15, maximum: 100 }),
            });
            for (setting, current, minimum, maximum) in [
                (FanSetting::TargetTemperature, 95, 25, 110),
                (FanSetting::AcousticLimit, 2000, 500, 3500),
                (FanSetting::AcousticTarget, 2000, 500, 3500),
                (FanSetting::ZeroRpm, 1, 0, 1),
            ] {
                scalars.push(Scalar {
                    target: ScalarTarget::Fan { setting },
                    label: String::new(),
                    unit: String::new(),
                    source: setting.path(),
                    current,
                    limits: Some(Limits { minimum, maximum }),
                });
            }
        } else {
            hwmon_fan = Some(HwmonFan {
                directory: "hwmon/hwmon5".into(),
                mode: 2,
                pwm_maximum: 255,
                manual_pwm: None,
                temperature_input: "hwmon/hwmon5/temp2_input".into(),
            });
        }
        Catalog {
            identity: Identity {
                pci: "0000:08:00.0".into(),
                vendor: "0x1002".into(),
                device: "0x744c".into(),
                revision: "0xc8".into(),
                subsystem_vendor: "0x1002".into(),
                subsystem_device: "0x0e3b".into(),
                unique_id: None,
            },
            scalars,
            curve,
            hwmon_fan,
            performance: Some("auto".into()),
            workloads: vec![],
            clocks: vec![],
            unavailable: vec![],
        }
    }
    fn request(catalog: &Catalog, operations: Vec<Operation>) -> Request {
        Request {
            schema_version: 1,
            advanced_confirmed: false,
            identity: catalog.identity.clone(),
            fan_recovery: FanRecovery::Automatic,
            operations,
        }
    }
    #[test]
    fn every_mode_is_accepted_by_the_controller_rules() {
        for firmware in [true, false] {
            let catalog = catalog(firmware);
            for (mode, _) in MODES {
                let ops = operations(&catalog, mode, 60).unwrap();
                check_request(&catalog, &request(&catalog, ops.clone())).unwrap();
                let (found, fixed) = recognise(&catalog, &request(&catalog, ops)).unwrap();
                assert_eq!(found, mode, "firmware={firmware}");
                if mode == FanMode::Fixed {
                    assert_eq!(fixed, 60);
                }
            }
        }
    }
    #[test]
    fn firmware_fixed_speed_disables_zero_rpm_and_presets_tune_the_firmware() {
        let catalog = catalog(true);
        let fixed = operations(&catalog, FanMode::Fixed, 70).unwrap();
        assert!(fixed.iter().any(|o| matches!(o, Operation::Scalar { target: ScalarTarget::Fan { setting: FanSetting::ZeroRpm }, value: 0 })));
        let cool = operations(&catalog, FanMode::Cool, 0).unwrap();
        assert!(cool.iter().any(|o| matches!(o, Operation::Scalar { target: ScalarTarget::Fan { setting: FanSetting::TargetTemperature }, value: 75 })));
        assert!(cool.iter().any(|o| matches!(o, Operation::Scalar { target: ScalarTarget::Fan { setting: FanSetting::AcousticLimit }, value: 3500 })));
        let quiet = operations(&catalog, FanMode::Quiet, 0).unwrap();
        // The acoustic target never exceeds the new limit.
        let limit = quiet.iter().find_map(|o| match o {
            Operation::Scalar { target: ScalarTarget::Fan { setting: FanSetting::AcousticLimit }, value } => Some(*value),
            _ => None,
        }).unwrap();
        assert!(limit < 2000 && quiet.iter().any(|o| matches!(o, Operation::Scalar { target: ScalarTarget::Fan { setting: FanSetting::AcousticTarget }, value } if *value == limit)));
    }
    #[test]
    fn automatic_firmware_curve_reported_as_zeros_still_allows_a_fixed_speed() {
        // What RX 7000+ report while the firmware drives the fan.
        let mut catalog = catalog(true);
        if let Some(curve) = catalog.curve.as_mut() {
            curve.points = (0..5).map(|_| Point { temperature: 0, pwm_percent: 0 }).collect();
        }
        for mode in [FanMode::Fixed, FanMode::Balanced] {
            let ops = operations(&catalog, mode, 83).unwrap();
            check_request(&catalog, &request(&catalog, ops)).unwrap();
        }
        catalog.scalars.clear();
        let ops = operations(&catalog, FanMode::Quiet, 0).unwrap();
        check_request(&catalog, &request(&catalog, ops)).unwrap();
    }
    #[test]
    fn firmware_without_tuning_falls_back_to_a_curve_and_fixed_speed_has_a_floor() {
        let mut catalog = catalog(true);
        catalog.scalars.clear();
        let ops = operations(&catalog, FanMode::Balanced, 0).unwrap();
        assert!(matches!(ops.as_slice(), [Operation::FanCurve { .. }]));
        check_request(&catalog, &request(&catalog, ops)).unwrap();
        let software = self::catalog(false);
        match operations(&software, FanMode::Fixed, 5).unwrap().as_slice() {
            [Operation::FanSoftware { points }] => assert_eq!(points[0].pwm_percent, FIXED_FLOOR),
            other => panic!("{other:?}"),
        }
    }
    #[test]
    #[ignore = "Explicit GTK capture only; requires GAMESHIFT_FAN_VISUAL_TEST=<dir> and a display"]
    fn fan_card_capture() {
        let Ok(directory) = std::env::var("GAMESHIFT_FAN_VISUAL_TEST") else { return };
        gtk::init().unwrap();
        let provider = gtk::CssProvider::new();
        provider.load_from_data(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(),
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let mut none = self::catalog(false);
        none.hwmon_fan = None;
        // (file, catalog, selected mode, fixed %, rpm, pwm, junction, status)
        let cases: Vec<(&str, Option<Catalog>, FanMode, i64, f64, f64, f64, &str)> = vec![
            ("1-rx7000-automatique", Some(self::catalog(true)), FanMode::Automatic, 50, 1150., 30., 80., ""),
            ("2-rx7000-frais-choisi", Some(self::catalog(true)), FanMode::Cool, 50, 1150., 30., 80., ""),
            ("3-rx7000-vitesse-fixe-appliquee", Some(self::catalog(true)), FanMode::Fixed, 70, 2310., 70., 66., "✓ Appliqué · 1 150 tr/min → 2 310 tr/min"),
            ("4-rx6000-silencieux", Some(self::catalog(false)), FanMode::Quiet, 50, 0., 0., 41., ""),
            ("5-carte-non-pilotable", Some(none), FanMode::Automatic, 50, 900., 25., 55., ""),
        ];
        for (name, catalog, mode, fixed, rpm, pwm, junction, status) in cases {
            let stack = gtk::Stack::new();
            let card = FanCard::new(&stack);
            card.build(catalog.ok_or_else(String::new));
            if card.body.is_visible() {
                card.show(mode, fixed);
                if !status.is_empty() {
                    card.applied.set((mode, fixed));
                    card.refresh();
                }
            }
            card.update(Some(rpm), Some(pwm), Some(junction));
            card.status.set_text(status);
            let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
            root.add_css_class("gs-home");
            root.add_css_class("gs-dash");
            for side in [gtk::PositionType::Top, gtk::PositionType::Bottom, gtk::PositionType::Left, gtk::PositionType::Right] {
                match side {
                    gtk::PositionType::Top => root.set_margin_top(16),
                    gtk::PositionType::Bottom => root.set_margin_bottom(16),
                    gtk::PositionType::Left => root.set_margin_start(16),
                    _ => root.set_margin_end(16),
                }
            }
            root.append(&card.widget);
            let window = gtk::Window::new();
            window.add_css_class("gs-window");
            window.set_default_size(600, 200);
            window.set_child(Some(&root));
            window.present();
            let context = gtk::glib::MainContext::default();
            let until = std::time::Instant::now() + Duration::from_millis(1200);
            while std::time::Instant::now() < until {
                context.iteration(false);
            }
            let paintable = gtk::WidgetPaintable::new(Some(&window));
            let snapshot = gtk::Snapshot::new();
            paintable.snapshot(&snapshot, window.width() as f64, window.height() as f64);
            let node = snapshot.to_node().unwrap();
            let texture = window.renderer().unwrap().render_texture(&node, None);
            texture.save_to_png(format!("{directory}/ventilation-{name}.png")).unwrap();
            window.destroy();
        }
    }
}
