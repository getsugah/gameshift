//! Performances → Réglages: three plain sections instead of a list of driver files.
//!
//! - Ventilation: the home page modes, plus a draggable curve on firmware-curve cards.
//! - Puissance: the power limit, explained in one sentence.
//! - Avancé (folded): clocks, voltage, fine fan tuning, driver modes, behind a confirmation.
//!
//! Only what the user changes is sent: it is merged into the profile being applied or
//! edited, so settings already in force are kept. The user agent owns hardware sessions.
use crate::fan_card::{self, Control, FanMode};
use adw::prelude::*;
use gameshift_control::*;
use gameshift_profiles::{Config, Mode, Profile};
use gtk::glib;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};
thread_local! {static EDIT_PROFILE:RefCell<Option<Profile>>=const{RefCell::new(None)};}
thread_local! {static NEW_PROFILE:Cell<bool>=const{Cell::new(false)};}
pub fn new_profile() {
    EDIT_PROFILE.with_borrow_mut(|p| *p = None);
    NEW_PROFILE.with(|v| v.set(true));
}
pub fn edit_profile(profile: Profile) {
    EDIT_PROFILE.with_borrow_mut(|p| *p = Some(profile));
}
pub fn awaiting_confirmation() -> bool {
    crate::profiles_page::pending_apply()
}
pub fn any_active() -> bool {
    false
}
fn text(value: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(value));
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_xalign(0.);
    label.add_css_class(class);
    label
}
/// Short title next to a slider: never wrapped.
fn title(value: &str) -> gtk::Label {
    let label = text(value, "gs-dash-row-title");
    label.set_wrap(false);
    label
}
fn card(title: &str, subtitle: &str) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    card.add_css_class("gs-dash-card");
    card.append(&text(title, "gs-dash-title"));
    if !subtitle.is_empty() {
        card.append(&text(subtitle, "gs-dash-muted"));
    }
    card
}

pub(crate) fn draw_curve(
    area: &gtk::DrawingArea,
    points: Rc<RefCell<Vec<Point>>>,
    limits: Limits,
    pwm: Limits,
) {
    area.set_draw_func(move |widget, cr, w, h| {
        let left=38.; let top=12.;
        let width=(w as f64-left-12.).max(1.); let height=(h as f64-top-28.).max(1.);
        let color=widget.color();
        let xy=|p:&Point| (left+width*(p.temperature-limits.minimum) as f64/(limits.maximum-limits.minimum).max(1) as f64, top+height*(1.-(p.pwm_percent-pwm.minimum) as f64/(pwm.maximum-pwm.minimum).max(1) as f64));
        cr.set_source_rgba(color.red() as f64,color.green() as f64,color.blue() as f64,0.2);cr.set_line_width(1.);
        for i in 0..=5 {let y=top+height*i as f64/5.; cr.move_to(left,y);cr.line_to(left+width,y);}
        for i in 0..=5 {let x=left+width*i as f64/5.;cr.move_to(x,top);cr.line_to(x,top+height);}
        let _=cr.stroke();
        cr.set_source_rgba(color.red() as f64,color.green() as f64,color.blue() as f64,0.9);cr.set_font_size(10.);
        for i in 0..=5 {cr.move_to(0.,top+height*i as f64/5.+3.);let _=cr.show_text(&format!("{:.0}%",pwm.maximum as f64-(pwm.maximum-pwm.minimum) as f64*i as f64/5.));}
        for i in 0..=5 {let t=limits.minimum as f64+(limits.maximum-limits.minimum) as f64*i as f64/5.;let x=left+width*i as f64/5.;cr.move_to((x-12.).max(0.),h as f64-5.);let _=cr.show_text(&format!("{t:.0}°C"));}
        let points=points.borrow();
        if let (Some(first),Some(last))=(points.first(),points.last()) {
            cr.move_to(xy(first).0,top+height);
            for p in points.iter(){let (x,y)=xy(p);cr.line_to(x,y);}
            cr.line_to(xy(last).0,top+height);cr.close_path();
            let fill=gtk::cairo::LinearGradient::new(0.,top,0.,top+height);fill.add_color_stop_rgba(0.,0.02,0.89,0.84,0.35);fill.add_color_stop_rgba(1.,0.02,0.89,0.84,0.04);let _=cr.set_source(&fill);let _=cr.fill();
        }
        cr.set_source_rgb(0.02,0.89,0.84);cr.set_line_width(2.);
        for (i,p) in points.iter().enumerate(){let (x,y)=xy(p);if i==0 {cr.move_to(x,y);}else{cr.line_to(x,y);}}
        let _=cr.stroke();
        for p in points.iter(){let (x,y)=xy(p);cr.arc(x,y,5.,0.,std::f64::consts::TAU);let _=cr.fill();}
    });
}

// ------------------------------------------------------------------ editors

/// Fan choice: one of the shared modes, or a custom firmware curve.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    Mode(FanMode),
    Custom,
}
/// What a numeric editor changes.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Scalar(ScalarTarget),
    ClockMin(ClockDomain),
    ClockMax(ClockDomain),
}
struct Number {
    target: Target,
    read: Box<dyn Fn() -> f64>,
    initial: f64,
    factor: f64,
}
impl Number {
    fn changed(&self) -> bool {
        ((self.read)() - self.initial).abs() >= 0.5
    }
    fn raw(&self) -> i64 {
        ((self.read)() * self.factor).round() as i64
    }
}
struct Selector {
    choice: gtk::DropDown,
    values: Vec<String>,
    initial: u32,
}

/// Everything the page shows for one catalog.
#[derive(Default)]
struct Editors {
    fan_initial: Option<(Choice, i64, Vec<Point>)>,
    fan_choice: Rc<Cell<Option<Choice>>>,
    fixed: Option<gtk::Scale>,
    curve: Rc<RefCell<Vec<Point>>>,
    numbers: Vec<Number>,
    performance: Option<Selector>,
    workload: Option<Selector>,
}
impl Editors {
    fn fixed(&self) -> i64 {
        self.fixed.as_ref().map_or(fan_card::FIXED_DEFAULT, |s| s.value().round() as i64)
    }
    fn fan_changed(&self) -> bool {
        let (Some(choice), Some((initial, fixed, curve))) = (self.fan_choice.get(), &self.fan_initial) else {
            return false;
        };
        choice != *initial
            || choice == Choice::Mode(FanMode::Fixed) && self.fixed() != *fixed
            || choice == Choice::Custom && *self.curve.borrow() != *curve
    }
    fn changed(&self) -> bool {
        self.fan_changed()
            || self.numbers.iter().any(Number::changed)
            || self.performance.as_ref().is_some_and(|s| s.choice.selected() != s.initial)
            || self.workload.as_ref().is_some_and(|s| s.choice.selected() != s.initial)
    }
    /// Changed settings only, as controller operations.
    fn touched(&self, catalog: &Catalog) -> Result<Vec<Operation>> {
        let mut out = Vec::new();
        if self.fan_changed() {
            match self.fan_choice.get() {
                Some(Choice::Mode(mode)) => out.extend(fan_card::operations(catalog, mode, self.fixed())?),
                Some(Choice::Custom) => {
                    let points = self.curve.borrow().clone();
                    catalog.curve.as_ref().ok_or("Courbe indisponible")?.validate(&points)?;
                    out.push(Operation::FanCurve { points });
                    let zero_rpm = ScalarTarget::Fan { setting: FanSetting::ZeroRpm };
                    if catalog.scalars.iter().any(|s| s.target == zero_rpm && s.current == 1 && s.limits.is_some()) {
                        out.push(Operation::Scalar { target: zero_rpm, value: 0 });
                    }
                }
                None => {}
            }
        }
        let mut clocks: Vec<(ClockDomain, Option<i64>, Option<i64>)> = Vec::new();
        for number in self.numbers.iter().filter(|n| n.changed()) {
            match number.target {
                Target::Scalar(target) => {
                    // A fine fan setting set by hand wins over the one of the chosen mode.
                    out.retain(|o| !matches!(o, Operation::Scalar { target: t, .. } if *t == target));
                    out.push(Operation::Scalar { target, value: number.raw() });
                }
                Target::ClockMin(domain) | Target::ClockMax(domain) => {
                    if !clocks.iter().any(|c| c.0 == domain) {
                        clocks.push((domain, None, None));
                    }
                    let entry = clocks.iter_mut().find(|c| c.0 == domain).unwrap();
                    if matches!(number.target, Target::ClockMin(_)) {
                        entry.1 = Some(number.raw());
                    } else {
                        entry.2 = Some(number.raw());
                    }
                }
            }
        }
        for (domain, minimum, maximum) in clocks {
            out.push(Operation::Clocks { domain, minimum, maximum });
        }
        if let Some(s) = self.performance.as_ref().filter(|s| s.choice.selected() != s.initial) {
            out.push(Operation::Performance { mode: s.values[s.choice.selected() as usize].clone() });
        }
        if let Some(s) = self.workload.as_ref().filter(|s| s.choice.selected() != s.initial) {
            let index = s.values[s.choice.selected() as usize].parse().map_err(|_| "Profil de charge inconnu")?;
            out.push(Operation::Workload { index });
        }
        Ok(out)
    }
}
#[derive(PartialEq, Eq)]
enum Key {
    Fan,
    Scalar(String),
    Clock(ClockDomain),
    Performance,
    Workload,
}
fn key(operation: &Operation) -> Key {
    match operation {
        Operation::Scalar { target, .. } => Key::Scalar(format!("{target:?}")),
        Operation::FanCurve { .. } | Operation::FanAutomatic {} | Operation::FanSoftware { .. } => Key::Fan,
        Operation::Clocks { domain, .. } => Key::Clock(*domain),
        Operation::Performance { .. } => Key::Performance,
        Operation::Workload { .. } => Key::Workload,
    }
}
/// Base operations kept, those replaced by the changes removed, changes appended.
fn merge(base: &[Operation], touched: Vec<Operation>, fan_changed: bool) -> Vec<Operation> {
    let mut out: Vec<Operation> = base
        .iter()
        .filter(|old| !(fan_changed && fan_card::fan_operation(old)))
        .filter(|old| !touched.iter().any(|new| key(new) == key(old)))
        .cloned()
        .collect();
    out.extend(touched);
    out
}

const DPM: [(&str, &str); 8] = [
    ("auto", "Automatique (conseillé)"),
    ("low", "Économie maximale"),
    ("high", "Performances maximales"),
    ("manual", "Manuel (requis par les fréquences)"),
    ("profile_standard", "Profil fixe standard"),
    ("profile_min_sclk", "Profil fixe · GPU au minimum"),
    ("profile_min_mclk", "Profil fixe · mémoire au minimum"),
    ("profile_peak", "Profil fixe · crête"),
];
fn workload_name(name: &str) -> String {
    match name {
        "BOOTUP_DEFAULT" => "Par défaut",
        "3D_FULL_SCREEN" => "Jeux 3D (plein écran)",
        "POWER_SAVING" => "Économie d’énergie",
        "VIDEO" => "Vidéo",
        "VR" => "Réalité virtuelle",
        "COMPUTE" => "Calcul",
        "CUSTOM" => "Personnalisé",
        other => return other.to_owned(),
    }
    .into()
}
/// Plain names for driver settings: (title, explanation, unit, factor).
fn describe(target: ScalarTarget) -> (&'static str, &'static str, &'static str, f64) {
    match target {
        ScalarTarget::Fan { setting } => match setting {
            FanSetting::AcousticLimit => ("Vitesse max du ventilateur", "Le firmware ne dépasse pas cette vitesse en mode automatique.", "tr/min", 1.),
            FanSetting::AcousticTarget => ("Vitesse visée", "Vitesse que le firmware essaie de garder tant que la température le permet.", "tr/min", 1.),
            FanSetting::TargetTemperature => ("Température visée", "Le firmware accélère pour rester sous cette température (junction).", "°C", 1.),
            FanSetting::MinimumPwm => ("Vitesse minimale", "Le ventilateur ne descend pas sous cette vitesse quand il tourne.", "%", 1.),
            FanSetting::ZeroRpm => ("Arrêt au repos (Zero RPM)", "1 : le ventilateur s’arrête quand la carte est froide. 0 : il tourne toujours.", "", 1.),
            FanSetting::ZeroRpmStopTemperature => ("Arrêt sous", "Température sous laquelle le ventilateur peut s’arrêter.", "°C", 1.),
        },
        ScalarTarget::PowerCap { .. } => ("Limite de puissance", "", "W", 1e6),
        ScalarTarget::VoltageOffset {} => ("Décalage de tension", "Valeur négative = moins de tension (undervolt). Trop bas : plantages possibles.", "mV", 1.),
    }
}

// ------------------------------------------------------------------ page

struct Page {
    header: gtk::Label,
    sections: gtk::Box,
    status: gtk::Label,
    apply: gtk::Button,
    name: gtk::Entry,
    save_row: gtk::Box,
    confirm: gtk::CheckButton,
    catalog: RefCell<Option<Catalog>>,
    editors: RefCell<Editors>,
    /// Named profile being edited from the Profils page, if any.
    editing: RefCell<Option<Profile>>,
}

fn manual_profile(pci: &str) -> Option<Profile> {
    let id = fan_card::manual_id(pci);
    Config::load().ok().and_then(|c| c.profiles.into_iter().find(|p| p.id == id))
}
fn row(title: &str, help: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    row.add_css_class("gs-dash-slider-row");
    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_hexpand(true);
    words.append(&text(title, "gs-dash-row-title"));
    if !help.is_empty() {
        words.append(&text(help, "gs-dash-muted"));
    }
    row.append(&words);
    control.set_valign(gtk::Align::Center);
    row.append(control);
    row
}
fn spin(limits: Limits, value: f64, factor: f64) -> gtk::SpinButton {
    let spin = gtk::SpinButton::with_range(limits.minimum as f64 / factor, limits.maximum as f64 / factor, 1.);
    spin.set_digits(0);
    spin.set_value(value);
    spin.set_width_chars(6);
    spin
}
fn base_value<T>(base: Option<&Request>, find: impl Fn(&Operation) -> Option<T>) -> Option<T> {
    base.and_then(|r| r.operations.iter().find_map(find))
}

impl Page {
    fn changed_callback(self: &Rc<Self>) -> impl Fn() + Clone + 'static {
        let page = Rc::downgrade(self);
        move || {
            if let Some(page) = page.upgrade() {
                page.refresh();
            }
        }
    }

    /// Rebuild the sections for a catalog, starting from `base` (profile in force or edited).
    fn build(self: &Rc<Self>, catalog: &Catalog, base: Option<&Request>) {
        while let Some(child) = self.sections.first_child() {
            self.sections.remove(&child);
        }
        let mut editors = Editors::default();
        let changed = self.changed_callback();
        let initial_scalar = |target: ScalarTarget, current: i64| {
            base_value(base, |o| match o {
                Operation::Scalar { target: t, value } if *t == target => Some(*value),
                _ => None,
            })
            .unwrap_or(current)
        };
        self.sections.append(&self.fan_section(catalog, base, &mut editors));

        // -------------------------------------------------- Puissance
        let power = catalog.scalars.iter().find(|s| {
            matches!(s.target, ScalarTarget::PowerCap { .. }) && s.limits.is_some_and(|l| l.maximum > l.minimum)
        });
        if let Some(scalar) = power {
            let limits = scalar.limits.unwrap();
            let section = card(
                "Puissance",
                "Baisser la limite réduit la chaleur, le bruit et la consommation, avec un peu moins d’images par seconde.",
            );
            let initial = (initial_scalar(scalar.target, scalar.current) as f64 / 1e6).round();
            let scale = gtk::Scale::with_range(
                gtk::Orientation::Horizontal,
                (limits.minimum as f64 / 1e6).ceil(),
                (limits.maximum as f64 / 1e6).floor(),
                1.,
            );
            scale.set_hexpand(true);
            scale.set_draw_value(false);
            scale.set_value(initial);
            let value = text(&format!("{initial:.0} W"), "gs-dash-row-value");
            value.set_width_chars(6);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            line.add_css_class("gs-dash-slider-row");
            line.append(&title("Limite de puissance"));
            line.append(&scale);
            line.append(&value);
            section.append(&line);
            section.append(&text(
                &format!(
                    "Plage autorisée par la carte : {:.0} à {:.0} W.",
                    limits.minimum as f64 / 1e6,
                    limits.maximum as f64 / 1e6
                ),
                "gs-dash-muted",
            ));
            let c = changed.clone();
            scale.connect_value_changed(move |s| {
                value.set_text(&format!("{:.0} W", s.value()));
                c();
            });
            let read = scale.clone();
            editors.numbers.push(Number {
                target: Target::Scalar(scalar.target),
                read: Box::new(move || read.value()),
                initial,
                factor: 1e6,
            });
            self.sections.append(&section);
        }

        // -------------------------------------------------- Avancé
        let advanced = gtk::Box::new(gtk::Orientation::Vertical, 10);
        advanced.set_margin_top(10);
        let subtitle = |title: &str| {
            let label = text(title, "gs-dash-row-title");
            label.set_margin_top(8);
            label.add_css_class("gs-dash-accent");
            label
        };
        let mut any = false;
        // Frequencies and voltage.
        let mut frequency_rows = Vec::new();
        for clock in &catalog.clocks {
            let Some(limits) = clock.limits else { continue };
            let base_clock = base_value(base, |o| match o {
                Operation::Clocks { domain, minimum, maximum } if *domain == clock.domain => Some((*minimum, *maximum)),
                _ => None,
            });
            let what = if clock.domain == ClockDomain::Gpu { "GPU" } else { "mémoire" };
            for (minimum, current, base_bound) in [
                (true, clock.minimum, base_clock.and_then(|b| b.0)),
                (false, clock.maximum, base_clock.and_then(|b| b.1)),
            ] {
                let Some(current) = current else { continue };
                let initial = base_bound.unwrap_or(current) as f64;
                let input = spin(limits, initial, 1.);
                let help = if !minimum && clock.domain == ClockDomain::Gpu {
                    "Plus bas : moins de chaleur. Plus haut : overclock, stabilité non garantie."
                } else {
                    ""
                };
                let bound = if minimum { "minimale" } else { "maximale" };
                frequency_rows.push(row(&format!("Fréquence {what} {bound} (MHz)"), help, &input));
                let c = changed.clone();
                input.connect_value_changed(move |_| c());
                let read = input.clone();
                editors.numbers.push(Number {
                    target: if minimum { Target::ClockMin(clock.domain) } else { Target::ClockMax(clock.domain) },
                    read: Box::new(move || read.value()),
                    initial,
                    factor: 1.,
                });
            }
        }
        let voltage = catalog
            .scalars
            .iter()
            .find(|s| matches!(s.target, ScalarTarget::VoltageOffset {}) && s.limits.is_some());
        if !frequency_rows.is_empty() || voltage.is_some() {
            any = true;
            advanced.append(&subtitle("Fréquences et tension"));
            for r in frequency_rows {
                advanced.append(&r);
            }
            if let Some(s) = voltage {
                let (title, help, unit, factor) = describe(s.target);
                let initial = initial_scalar(s.target, s.current) as f64 / factor;
                let input = spin(s.limits.unwrap(), initial, factor);
                advanced.append(&row(&format!("{title} ({unit})"), help, &input));
                let c = changed.clone();
                input.connect_value_changed(move |_| c());
                let read = input.clone();
                editors.numbers.push(Number { target: Target::Scalar(s.target), read: Box::new(move || read.value()), initial, factor });
            }
            self.confirm.set_label(Some("J’ai compris les risques : autoriser fréquences et tension"));
            self.confirm.set_active(base.is_some_and(|r| r.advanced_confirmed));
            if let Some(parent) = self.confirm.parent() {
                if let Some(parent) = parent.downcast_ref::<gtk::Box>() {
                    parent.remove(&self.confirm);
                }
            }
            advanced.append(&self.confirm);
        }
        let fine_fan: Vec<&Scalar> = catalog
            .scalars
            .iter()
            .filter(|s| matches!(s.target, ScalarTarget::Fan { .. }) && s.limits.is_some())
            .collect();
        if !fine_fan.is_empty() {
            any = true;
            advanced.append(&subtitle("Ventilation fine (firmware)"));
            advanced.append(&text(
                "Ces valeurs ajustent le mode automatique du firmware. Elles ne vont pas avec une vitesse fixe ou une courbe personnalisée.",
                "gs-dash-muted",
            ));
            for s in fine_fan {
                let (title, help, unit, factor) = describe(s.target);
                let initial = initial_scalar(s.target, s.current) as f64;
                if s.target == (ScalarTarget::Fan { setting: FanSetting::ZeroRpm }) {
                    let switch = gtk::Switch::new();
                    switch.set_active(initial >= 1.);
                    advanced.append(&row(title, "Activé : le ventilateur s’arrête quand la carte est froide.", &switch));
                    let c = changed.clone();
                    switch.connect_active_notify(move |_| c());
                    let read = switch.clone();
                    editors.numbers.push(Number {
                        target: Target::Scalar(s.target),
                        read: Box::new(move || if read.is_active() { 1. } else { 0. }),
                        initial,
                        factor,
                    });
                    continue;
                }
                let input = spin(s.limits.unwrap(), initial, factor);
                let title = if unit.is_empty() { title.to_owned() } else { format!("{title} ({unit})") };
                advanced.append(&row(&title, help, &input));
                let c = changed.clone();
                input.connect_value_changed(move |_| c());
                let read = input.clone();
                editors.numbers.push(Number { target: Target::Scalar(s.target), read: Box::new(move || read.value()), initial, factor });
            }
        }
        let dpm = catalog.performance.as_deref().filter(|m| PERFORMANCE_MODES.contains(m));
        if dpm.is_some() || !catalog.workloads.is_empty() {
            any = true;
            advanced.append(&subtitle("Modes du pilote"));
        }
        if let Some(mode) = dpm {
            let current = base_value(base, |o| match o {
                Operation::Performance { mode } => Some(mode.clone()),
                _ => None,
            })
            .unwrap_or_else(|| mode.to_owned());
            let names: Vec<&str> = DPM.iter().map(|(_, n)| *n).collect();
            let choice = gtk::DropDown::from_strings(&names);
            let initial = DPM.iter().position(|(m, _)| *m == current).unwrap_or(0) as u32;
            choice.set_selected(initial);
            advanced.append(&row("Mode de performance", "Laisser « Automatique » sauf besoin précis.", &choice));
            let c = changed.clone();
            choice.connect_selected_notify(move |_| c());
            editors.performance = Some(Selector { choice, values: DPM.iter().map(|(m, _)| (*m).to_owned()).collect(), initial });
        }
        if !catalog.workloads.is_empty() {
            let current = base_value(base, |o| match o {
                Operation::Workload { index } => Some(*index),
                _ => None,
            })
            .or_else(|| catalog.workloads.iter().find(|w| w.active).map(|w| w.index));
            let names: Vec<String> = catalog.workloads.iter().map(|w| workload_name(&w.name)).collect();
            let choice = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
            let initial = catalog.workloads.iter().position(|w| Some(w.index) == current).unwrap_or(0) as u32;
            choice.set_selected(initial);
            advanced.append(&row(
                "Profil de charge",
                "Indique au pilote le type d’usage (jeux, vidéo…). Active le contrôle manuel des fréquences du pilote.",
                &choice,
            ));
            let c = changed.clone();
            choice.connect_selected_notify(move |_| c());
            editors.workload = Some(Selector {
                choice,
                values: catalog.workloads.iter().map(|w| w.index.to_string()).collect(),
                initial,
            });
        }
        // Driver vocabulary stays available, out of the way.
        let mut details = catalog
            .scalars
            .iter()
            .map(|s| format!("{} : {} ({})", describe(s.target).0, s.label, s.source))
            .collect::<Vec<_>>();
        details.extend(catalog.unavailable.iter().map(|u| format!("Non exposé · {u}")));
        if !details.is_empty() {
            any = true;
            let technical = gtk::Expander::new(Some("Détails techniques du pilote"));
            let label = text(&details.join("\n"), "gs-dash-muted");
            label.set_selectable(true);
            technical.set_child(Some(&label));
            advanced.append(&technical);
        }
        if any {
            let heading = gtk::Box::new(gtk::Orientation::Vertical, 2);
            heading.append(&text("Réglages avancés", "gs-dash-title"));
            heading.append(&text(
                "Pour utilisateurs expérimentés. Une mauvaise valeur peut faire planter les jeux ou le système.",
                "gs-dash-muted",
            ));
            let expander = gtk::Expander::new(None);
            expander.set_label_widget(Some(&heading));
            expander.set_child(Some(&advanced));
            let advanced_card = gtk::Box::new(gtk::Orientation::Vertical, 0);
            advanced_card.add_css_class("gs-dash-card");
            advanced_card.append(&expander);
            self.sections.append(&advanced_card);
        }
        *self.editors.borrow_mut() = editors;
        self.refresh();
    }

    fn fan_section(self: &Rc<Self>, catalog: &Catalog, base: Option<&Request>, editors: &mut Editors) -> gtk::Box {
        let section = card("Ventilation", "");
        let control = fan_card::control(catalog);
        if control == Control::None {
            section.append(&text(
                "Le pilote de cette carte ne permet pas de régler la ventilation. La carte la gère seule.",
                "gs-dash-muted",
            ));
            return section;
        }
        let changed = self.changed_callback();
        let recognised = base.and_then(|r| fan_card::recognise(catalog, r));
        let base_curve = base_value(base, |o| match o {
            Operation::FanCurve { points } => Some(points.clone()),
            _ => None,
        });
        let driver_curve = catalog.curve.as_ref().and_then(fan_card::usable_points);
        let (choice, fixed) = match (recognised, &base_curve) {
            (Some((mode, fixed)), _) => (Choice::Mode(mode), fixed),
            (None, Some(_)) => (Choice::Custom, fan_card::FIXED_DEFAULT),
            (None, None) => match catalog.hwmon_fan.as_ref() {
                Some(f) if catalog.curve.is_none() && f.mode == 1 => (
                    Choice::Mode(FanMode::Fixed),
                    f.manual_pwm.map_or(fan_card::FIXED_DEFAULT, |raw| raw * 100 / f.pwm_maximum.max(1)),
                ),
                _ => (Choice::Mode(FanMode::Automatic), fan_card::FIXED_DEFAULT),
            },
        };
        let fixed = fixed.clamp(fan_card::FIXED_FLOOR, 100);
        let curve_points = base_curve.or(driver_curve).unwrap_or_default();
        *editors.curve.borrow_mut() = curve_points.clone();
        editors.fan_initial = Some((choice, fixed, curve_points));
        editors.fan_choice.set(Some(choice));

        let modes = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        modes.set_homogeneous(true);
        let explain = text("", "gs-dash-muted");
        let fixed_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        fixed_row.add_css_class("gs-dash-slider-row");
        fixed_row.append(&title("Vitesse"));
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, fan_card::FIXED_FLOOR as f64, 100., 1.);
        scale.set_hexpand(true);
        scale.set_draw_value(false);
        scale.set_value(fixed as f64);
        fixed_row.append(&scale);
        let fixed_value = text(&format!("{fixed} %"), "gs-dash-row-value");
        fixed_value.set_width_chars(5);
        fixed_row.append(&fixed_value);
        {
            let c = changed.clone();
            scale.connect_value_changed(move |s| {
                fixed_value.set_text(&format!("{:.0} %", s.value()));
                c();
            });
        }
        editors.fixed = Some(scale);
        let custom_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let limits = catalog.curve.as_ref().and_then(|c| Some((c.temperature?, c.pwm_percent?)));
        if let Some((tl, pl)) = limits {
            custom_box.append(&self.curve_editor(editors.curve.clone(), tl, pl));
        }
        let mut all: Vec<(Choice, &str)> = fan_card::MODES.iter().map(|(m, n)| (Choice::Mode(*m), *n)).collect();
        if limits.is_some() {
            all.push((Choice::Custom, "Personnalisé"));
        }
        let update = {
            let (explain, fixed_row, custom_box, chosen) =
                (explain.clone(), fixed_row.clone(), custom_box.clone(), editors.fan_choice.clone());
            move || {
                let choice = chosen.get().unwrap_or(Choice::Mode(FanMode::Automatic));
                explain.set_text(match choice {
                    Choice::Mode(FanMode::Fixed) => fan_card::fixed_explanation(control),
                    Choice::Mode(mode) => fan_card::explanation(control, mode),
                    Choice::Custom => {
                        "Votre propre courbe : la vitesse suit la température. Ventilation manuelle : la température visée et la vitesse max ne s’appliquent plus, et le ventilateur ne s’arrête plus au repos."
                    }
                });
                fixed_row.set_visible(choice == Choice::Mode(FanMode::Fixed));
                custom_box.set_visible(choice == Choice::Custom);
            }
        };
        let mut first: Option<gtk::ToggleButton> = None;
        for (value, name) in all {
            let button = gtk::ToggleButton::with_label(name);
            button.add_css_class("gs-dash-tile");
            match &first {
                Some(f) => button.set_group(Some(f)),
                None => first = Some(button.clone()),
            }
            button.set_active(value == choice);
            let (chosen, update, c) = (editors.fan_choice.clone(), update.clone(), changed.clone());
            button.connect_toggled(move |b| {
                if b.is_active() {
                    chosen.set(Some(value));
                    update();
                    c();
                }
            });
            modes.append(&button);
        }
        update();
        section.append(&modes);
        section.append(&explain);
        section.append(&fixed_row);
        section.append(&custom_box);
        section
    }

    /// Draggable firmware curve; each point stays between its neighbours.
    fn curve_editor(self: &Rc<Self>, points: Rc<RefCell<Vec<Point>>>, tl: Limits, pl: Limits) -> gtk::Box {
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let area = gtk::DrawingArea::new();
        area.set_content_height(220);
        area.set_hexpand(true);
        area.add_css_class("gs-gpu-chart");
        draw_curve(&area, points.clone(), tl, pl);
        box_.append(&area);
        let summary = text("", "gs-dash-muted");
        summary.add_css_class("gs-game-tnum");
        box_.append(&summary);
        box_.append(&text(
            "Faites glisser les points : vers la droite = plus chaud, vers le haut = plus vite.",
            "gs-dash-muted",
        ));
        let describe_points = {
            let (points, summary) = (points.clone(), summary.clone());
            move || {
                summary.set_text(
                    &points
                        .borrow()
                        .iter()
                        .map(|p| format!("{} °C → {} %", p.temperature, p.pwm_percent))
                        .collect::<Vec<_>>()
                        .join("   ·   "),
                )
            }
        };
        describe_points();
        // Same geometry as draw_curve.
        let geometry = |area: &gtk::DrawingArea| ((area.width() as f64 - 50.).max(1.), (area.height() as f64 - 40.).max(1.));
        let span = |l: Limits| (l.maximum - l.minimum).max(1) as f64;
        let to_xy = move |p: &Point, w: f64, h: f64| {
            (
                38. + w * (p.temperature - tl.minimum) as f64 / span(tl),
                12. + h * (1. - (p.pwm_percent - pl.minimum) as f64 / span(pl)),
            )
        };
        let drag = gtk::GestureDrag::new();
        let chosen = Rc::new(Cell::new(None::<usize>));
        let origin = Rc::new(Cell::new((0., 0.)));
        {
            let (points, chosen, origin, weak) = (points.clone(), chosen.clone(), origin.clone(), area.downgrade());
            drag.connect_drag_begin(move |_, x, y| {
                let Some(area) = weak.upgrade() else { return };
                let (w, h) = geometry(&area);
                let best = points
                    .borrow()
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let (px, py) = to_xy(p, w, h);
                        (i, (px - x).powi(2) + (py - y).powi(2))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                chosen.set(best.filter(|(_, d)| *d <= 900.).map(|(i, _)| i));
                origin.set((x, y));
            });
        }
        {
            let (weak, changed) = (area.downgrade(), self.changed_callback());
            drag.connect_drag_update(move |_, dx, dy| {
                let (Some(index), Some(area)) = (chosen.get(), weak.upgrade()) else { return };
                let (x, y) = origin.get();
                let (w, h) = geometry(&area);
                {
                    let mut points = points.borrow_mut();
                    let low_t = if index == 0 { tl.minimum } else { points[index - 1].temperature };
                    let high_t = points.get(index + 1).map_or(tl.maximum, |n| n.temperature);
                    let low_p = if index == 0 { pl.minimum } else { points[index - 1].pwm_percent };
                    let high_p = points.get(index + 1).map_or(pl.maximum, |n| n.pwm_percent);
                    let temperature = (tl.minimum as f64 + ((x + dx - 38.) / w).clamp(0., 1.) * span(tl)).round() as i64;
                    let percent = (pl.minimum as f64 + (1. - ((y + dy - 12.) / h).clamp(0., 1.)) * span(pl)).round() as i64;
                    points[index] = Point {
                        temperature: temperature.clamp(low_t, high_t),
                        pwm_percent: percent.clamp(low_p, high_p),
                    };
                }
                area.queue_draw();
                describe_points();
                changed();
            });
        }
        area.add_controller(drag);
        box_
    }

    fn base(&self, catalog: &Catalog) -> Option<Profile> {
        self.editing.borrow().clone().or_else(|| manual_profile(&catalog.identity.pci))
    }
    fn refresh(&self) {
        let ready = self.catalog.borrow().is_some();
        let changed = self.editors.try_borrow().is_ok_and(|e| e.changed());
        let busy = crate::profiles_page::pending_apply() || crate::live_settings::benchmark_running();
        self.apply.set_sensitive(ready && !busy && (changed || self.editing.borrow().is_some()));
    }

    fn submit(self: &Rc<Self>, activate: bool) {
        if crate::live_settings::benchmark_running() {
            self.status.set_text("Attendre la fin du benchmark.");
            return;
        }
        let Some(catalog) = self.catalog.borrow().clone() else {
            return;
        };
        let (touched, fan_changed) = {
            let editors = self.editors.borrow();
            match editors.touched(&catalog) {
                Ok(t) => (t, editors.fan_changed()),
                Err(e) => {
                    self.status.set_text(&e);
                    return;
                }
            }
        };
        let editing = self.editing.borrow().clone();
        let base = self.base(&catalog);
        let operations = merge(
            base.as_ref().map(|p| p.request.operations.as_slice()).unwrap_or_default(),
            touched,
            fan_changed,
        );
        if operations.is_empty() {
            self.status.set_text("Rien à enregistrer : modifiez d’abord un réglage.");
            return;
        }
        let advanced = operations.iter().any(Operation::advanced);
        let confirmed = self.confirm.is_active() || base.as_ref().is_some_and(|p| p.request.advanced_confirmed);
        if advanced && !confirmed {
            self.status.set_text("Réglages avancés : cochez « J’ai compris les risques » avant d’appliquer.");
            return;
        }
        let request = Request {
            schema_version: 1,
            advanced_confirmed: advanced && confirmed,
            identity: catalog.identity.clone(),
            fan_recovery: base.as_ref().map_or(FanRecovery::Automatic, |p| p.request.fan_recovery),
            operations,
        };
        if let Err(error) = check_request(&catalog, &request) {
            let hint = if error.contains("Courbe personnalisée") {
                " Les réglages de « Ventilation fine » ne vont pas avec une vitesse fixe ou une courbe personnalisée."
            } else {
                ""
            };
            self.status.set_text(&format!("Réglage refusé : {error}.{hint}"));
            return;
        }
        let typed = self.name.text().trim().to_owned();
        let (id, name) = match (&editing, activate) {
            (Some(p), _) => (p.id.clone(), if typed.is_empty() { p.name.clone() } else { typed }),
            (None, true) => (
                fan_card::manual_id(&catalog.identity.pci),
                base.as_ref().map_or_else(|| "Réglages rapides".to_owned(), |p| p.name.clone()),
            ),
            (None, false) => {
                if typed.is_empty() {
                    self.status.set_text("Donnez un nom au profil, par exemple « Jeux ».");
                    self.name.grab_focus();
                    return;
                }
                (gameshift_profiles::new_id().unwrap_or_default(), typed)
            }
        };
        let profile = Profile { id: id.clone(), name, request };
        if editing.is_some() || !activate {
            *self.editing.borrow_mut() = Some(profile.clone());
            self.show_editing();
        }
        self.apply.set_sensitive(false);
        let label = profile.name.clone();
        crate::profiles_page::profile_task(&self.status, move || {
            if activate {
                gameshift_profiles::component()?;
                gameshift_profiles::start()?;
            }
            let saved_id = id.clone();
            crate::profiles_page::update(move |config| {
                match config.profiles.iter_mut().find(|p| p.id == profile.id) {
                    Some(old) => *old = profile,
                    None => config.profiles.push(profile),
                }
                if activate {
                    config.mode = Mode::Manual { profile: id };
                }
                Ok(())
            })?;
            let active_saved = gameshift_profiles::call(serde_json::json!({"command":"get"}))
                .is_ok_and(|s| s["active"].as_str() == Some(saved_id.as_str()));
            if activate || active_saved {
                gameshift_profiles::wait_transition()?;
            }
            Ok(if activate {
                "✓ Réglages appliqués. Ils restent actifs même fenêtre fermée.".into()
            } else {
                format!("✓ Profil « {label} » enregistré. Associez-le à un jeu depuis Profils.")
            })
        });
        // The saved state becomes the new starting point once the agent has answered.
        let page = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(250), move || {
            if crate::profiles_page::pending_apply() {
                return glib::ControlFlow::Continue;
            }
            if let Some(page) = page.upgrade() {
                page.reload();
            }
            glib::ControlFlow::Break
        });
    }
    fn reload(self: &Rc<Self>) {
        let Some(catalog) = self.catalog.borrow().clone() else { return };
        let base = self.base(&catalog);
        self.build(&catalog, base.as_ref().map(|p| &p.request));
    }
    fn show_editing(&self) {
        match self.editing.borrow().as_ref() {
            Some(p) => {
                self.header.set_text(&format!("Modification du profil « {} »", p.name));
                self.name.set_text(&p.name);
                self.save_row.set_visible(true);
            }
            None => {
                self.header.set_text("Réglages de la carte graphique");
                self.name.set_text("");
            }
        }
    }
}

fn intro() -> gtk::Label {
    text(
        "Choisissez, puis « Appliquer ». Rien ne change avant. Vos réglages restent actifs même fenêtre fermée.",
        "gs-dash-muted",
    )
}
/// Footer: status, optional profile name, then the three actions.
fn footer() -> (gtk::Box, gtk::Label, gtk::Box, gtk::Entry, gtk::Button, gtk::Button, gtk::Button, gtk::Button) {
    let footer = gtk::Box::new(gtk::Orientation::Vertical, 8);
    footer.add_css_class("gs-dash-card");
    let status = text("", "gs-dash-muted");
    status.set_selectable(true);
    status.set_visible(false);
    status.connect_label_notify(|s| s.set_visible(!s.text().is_empty()));
    footer.append(&status);
    let save_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let name = gtk::Entry::new();
    name.set_placeholder_text(Some("Nom du profil, par exemple « Jeux »"));
    name.set_hexpand(true);
    let save = gtk::Button::with_label("Enregistrer");
    save_row.append(&name);
    save_row.append(&save);
    save_row.set_visible(false);
    footer.append(&save_row);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let automatic = gtk::Button::with_label("Revenir aux réglages d’origine");
    automatic.add_css_class("gs-dash-link");
    automatic.set_tooltip_text(Some(
        "Rend la main au pilote (ventilation et performances automatiques). Vos profils sont conservés.",
    ));
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let show_save = gtk::Button::with_label("Enregistrer comme profil…");
    let apply = gtk::Button::with_label("Appliquer");
    apply.add_css_class("gs-dash-apply");
    buttons.append(&automatic);
    buttons.append(&spacer);
    buttons.append(&show_save);
    buttons.append(&apply);
    footer.append(&buttons);
    (footer, status, save_row, name, save, automatic, show_save, apply)
}
fn new_page(header: gtk::Label, sections: gtk::Box, status: gtk::Label, apply: gtk::Button, name: gtk::Entry, save_row: gtk::Box) -> Rc<Page> {
    Rc::new(Page {
        header,
        sections,
        status,
        apply,
        name,
        save_row,
        confirm: gtk::CheckButton::new(),
        catalog: RefCell::new(None),
        editors: RefCell::new(Editors::default()),
        editing: RefCell::new(None),
    })
}

pub fn panel(selected: Rc<RefCell<Option<String>>>) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 14);
    root.add_css_class("gs-dash");
    let header = text("Réglages de la carte graphique", "gs-dash-title");
    root.append(&header);
    root.append(&intro());
    // Activation only stands out while the controller is missing or outdated.
    let installed = gameshift_profiles::component()
        .ok()
        .is_some_and(|c| gameshift_profiles::current_component_version(&c));
    if !installed {
        root.append(&crate::profiles_page::activation());
    }
    let sections = gtk::Box::new(gtk::Orientation::Vertical, 14);
    root.append(&sections);
    let (footer, status, save_row, name, save, automatic, show_save, apply) = footer();
    status.set_text("Lecture de la carte graphique…");
    root.append(&footer);
    if installed {
        let components = gtk::Expander::new(Some("Contrôleur GameShift"));
        components.set_child(Some(&crate::profiles_page::activation()));
        root.append(&components);
    }
    let page = new_page(header, sections, status.clone(), apply.clone(), name, save_row.clone());
    {
        let changed = page.changed_callback();
        page.confirm.connect_toggled(move |_| changed());
    }
    {
        let page = page.clone();
        apply.connect_clicked(move |_| page.submit(true));
    }
    {
        let page = page.clone();
        save.connect_clicked(move |_| page.submit(false));
    }
    {
        let (row, entry) = (save_row.clone(), page.name.clone());
        show_save.connect_clicked(move |_| {
            row.set_visible(true);
            entry.grab_focus();
        });
    }
    {
        let (status, page) = (status.clone(), Rc::downgrade(&page));
        automatic.connect_clicked(move |_| {
            crate::profiles_page::task(&status, || {
                gameshift_profiles::call(serde_json::json!({"command":"driver_automatic"}))?;
                Ok("✓ Réglages d’origine rétablis : la carte gère seule ventilation et performances.".into())
            });
            if let Some(page) = page.upgrade() {
                *page.editing.borrow_mut() = None;
                page.show_editing();
            }
        });
    }
    let (tx, rx) = mpsc::channel::<(String, Result<Box<Catalog>>)>();
    let loading = Rc::new(Cell::new(false));
    let weak = root.downgrade();
    let mut last_selected = None::<String>;
    glib::timeout_add_local(Duration::from_millis(150), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let current = selected.borrow().clone();
        if current != last_selected && !loading.get() {
            last_selected = current.clone();
            *page.catalog.borrow_mut() = None;
            match current.clone() {
                Some(pci) => {
                    loading.set(true);
                    page.status.set_text("Lecture de la carte graphique…");
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let result = Catalog::discover(&pci).map(Box::new);
                        let _ = tx.send((pci, result));
                    });
                }
                None => page.status.set_text("Aucune carte graphique AMD détectée."),
            }
        }
        while let Ok((pci, result)) = rx.try_recv() {
            loading.set(false);
            if current.as_deref() != Some(&pci) {
                continue;
            }
            match result {
                Ok(catalog) => {
                    *page.catalog.borrow_mut() = Some((*catalog).clone());
                    page.reload();
                    page.status.set_text("");
                }
                Err(error) => page.status.set_text(&format!("Carte illisible : {error}")),
            }
        }
        if NEW_PROFILE.with(|v| v.replace(false)) {
            *page.editing.borrow_mut() = None;
            page.show_editing();
            page.save_row.set_visible(true);
            page.reload();
        }
        if !loading.get() {
            if let Some(profile) = EDIT_PROFILE.with_borrow_mut(Option::take) {
                let catalog = page.catalog.borrow().clone();
                if current.as_deref() != Some(profile.request.identity.pci.as_str()) {
                    page.status.set_text(&format!(
                        "Ce profil concerne une autre carte ({}) : la sélectionner d’abord.",
                        profile.request.identity.pci
                    ));
                } else if let Some(catalog) = catalog {
                    match check_request(&catalog, &profile.request) {
                        Ok(()) => {
                            *page.editing.borrow_mut() = Some(profile.clone());
                            page.show_editing();
                            page.build(&catalog, Some(&profile.request));
                            page.status.set_text("Modifiez puis « Enregistrer », ou « Appliquer » pour l’utiliser tout de suite.");
                        }
                        Err(error) => page.status.set_text(&format!("Profil incompatible avec cette carte : {error}")),
                    }
                } else {
                    EDIT_PROFILE.with_borrow_mut(|p| *p = Some(profile));
                }
            }
        }
        page.refresh();
        glib::ControlFlow::Continue
    });
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page_for(catalog: &Catalog) -> (Rc<Page>, gtk::Box) {
        crate::capture_util::init();
        let header = text("Réglages de la carte graphique", "gs-dash-title");
        let sections = gtk::Box::new(gtk::Orientation::Vertical, 14);
        let (footer, status, save_row, name, _, _, _, apply) = footer();
        let view = gtk::Box::new(gtk::Orientation::Vertical, 14);
        view.add_css_class("gs-dash");
        view.append(&header);
        view.append(&intro());
        view.append(&sections);
        view.append(&footer);
        let page = new_page(header, sections, status, apply, name, save_row);
        *page.catalog.borrow_mut() = Some(catalog.clone());
        page.build(catalog, None);
        (page, view)
    }
    #[test]
    fn merge_keeps_untouched_settings_and_replaces_the_fan_group() {
        let power = ScalarTarget::PowerCap { channel: 1 };
        let base = vec![
            Operation::Scalar { target: power, value: 200_000_000 },
            Operation::FanCurve { points: vec![Point { temperature: 40, pwm_percent: 50 }] },
            Operation::Scalar { target: ScalarTarget::Fan { setting: FanSetting::ZeroRpm }, value: 0 },
        ];
        let merged = merge(&base, vec![Operation::FanAutomatic {}], true);
        assert_eq!(merged.len(), 2);
        assert!(matches!(merged[0], Operation::Scalar { target: ScalarTarget::PowerCap { .. }, .. }));
        assert!(matches!(merged[1], Operation::FanAutomatic {}));
        let merged = merge(&base, vec![Operation::Scalar { target: power, value: 220_000_000 }], false);
        assert_eq!(merged.len(), 3);
        assert!(matches!(merged[2], Operation::Scalar { value: 220_000_000, .. }));
    }
    #[test]
    #[ignore = "Needs a display (GTK widgets); run with xvfb-run"]
    fn untouched_page_sends_nothing_and_changes_are_valid_requests() {
        for catalog in [crate::capture_util::rx7000(), crate::capture_util::rx6000()] {
            let (page, _view) = page_for(&catalog);
            assert!(page.editors.borrow().touched(&catalog).unwrap().is_empty());
            assert!(!page.apply.is_sensitive());
            page.editors.borrow().fan_choice.set(Some(Choice::Mode(FanMode::Cool)));
            let touched = page.editors.borrow().touched(&catalog).unwrap();
            assert!(!touched.is_empty());
            let request = Request {
                schema_version: 1,
                advanced_confirmed: false,
                identity: catalog.identity.clone(),
                fan_recovery: FanRecovery::Automatic,
                operations: touched,
            };
            check_request(&catalog, &request).unwrap();
        }
    }
    fn find<T: IsA<gtk::Widget>>(root: &gtk::Widget, found: &mut Vec<T>) {
        if let Some(w) = root.downcast_ref::<T>() {
            found.push(w.clone());
        }
        let mut child = root.first_child();
        while let Some(c) = child {
            find(&c, found);
            child = c.next_sibling();
        }
    }
    #[test]
    #[ignore = "Explicit GTK capture only; requires GAMESHIFT_CONTROLS_VISUAL_TEST=<dir> and a display"]
    fn controls_capture() {
        let Ok(directory) = std::env::var("GAMESHIFT_CONTROLS_VISUAL_TEST") else { return };
        for (name, catalog, mode, expand) in [
            ("1-rx7000-ouvert", crate::capture_util::rx7000(), "Automatique", false),
            ("2-rx7000-personnalise", crate::capture_util::rx7000(), "Personnalisé", false),
            ("3-rx7000-avance-deplie", crate::capture_util::rx7000(), "Équilibré", true),
            ("4-rx6000-vitesse-fixe", crate::capture_util::rx6000(), "Vitesse fixe", false),
        ] {
            let (page, view) = page_for(&catalog);
            let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
            find(view.upcast_ref(), &mut buttons);
            if let Some(b) = buttons.iter().find(|b| b.label().as_deref() == Some(mode)) {
                b.set_active(true);
            }
            let mut expanders: Vec<gtk::Expander> = Vec::new();
            find(view.upcast_ref(), &mut expanders);
            if let Some(e) = expanders.first() {
                e.set_expanded(expand);
            }
            let _ = &page;
            crate::capture_util::save(&view, &format!("{directory}/{name}.png"), 1000, &["gs-gpu"]);
        }
    }
}
