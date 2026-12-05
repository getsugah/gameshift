//! Home dashboard cards (maquette « Tableau de bord »). Every value shown here is
//! read from the machine or a recorded Aurelia session; missing data stays « — ».
use adw::prelude::*;
use gameshift_control::{
    check_request, Catalog, ClockDomain, FanRecovery, Operation, Point, Request, ScalarTarget,
};
use gameshift_profiles::{Config, Mode, Profile};
use gameshift_system_bench::system::scoring::abp;
use gtk::glib;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

pub fn text(value: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(value));
    label.set_xalign(0.);
    label.add_css_class(class);
    label
}
fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}
fn grouped(value: f64, digits: usize) -> String {
    let raw = format!("{value:.digits$}");
    let (integer, decimals) = raw.split_once('.').unwrap_or((&raw, ""));
    let (sign, integer) = integer
        .strip_prefix('-')
        .map(|i| ("-", i))
        .unwrap_or(("", integer));
    let mut out = String::from(sign);
    for (i, c) in integer.chars().enumerate() {
        if i > 0 && (integer.len() - i).is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    if !decimals.is_empty() {
        out.push(',');
        out.push_str(decimals);
    }
    out
}
pub fn number(value: Option<f64>, digits: usize, unit: &str) -> String {
    value
        .filter(|v| v.is_finite())
        .map(|v| format!("{} {unit}", grouped(v, digits)).trim_end().to_owned())
        .unwrap_or_else(|| "—".into())
}

/// Dashboard card with a heading (icon + title) and an optional right-hand widget.
pub fn card(title: &str, symbol: &str, class: &str) -> (gtk::Box, gtk::Box) {
    let card = crate::gloss_card::column(10);
    card.add_css_class("gs-dash-card");
    card.add_css_class(class);
    card.set_hexpand(true);
    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    heading.add_css_class("gs-dash-heading");
    let image = crate::overview::icon(symbol, 22);
    image.add_css_class("gs-dash-accent");
    heading.append(&image);
    let label = text(title, "gs-dash-title");
    label.set_hexpand(true);
    heading.append(&label);
    card.append(&heading);
    (card, heading)
}

/// Icon + large value + small detail line (hero cards).
#[derive(Clone)]
pub struct Stat {
    pub widget: gtk::Box,
    pub value: gtk::Label,
    pub detail: gtk::Label,
}
impl Stat {
    pub fn new(symbol: &str) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        widget.add_css_class("gs-dash-stat");
        let image = crate::overview::icon(symbol, 24);
        image.add_css_class("gs-dash-accent");
        image.set_valign(gtk::Align::Start);
        widget.append(&image);
        let values = column(1);
        let value = text("—", "gs-dash-stat-value");
        let detail = text("", "gs-dash-stat-detail");
        detail.set_visible(false);
        values.append(&value);
        values.append(&detail);
        widget.append(&values);
        Self {
            widget,
            value,
            detail,
        }
    }
    pub fn set(&self, value: Option<f64>, digits: usize, unit: &str) {
        self.value.set_text(&number(value, digits, unit));
    }
    pub fn detail(&self, text: &str) {
        self.detail.set_text(text);
        self.detail.set_visible(!text.is_empty());
    }
}

/// Hero header: icon, model, subtitle and a text badge (no vendor logo).
pub fn hero_header(
    symbol: &str,
    model: &str,
    subtitle: &str,
    badge: (&str, &str),
) -> (gtk::Box, gtk::Label, gtk::Label) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    row.add_css_class("gs-dash-hero-heading");
    let image = crate::overview::icon(symbol, 38);
    image.add_css_class("gs-dash-accent");
    row.append(&image);
    let words = column(2);
    words.set_hexpand(true);
    let title = text(model, "gs-dash-hero-title");
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.set_tooltip_text(Some(model));
    let caption = text(subtitle, "gs-dash-hero-subtitle");
    caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
    words.append(&title);
    words.append(&caption);
    row.append(&words);
    let mark = column(0);
    mark.add_css_class("gs-dash-badge");
    mark.set_valign(gtk::Align::Center);
    mark.append(&text(badge.0, "gs-dash-badge-top"));
    mark.append(&text(badge.1, "gs-dash-badge-bottom"));
    row.append(&mark);
    (row, title, caption)
}

/// Processor topology and maximum frequency from procfs/sysfs.
pub fn cpu_topology() -> (Option<usize>, Option<usize>, Option<f64>, bool) {
    let info = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let threads = info.lines().filter(|l| l.starts_with("processor")).count();
    let cores = info
        .lines()
        .find(|l| l.starts_with("cpu cores"))
        .and_then(|l| l.split(':').nth(1))
        .and_then(|v| v.trim().parse::<usize>().ok());
    let max = std::fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(|khz| khz / 1e6);
    let x3d = info.contains("X3D");
    ((threads > 0).then_some(threads), cores, max, x3d)
}

// ---------------------------------------------------------------- profils

/// Home tiles: (name, icon, built-in preset id).
const TILES: [(&str, &str, &str); 4] = [
    ("Silence", "gs-leaf", "preset-silence"),
    ("Équilibré", "gs-scales", "preset-balanced"),
    ("Gaming", "gs-gamepad", "preset-gaming"),
    ("Performance", "gs-rocket", "preset-performance"),
];
fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}
/// Built-in preset for a home tile, derived from what the driver exposes on this GPU.
/// Only non-advanced settings (no clocks or voltage): power limit, workload profile and
/// DPM level. Previous settings are restored by the controller before each profile.
fn preset(id: &str, name: &str, catalog: &Catalog) -> Result<Profile, String> {
    let workload = |wanted: &str| {
        catalog
            .workloads
            .iter()
            .find(|w| w.name.eq_ignore_ascii_case(wanted))
            .map(|w| Operation::Workload { index: w.index })
    };
    // Fraction of the maximum power limit, kept inside the driver range.
    let power = |fraction: f64| -> Vec<Operation> {
        catalog
            .scalars
            .iter()
            .filter_map(|s| match (s.target, s.limits) {
                (ScalarTarget::PowerCap { .. }, Some(l)) => Some(Operation::Scalar {
                    target: s.target,
                    value: ((l.maximum as f64 * fraction).round() as i64).clamp(l.minimum, l.maximum),
                }),
                _ => None,
            })
            .collect()
    };
    let mut operations: Vec<Operation> = Vec::new();
    match id {
        "preset-silence" => {
            operations.extend(workload("POWER_SAVING"));
            operations.extend(power(0.75));
        }
        "preset-balanced" => operations.push(Operation::Performance { mode: "auto".into() }),
        "preset-gaming" => operations.extend(workload("3D_FULL_SCREEN")),
        "preset-performance" => {
            operations.extend(workload("3D_FULL_SCREEN"));
            operations.extend(power(1.0));
        }
        _ => return Err(format!("Préréglage inconnu : {id}")),
    }
    if operations.is_empty() {
        return Err(format!("Profil « {name} » non pris en charge par ce GPU"));
    }
    let request = Request {
        schema_version: 1,
        advanced_confirmed: false,
        identity: catalog.identity.clone(),
        fan_recovery: FanRecovery::Automatic,
        operations,
    };
    check_request(catalog, &request)?;
    Ok(Profile { id: id.into(), name: name.into(), request })
}
/// Apply a home tile: a saved profile of the same name for this GPU wins, otherwise the
/// built-in preset is (re)generated, stored and applied. Never leaves the home page.
fn apply_tile(status: &gtk::Label, gpu: Option<String>, id: &'static str, name: &'static str) {
    if crate::live_settings::benchmark_running() {
        status.set_text("Attendre la fin du benchmark");
        return;
    }
    crate::profiles_page::profile_task(status, move || {
        let pci = gpu.ok_or("Aucun GPU AMDGPU détecté")?;
        let catalog = Catalog::discover(&pci).map_err(|e| e.to_string())?;
        gameshift_profiles::component()?;
        gameshift_profiles::start()?;
        let saved = Config::load().ok().and_then(|c| {
            c.profiles.into_iter().find(|p| {
                p.id != id && same(&p.name, name) && p.request.identity.matches_observation(&catalog.identity)
            })
        });
        let profile = match saved {
            Some(profile) => profile,
            None => preset(id, name, &catalog)?,
        };
        let label = profile.name.clone();
        crate::profiles_page::update(move |config| {
            let active = profile.id.clone();
            if profile.id == id {
                match config.profiles.iter_mut().find(|p| p.id == id) {
                    Some(old) => *old = profile,
                    None => config.profiles.push(profile),
                }
            }
            config.mode = Mode::Manual { profile: active };
            Ok(())
        })?;
        gameshift_profiles::wait_transition()?;
        Ok(format!("✓ Profil « {label} » appliqué"))
    });
}
#[derive(Clone)]
pub struct ProfileCard {
    pub widget: gtk::Box,
    choice: gtk::DropDown,
    names: Rc<RefCell<Vec<Profile>>>,
    status: gtk::Label,
    tiles: Vec<(String, gtk::ToggleButton)>,
    updating: Rc<Cell<bool>>,
    active: Rc<RefCell<String>>,
    gpu: Rc<RefCell<Option<String>>>,
}
fn apply_profile(status: &gtk::Label, profile: Profile) {
    if crate::live_settings::benchmark_running() {
        status.set_text("Attendre la fin du benchmark");
        return;
    }
    crate::profiles_page::profile_task(status, move || {
        gameshift_profiles::component()?;
        gameshift_profiles::start()?;
        let id = profile.id.clone();
        crate::profiles_page::update(move |config| {
            config.mode = Mode::Manual { profile: id };
            Ok(())
        })?;
        gameshift_profiles::wait_transition()?;
        Ok(format!("✓ Profil « {} » appliqué", profile.name))
    });
}
impl ProfileCard {
    pub fn new(stack: &gtk::Stack) -> Self {
        let (widget, heading) = card("Profil actif", "gs-gamepad", "gs-dash-profile");
        let _ = heading;
        let profiles = Config::load().map(|c| c.profiles).unwrap_or_default();
        let names: Vec<String> = profiles.iter().map(|p| p.name.clone()).collect();
        let list = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
        if names.is_empty() {
            list.append("Aucun profil enregistré");
        }
        let choice = gtk::DropDown::new(Some(list), gtk::Expression::NONE);
        choice.set_hexpand(true);
        choice.set_sensitive(!names.is_empty());
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.append(&choice);
        let edit = gtk::Button::new();
        edit.set_child(Some(&crate::overview::icon("gs-pencil", 18)));
        edit.add_css_class("gs-dash-square");
        edit.set_tooltip_text(Some("Modifier le profil dans Profils"));
        let weak = stack.downgrade();
        edit.connect_clicked(move |_| {
            if let Some(stack) = weak.upgrade() {
                stack.set_visible_child_name("profiles");
            }
        });
        row.append(&edit);
        widget.append(&row);
        let status = text("Profil : lecture en cours…", "gs-dash-profile-status");
        widget.append(&status);
        let tiles_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        tiles_box.set_homogeneous(true);
        let mut tiles = Vec::new();
        let names = Rc::new(RefCell::new(profiles));
        let gpu: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let updating = Rc::new(Cell::new(false));
        for (name, symbol, id) in TILES {
            let tile = gtk::ToggleButton::new();
            tile.add_css_class("gs-dash-tile");
            let content = column(6);
            content.set_halign(gtk::Align::Center);
            content.append(&crate::overview::icon(symbol, 26));
            content.append(&gtk::Label::new(Some(name)));
            tile.set_child(Some(&content));
            tile.set_tooltip_text(Some(&format!("Appliquer le profil « {name} »")));
            let status_ref = status.clone();
            let gpu_ref = gpu.clone();
            let updating_ref = updating.clone();
            tile.connect_clicked(move |_| {
                if !updating_ref.get() {
                    apply_tile(&status_ref, gpu_ref.borrow().clone(), id, name);
                }
            });
            tiles_box.append(&tile);
            tiles.push((name.to_owned(), tile));
        }
        widget.append(&tiles_box);
        let card = Self {
            widget,
            choice,
            names,
            status,
            tiles,
            updating,
            active: Rc::new(RefCell::new(String::new())),
            gpu,
        };
        let this = card.clone();
        card.choice.connect_selected_notify(move |choice| {
            if this.updating.get() {
                return;
            }
            let profile = this.names.borrow().get(choice.selected() as usize).cloned();
            if let Some(profile) = profile.filter(|p| !same(&p.name, &this.active.borrow())) {
                apply_profile(&this.status, profile);
            }
        });
        card
    }
    /// Selected AMDGPU (PCI address) targeted by the home tiles.
    pub fn set_gpu(&self, pci: Option<&str>) {
        *self.gpu.borrow_mut() = pci.map(str::to_owned);
    }
    /// Reload saved profiles into the selector (e.g. after a preset was created).
    fn reload(&self) {
        let profiles = Config::load().map(|c| c.profiles).unwrap_or_default();
        let list = gtk::StringList::new(&profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>());
        if profiles.is_empty() {
            list.append("Aucun profil enregistré");
        }
        self.choice.set_sensitive(!profiles.is_empty());
        *self.names.borrow_mut() = profiles;
        self.choice.set_model(Some(&list));
    }
    /// Active profile name as reported by the agent (or its unavailability).
    pub fn set_active(&self, name: &str) {
        if *self.active.borrow() == name && !crate::profiles_page::pending_apply() {
            return;
        }
        *self.active.borrow_mut() = name.to_owned();
        self.updating.set(true);
        if !self.names.borrow().iter().any(|p| same(&p.name, name)) {
            self.reload();
        }
        if let Some(index) = self.names.borrow().iter().position(|p| same(&p.name, name)) {
            self.choice.set_selected(index as u32);
        }
        for (tile, button) in &self.tiles {
            button.set_active(same(tile, name));
        }
        self.updating.set(false);
        if !crate::profiles_page::pending_apply() {
            self.status.set_text(match name {
                "Agent indisponible" => "Agent de profils indisponible",
                "Aucun profil actif" => "Aucun profil actif · pilote automatique",
                _ => "✓ Profil appliqué",
            });
        }
        if name == "Agent indisponible" {
            self.status.add_css_class("gs-dash-warning");
        } else {
            self.status.remove_css_class("gs-dash-warning");
        }
    }
}

// ---------------------------------------------------------------- réglages GPU rapides

const FAN_UNKNOWN: u32 = 0;
const FAN_AUTO: u32 = 1;
const FAN_MANUAL: u32 = 2;
const FAN_CUSTOM: u32 = 3;
/// Lowest fixed fan speed offered on the home page.
const FAN_FLOOR_PERCENT: f64 = 30.;
/// Same temperatures as the driver curve, one speed for every point.
fn fixed_fan_points(curve: &gameshift_control::Curve, percent: i64) -> Vec<Point> {
    let percent = curve
        .pwm_percent
        .map_or(percent, |l| percent.clamp(l.minimum, l.maximum));
    curve
        .points
        .iter()
        .map(|p| Point { temperature: p.temperature, pwm_percent: percent })
        .collect()
}

struct Slider {
    scale: gtk::Scale,
    value: gtk::Label,
    initial: f64,
    factor: f64,
    kind: SliderKind,
}
#[derive(Clone, Copy)]
enum SliderKind {
    /// Fixed fan speed, written as a flat PMFW fan curve.
    Fan,
    Voltage(ScalarTarget),
    GpuClock,
}
#[derive(Clone)]
pub struct QuickGpu {
    pub widget: gtk::Box,
    rows: gtk::Box,
    status: gtk::Label,
    apply: gtk::Button,
    fan_mode: gtk::DropDown,
    fan_speed: gtk::Label,
    /// None until the first reading; then the selected PCI address, if any.
    pci: Rc<RefCell<Option<Option<String>>>>,
    catalog: Rc<RefCell<Option<Catalog>>>,
    sliders: Rc<RefCell<Vec<Slider>>>,
    fan_updating: Rc<Cell<bool>>,
    /// Fan mode last applied or recognised (FAN_* index).
    fan_known: Rc<Cell<u32>>,
    max_clock: Rc<Cell<Option<i64>>>,
}
fn slider_text(kind: SliderKind, value: f64) -> String {
    match kind {
        SliderKind::Fan => format!("{value:.0} %"),
        SliderKind::Voltage(_) => format!("{:+.0} mV", value).replace('-', "−"),
        SliderKind::GpuClock => format!("{} MHz", grouped(value, 0)),
    }
}
impl QuickGpu {
    pub fn new(stack: &gtk::Stack) -> Self {
        let (widget, heading) = card("Réglages GPU rapides", "gs-sliders", "gs-dash-quick");
        let full = gtk::Button::with_label("Accès complet →");
        full.add_css_class("gs-dash-link");
        let weak = stack.downgrade();
        full.connect_clicked(move |_| {
            if let Some(stack) = weak.upgrade() {
                stack.set_visible_child_name("Carte graphique");
                crate::gpu_page::show_controls();
            }
        });
        heading.append(&full);
        let rows = column(6);
        rows.append(&text("Lecture des réglages AMDGPU…", "gs-dash-muted"));
        widget.append(&rows);
        widget.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let fan = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        fan.add_css_class("gs-dash-fan-row");
        let fan_icon = crate::overview::icon("fan-symbolic", 22);
        fan_icon.add_css_class("gs-dash-accent");
        fan.append(&fan_icon);
        let fan_title = text("Courbe ventilateur", "gs-dash-row-title");
        fan.append(&fan_title);
        // amdgpu does not report whether its curve is automatic: start undetermined.
        let fan_mode =
            gtk::DropDown::from_strings(&["Non déterminé", "Automatique", "Manuel", "Courbe personnalisée…"]);
        fan_mode.set_hexpand(true);
        fan_mode.set_tooltip_text(Some("Automatique : le pilote gère la ventilation. Manuel : vitesse fixe réglée avec le curseur « Ventilation ». Courbe personnalisée : éditeur complet. Rien n’est envoyé sans « Appliquer »."));
        fan.append(&fan_mode);
        let fan_speed = text("— tr/min", "gs-dash-row-value");
        fan_speed.set_xalign(1.);
        fan_speed.set_width_chars(14);
        fan.append(&fan_speed);
        widget.append(&fan);
        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let status = text("", "gs-dash-muted");
        status.set_hexpand(true);
        status.set_wrap(true);
        // Bounded natural width: a long message must never widen the card.
        status.set_width_chars(1);
        status.set_max_width_chars(1);
        status.set_lines(2);
        status.set_ellipsize(gtk::pango::EllipsizeMode::End);
        status.connect_label_notify(|status| {
            let text = status.text();
            status.set_tooltip_text((!text.is_empty()).then_some(text.as_str()));
        });
        footer.append(&status);
        let apply = gtk::Button::with_label("Appliquer");
        apply.add_css_class("gs-dash-apply");
        apply.set_sensitive(false);
        footer.append(&apply);
        widget.append(&footer);
        let this = Self {
            widget,
            rows,
            status,
            apply,
            fan_mode,
            fan_speed,
            pci: Rc::new(RefCell::new(None)),
            catalog: Rc::new(RefCell::new(None)),
            sliders: Rc::new(RefCell::new(Vec::new())),
            fan_updating: Rc::new(Cell::new(false)),
            fan_known: Rc::new(Cell::new(FAN_UNKNOWN)),
            max_clock: Rc::new(Cell::new(None)),
        };
        let quick = this.clone();
        this.apply.connect_clicked(move |_| quick.submit());
        let quick = this.clone();
        let weak = stack.downgrade();
        this.fan_mode.connect_selected_notify(move |mode| {
            if quick.fan_updating.get() {
                return;
            }
            if mode.selected() != FAN_MANUAL {
                // Only "Manuel" keeps a pending fixed speed.
                for slider in quick.sliders.borrow().iter() {
                    if matches!(slider.kind, SliderKind::Fan) {
                        slider.scale.set_value(slider.initial);
                    }
                }
            }
            quick.sync_fan_slider();
            if mode.selected() == FAN_CUSTOM {
                // Custom curves are edited with their points in the full editor.
                quick.fan_updating.set(true);
                mode.set_selected(quick.fan_known.get());
                quick.fan_updating.set(false);
                quick.sync_fan_slider();
                if let Some(stack) = weak.upgrade() {
                    stack.set_visible_child_name("Carte graphique");
                    crate::gpu_page::show_controls();
                }
                return;
            }
            quick.refresh_apply();
        });
        this
    }
    /// Highest GPU core clock limit of the selected device, when readable.
    pub fn max_clock(&self) -> Option<i64> {
        self.max_clock.get()
    }
    /// The fixed-speed slider is only usable in "Manuel".
    fn sync_fan_slider(&self) {
        let manual = self.fan_mode.selected() == FAN_MANUAL;
        if let Ok(sliders) = self.sliders.try_borrow() {
            for slider in sliders.iter().filter(|s| matches!(s.kind, SliderKind::Fan)) {
                slider.scale.set_sensitive(manual);
            }
        }
    }
    /// Fan mode chosen but not yet applied (Automatique or Manuel).
    fn fan_pending(&self) -> bool {
        let selected = self.fan_mode.selected();
        [FAN_AUTO, FAN_MANUAL].contains(&selected) && selected != self.fan_known.get()
    }
    fn refresh_apply(&self) {
        let changed = self.sliders.borrow().iter().any(|s| (s.scale.value() - s.initial).abs() >= 0.5);
        let fan = self.fan_pending();
        self.apply.set_sensitive(
            (changed || fan) && self.catalog.borrow().is_some() && !crate::profiles_page::pending_apply(),
        );
    }
    /// Live fan reading from the home collector.
    pub fn update_fan(&self, rpm: Option<f64>, pwm: Option<f64>) {
        let speed = number(rpm, 0, "tr/min");
        self.fan_speed.set_text(&match pwm {
            Some(p) if rpm.is_some() => format!("{speed} ({p:.0} %)"),
            _ => speed,
        });
    }
    /// Selected AMDGPU (PCI address); reads its capabilities once per device.
    pub fn set_gpu(&self, pci: Option<&str>) {
        if self.pci.borrow().as_ref().map(|p| p.as_deref()) == Some(pci) {
            return;
        }
        *self.pci.borrow_mut() = Some(pci.map(str::to_owned));
        *self.catalog.borrow_mut() = None;
        self.sliders.borrow_mut().clear();
        while let Some(child) = self.rows.first_child() {
            self.rows.remove(&child);
        }
        let Some(pci) = pci.map(str::to_owned) else {
            self.rows.append(&text("Aucun GPU AMDGPU détecté", "gs-dash-muted"));
            self.refresh_apply();
            return;
        };
        self.rows.append(&text("Lecture des réglages AMDGPU…", "gs-dash-muted"));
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
    fn build(&self, result: Result<Catalog, String>) {
        while let Some(child) = self.rows.first_child() {
            self.rows.remove(&child);
        }
        let catalog = match result {
            Ok(catalog) => catalog,
            Err(error) => {
                let message = text(&format!("Réglages indisponibles : {error}"), "gs-dash-muted");
                message.set_wrap(true);
                self.rows.append(&message);
                return;
            }
        };
        let mut entries: Vec<(&str, SliderKind, f64, f64, f64, f64)> = Vec::new();
        // Fan first: the power limit stays in the full editor.
        let fan_curve = catalog.curve.as_ref().and_then(|curve| {
            let limits = curve.pwm_percent?;
            let points = &curve.points;
            (!points.is_empty()).then(|| {
                let mean = points.iter().map(|p| p.pwm_percent as f64).sum::<f64>() / points.len() as f64;
                let flat = points.windows(2).all(|w| w[0].pwm_percent == w[1].pwm_percent);
                (limits, mean.round(), flat)
            })
        });
        if let Some((limits, current, _)) = fan_curve {
            let minimum = (limits.minimum as f64).max(FAN_FLOOR_PERCENT);
            entries.push((
                "Ventilation (fixe)",
                SliderKind::Fan,
                minimum,
                limits.maximum as f64,
                current.clamp(minimum, limits.maximum as f64),
                1.,
            ));
        }
        for scalar in &catalog.scalars {
            let Some(limits) = scalar.limits else { continue };
            match scalar.target {
                ScalarTarget::VoltageOffset {} => entries.push((
                    "Tension (offset)",
                    SliderKind::Voltage(scalar.target),
                    limits.minimum as f64,
                    limits.maximum as f64,
                    scalar.current as f64,
                    1.,
                )),
                _ => {}
            }
        }
        if let Some(clock) = catalog.clocks.iter().find(|c| c.domain == ClockDomain::Gpu) {
            if let (Some(limits), Some(current)) = (clock.limits, clock.maximum) {
                self.max_clock.set(Some(current));
                entries.insert(
                    1.min(entries.len()),
                    (
                        "Fréquence GPU (max)",
                        SliderKind::GpuClock,
                        limits.minimum as f64,
                        limits.maximum as f64,
                        current as f64,
                        1.,
                    ),
                );
            }
        }
        if entries.is_empty() {
            let message = text(
                "Aucun réglage de ventilation, fréquence ou tension exposé par le pilote.",
                "gs-dash-muted",
            );
            message.set_wrap(true);
            self.rows.append(&message);
        }
        let mut sliders = Vec::new();
        for (title, kind, minimum, maximum, current, factor) in entries {
            if !(maximum > minimum) {
                continue;
            }
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
            row.add_css_class("gs-dash-slider-row");
            let name = text(title, "gs-dash-row-title");
            name.set_width_chars(19);
            row.append(&name);
            let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, minimum, maximum, 1.);
            scale.set_value(current);
            scale.set_hexpand(true);
            scale.set_draw_value(false);
            row.append(&scale);
            let value = text(&slider_text(kind, current), "gs-dash-row-value");
            value.set_xalign(1.);
            value.set_width_chars(10);
            if matches!(kind, SliderKind::Fan) {
                if fan_curve.is_some_and(|(_, _, flat)| !flat) {
                    value.set_text("Courbe");
                }
                row.set_tooltip_text(Some(&format!(
                    "Vitesse fixe du ventilateur, appliquée avec « Appliquer » sous forme de courbe plate. \
                     Plancher {FAN_FLOOR_PERCENT:.0} % ; le firmware garde ses protections thermiques. \
                     Choisir « Manuel » sur la ligne ventilateur pour l’activer ; « Automatique » rend la main au pilote."
                )));
            }
            row.append(&value);
            let label = value.clone();
            let this = self.clone();
            scale.connect_value_changed(move |scale| {
                label.set_text(&slider_text(kind, scale.value()));
                this.refresh_apply();
            });
            self.rows.append(&row);
            sliders.push(Slider {
                scale,
                value,
                initial: current,
                factor,
                kind,
            });
        }
        *self.sliders.borrow_mut() = sliders;
        // amdgpu does not say whether its curve is automatic; a flat curve
        // can only come from a fixed speed, so it is shown as "Manuel".
        let known = if fan_curve.is_some_and(|(_, _, flat)| flat) { FAN_MANUAL } else { FAN_UNKNOWN };
        self.fan_known.set(known);
        self.fan_updating.set(true);
        self.fan_mode.set_selected(known);
        self.fan_updating.set(false);
        self.sync_fan_slider();
        *self.catalog.borrow_mut() = Some(catalog);
        self.status.set_text("Les réglages ne sont envoyés qu’avec « Appliquer ».");
        self.refresh_apply();
    }
    fn submit(&self) {
        if crate::live_settings::benchmark_running() {
            self.status.set_text("Attendre la fin du benchmark avant de modifier le GPU.");
            return;
        }
        let Some(catalog) = self.catalog.borrow().clone() else {
            return;
        };
        let mut operations = Vec::new();
        let mut clock = None;
        let mut fan = None;
        let manual = self.fan_mode.selected() == FAN_MANUAL;
        for slider in self.sliders.borrow().iter() {
            // Choosing "Manuel" applies the displayed speed even if unmoved.
            let fan_switch = manual && self.fan_pending() && matches!(slider.kind, SliderKind::Fan);
            if (slider.scale.value() - slider.initial).abs() < 0.5 && !fan_switch {
                continue;
            }
            let value = (slider.scale.value() * slider.factor).round() as i64;
            match slider.kind {
                SliderKind::Voltage(target) => {
                    operations.push(Operation::Scalar { target, value })
                }
                SliderKind::GpuClock => clock = Some(value),
                SliderKind::Fan if manual => fan = Some(value),
                SliderKind::Fan => {}
            }
        }
        if let (Some(percent), Some(curve)) = (fan, catalog.curve.as_ref()) {
            operations.push(Operation::FanCurve {
                points: fixed_fan_points(curve, percent),
            });
        }
        if let Some(maximum) = clock {
            operations.push(Operation::Clocks {
                domain: ClockDomain::Gpu,
                minimum: None,
                maximum: Some(maximum),
            });
        }
        if self.fan_mode.selected() == FAN_AUTO && self.fan_pending() {
            operations.push(Operation::FanAutomatic {});
        }
        if operations.is_empty() {
            self.status.set_text("Aucune modification à appliquer.");
            return;
        }
        let pci = catalog.identity.pci.clone();
        let id = format!("manual-{}", pci.replace([':', '.'], "_"));
        let status = self.status.clone();
        let touched: Vec<Operation> = operations.clone();
        // Merge into the existing manual profile so other settings (fan curve,
        // memory clock…) recorded by the full editor are kept.
        let existing = Config::load()
            .ok()
            .and_then(|c| c.profiles.into_iter().find(|p| p.id == id));
        let mut merged: Vec<Operation> = existing
            .as_ref()
            .map(|p| p.request.operations.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|old| {
                !touched.iter().any(|new| match (old, new) {
                    (Operation::Scalar { target: a, .. }, Operation::Scalar { target: b, .. }) => a == b,
                    (Operation::Clocks { domain: a, .. }, Operation::Clocks { domain: b, .. }) => a == b,
                    (
                        Operation::FanCurve { .. } | Operation::FanAutomatic {},
                        Operation::FanAutomatic {} | Operation::FanCurve { .. },
                    ) => true,
                    _ => false,
                })
            })
            .collect();
        merged.extend(touched);
        let request = Request {
            schema_version: 1,
            advanced_confirmed: existing.as_ref().is_some_and(|p| p.request.advanced_confirmed),
            identity: catalog.identity.clone(),
            fan_recovery: FanRecovery::Automatic,
            operations: merged,
        };
        if let Err(error) = check_request(&catalog, &request) {
            status.set_text(&format!("{error} · utiliser « Accès complet » si une confirmation avancée est requise."));
            return;
        }
        let profile = Profile {
            id: id.clone(),
            name: existing.map(|p| p.name).unwrap_or_else(|| "Réglages rapides".into()),
            request,
        };
        if [FAN_AUTO, FAN_MANUAL].contains(&self.fan_mode.selected()) {
            self.fan_known.set(self.fan_mode.selected());
        }
        for slider in self.sliders.borrow_mut().iter_mut() {
            slider.initial = slider.scale.value();
            slider.value.set_text(&slider_text(slider.kind, slider.initial));
        }
        self.apply.set_sensitive(false);
        crate::profiles_page::profile_task(&status, move || {
            gameshift_profiles::component()?;
            gameshift_profiles::start()?;
            crate::profiles_page::update(move |config| {
                if let Some(old) = config.profiles.iter_mut().find(|p| p.id == profile.id) {
                    *old = profile;
                } else {
                    config.profiles.push(profile);
                }
                config.mode = Mode::Manual { profile: id };
                Ok(())
            })?;
            gameshift_profiles::wait_transition()?;
            Ok("✓ Réglages appliqués et relus par le contrôleur · mode manuel".into())
        });
    }
}

// ---------------------------------------------------------------- températures

#[derive(Clone)]
pub struct TemperatureChart {
    pub widget: gtk::DrawingArea,
    points: Rc<RefCell<VecDeque<(Option<f64>, Option<f64>)>>>,
}
const TEMPERATURE_POINTS: usize = 60;
impl TemperatureChart {
    pub fn new() -> Self {
        let points: Rc<RefCell<VecDeque<(Option<f64>, Option<f64>)>>> =
            Rc::new(RefCell::new(VecDeque::with_capacity(TEMPERATURE_POINTS)));
        let data = points.clone();
        let widget = gtk::DrawingArea::new();
        widget.set_hexpand(true);
        widget.set_content_height(110);
        widget.set_tooltip_text(Some("Températures CPU (max.) et GPU (edge) · 60 derniers relevés · échelle 20–100 °C"));
        widget.set_draw_func(move |_, c, w, h| {
            let left = 46.;
            let top = 8.;
            let width = (w as f64 - left - 6.).max(1.);
            let height = (h as f64 - top - 8.).max(1.);
            let y = |t: f64| top + height * (1. - ((t - 20.) / 80.).clamp(0., 1.));
            c.select_font_face("Inter", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Normal);
            c.set_font_size(11.);
            c.set_line_width(1.);
            for t in [100., 80., 60., 40., 20.] {
                c.set_source_rgba(0.6, 0.66, 0.72, 0.16);
                c.move_to(left, y(t));
                c.line_to(left + width, y(t));
                let _ = c.stroke();
                c.set_source_rgb(0.86, 0.89, 0.92);
                c.move_to(0., y(t) + 4.);
                let _ = c.show_text(&format!("{t:.0} °C"));
            }
            let data = data.borrow();
            let step = width / (TEMPERATURE_POINTS - 1) as f64;
            let offset = TEMPERATURE_POINTS.saturating_sub(data.len()) as f64 * step;
            for (series, rgb) in [(0, (0.06, 0.86, 0.84)), (1, (1., 0.45, 0.1))] {
                c.set_source_rgb(rgb.0, rgb.1, rgb.2);
                c.set_line_width(2.);
                let mut drawing = false;
                for (i, point) in data.iter().enumerate() {
                    let value = if series == 0 { point.0 } else { point.1 };
                    let x = left + offset + i as f64 * step;
                    match value {
                        Some(v) if drawing => c.line_to(x, y(v)),
                        Some(v) => {
                            c.move_to(x, y(v));
                            drawing = true;
                        }
                        None => {
                            let _ = c.stroke();
                            drawing = false;
                        }
                    }
                }
                let _ = c.stroke();
                for (i, point) in data.iter().enumerate().step_by(12) {
                    let value = if series == 0 { point.0 } else { point.1 };
                    if let Some(v) = value {
                        c.arc(left + offset + i as f64 * step, y(v), 2.6, 0., std::f64::consts::TAU);
                        let _ = c.fill();
                    }
                }
                if let Some(v) = data.back().and_then(|p| if series == 0 { p.0 } else { p.1 }) {
                    c.arc(left + width, y(v), 3.4, 0., std::f64::consts::TAU);
                    let _ = c.fill();
                }
            }
        });
        Self { widget, points }
    }
    pub fn push(&self, cpu: Option<f64>, gpu: Option<f64>) {
        let mut points = self.points.borrow_mut();
        if points.len() == TEMPERATURE_POINTS {
            points.pop_front();
        }
        points.push_back((cpu, gpu));
        drop(points);
        self.widget.queue_draw();
    }
    pub fn clear(&self) {
        self.points.borrow_mut().clear();
        self.widget.queue_draw();
    }
}

// ---------------------------------------------------------------- Aurelia

fn chip_art() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(210);
    area.set_content_height(130);
    area.add_css_class("gs-dash-art");
    area.set_draw_func(|_, c, w, h| {
        let (w, h) = (w as f64, h as f64);
        let ground = gtk::cairo::LinearGradient::new(0., 0., w, h);
        ground.add_color_stop_rgb(0., 0.05, 0.1, 0.16);
        ground.add_color_stop_rgb(1., 0.02, 0.05, 0.09);
        let _ = c.set_source(&ground);
        c.rectangle(0., 0., w, h);
        let _ = c.fill();
        let glow = gtk::cairo::RadialGradient::new(w / 2., h * 0.58, 0., w / 2., h * 0.58, w * 0.55);
        glow.add_color_stop_rgba(0., 1., 0.45, 0.05, 0.55);
        glow.add_color_stop_rgba(0.5, 0.9, 0.3, 0.02, 0.15);
        glow.add_color_stop_rgba(1., 0., 0., 0., 0.);
        let _ = c.set_source(&glow);
        c.rectangle(0., 0., w, h);
        let _ = c.fill();
        // circuit traces
        c.set_line_width(1.);
        for i in 0..9 {
            let x = w * (0.08 + i as f64 * 0.105);
            c.set_source_rgba(0.2, 0.75, 0.85, 0.22);
            c.move_to(x, h);
            c.line_to(x, h * 0.78);
            c.line_to(x + 10., h * 0.7);
            let _ = c.stroke();
        }
        // chip (isometric)
        let (cx, cy, s) = (w / 2., h * 0.5, w.min(h * 1.6) * 0.3);
        let top = [(cx, cy - s * 0.45), (cx + s, cy), (cx, cy + s * 0.45), (cx - s, cy)];
        c.move_to(top[3].0, top[3].1);
        c.line_to(top[2].0, top[2].1);
        c.line_to(top[2].0, top[2].1 + 12.);
        c.line_to(top[3].0, top[3].1 + 12.);
        c.close_path();
        c.set_source_rgb(0.85, 0.36, 0.05);
        let _ = c.fill();
        c.move_to(top[2].0, top[2].1);
        c.line_to(top[1].0, top[1].1);
        c.line_to(top[1].0, top[1].1 + 12.);
        c.line_to(top[2].0, top[2].1 + 12.);
        c.close_path();
        c.set_source_rgb(0.6, 0.22, 0.03);
        let _ = c.fill();
        c.move_to(top[0].0, top[0].1);
        for p in &top[1..] {
            c.line_to(p.0, p.1);
        }
        c.close_path();
        let face = gtk::cairo::LinearGradient::new(cx - s, cy, cx + s, cy);
        face.add_color_stop_rgb(0., 0.13, 0.16, 0.2);
        face.add_color_stop_rgb(1., 0.22, 0.25, 0.3);
        let _ = c.set_source(&face);
        let _ = c.fill_preserve();
        c.set_source_rgb(1., 0.6, 0.15);
        c.set_line_width(1.6);
        let _ = c.stroke();
        c.select_font_face("Inter", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
        c.set_font_size(14.);
        let label = "Aurelia";
        let tw = c.text_extents(label).map(|e| e.width()).unwrap_or(0.);
        c.set_source_rgb(0.95, 0.96, 0.98);
        c.move_to(cx - tw / 2., cy + 5.);
        let _ = c.show_text(label);
    });
    area
}
pub fn aurelia_card(stack: &gtk::Stack) -> gtk::Box {
    let (widget, _) = card("Aurelia – Benchmarks & Tests", "gs-aurelia", "gs-dash-aurelia");
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    body.append(&chip_art());
    let words = column(8);
    words.set_hexpand(true);
    words.append(&text("Évaluer votre machine", "gs-dash-row-heading"));
    let about = text(
        "CPU, cache, mémoire, GPU Vulkan, stockage et charge combinée.",
        "gs-dash-muted",
    );
    about.set_wrap(true);
    words.append(&about);
    let launch = gtk::Button::new();
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    content.set_halign(gtk::Align::Center);
    content.append(&crate::overview::icon("gs-play", 18));
    content.append(&gtk::Label::new(Some("Lancer un benchmark")));
    launch.set_child(Some(&content));
    launch.add_css_class("gs-dash-primary");
    let weak = stack.downgrade();
    launch.connect_clicked(move |_| {
        if let Some(stack) = weak.upgrade() {
            stack.set_visible_child_name("laboratory");
        }
    });
    words.append(&launch);
    words.append(&aurelia_score());
    body.append(&words);
    widget.append(&body);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    actions.set_homogeneous(true);
    for (title, symbol, target) in [
        ("Derniers résultats", "gs-list", "history"),
        ("Comparaison", "gs-compare", "comparison"),
    ] {
        let button = gtk::Button::new();
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        content.set_halign(gtk::Align::Center);
        content.append(&crate::overview::icon(symbol, 18));
        content.append(&gtk::Label::new(Some(title)));
        button.set_child(Some(&content));
        button.add_css_class("gs-dash-secondary");
        let weak = stack.downgrade();
        button.connect_clicked(move |_| {
            if let Some(stack) = weak.upgrade() {
                stack.set_visible_child_name("laboratory");
                if let Some(page) = stack.child_by_name("laboratory") {
                    crate::benchmark::navigate(&page, target);
                }
            }
        });
        actions.append(&button);
    }
    widget.append(&actions);
    widget
}

/// Latest recorded system session and the one before it (for the variation).
fn latest_sessions() -> Option<(
    gameshift_system_bench::session::Session,
    Option<gameshift_system_bench::session::Session>,
)> {
    use gameshift_system_bench::store;
    let root = store::root();
    let mut entries = store::list(&root).ok()?;
    entries.retain(|e| e.protocol.starts_with("aurelia-system"));
    entries.sort_by_key(|e| std::cmp::Reverse(e.completed_unix_seconds));
    let latest = store::load(&root, &entries.first()?.id).ok()?;
    let previous = entries.get(1).and_then(|e| store::load(&root, &e.id).ok());
    Some((latest, previous))
}
fn date(seconds: u64) -> String {
    glib::DateTime::from_unix_local(seconds as i64)
        .ok()
        .and_then(|d| d.format("%d/%m/%Y à %H:%M").ok())
        .map(|d| d.to_string())
        .unwrap_or_else(|| "Date non enregistrée".into())
}
/// One-line Aurelia summary for the Aurelia card: global score, date and variation.
fn aurelia_score() -> gtk::Label {
    let sessions = latest_sessions();
    let result = sessions
        .as_ref()
        .map(|(latest, previous)| crate::aurelia_results::system(latest, previous.as_ref(), false));
    let global = result.as_ref().and_then(|r| r.abp.global);
    let line = match (global, &sessions) {
        (Some(value), Some((latest, _))) => {
            let mut line = format!("Dernier score : {} pts · {}", grouped(value, 0), date(latest.completed_unix_seconds));
            if let Some((a, b)) = result.as_ref().and_then(|r| r.previous_abp.get("global").copied()) {
                line.push_str(&format!(" · {} {:+.1} %", if b >= a { "↑" } else { "↓" }, 100. * (b / a - 1.)).replace('.', ","));
            }
            line
        }
        _ => "Aucun score global enregistré".into(),
    };
    let label = text(&line, "gs-dash-score-line");
    label.set_wrap(true);
    label.set_tooltip_text(Some(&if global.is_some() {
        abp::method()
    } else {
        "Score global : CPU, GPU, mémoire et stockage requis (protocole système v3).".into()
    }));
    label
}

// ---------------------------------------------------------------- bandeau inférieur

#[derive(Clone)]
pub struct Meter {
    pub widget: gtk::Box,
    value: gtk::Label,
    bar: gtk::ProgressBar,
}
impl Meter {
    pub fn new(title: &str, symbol: &str) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        widget.add_css_class("gs-dash-meter");
        widget.set_hexpand(true);
        let image = crate::overview::icon(symbol, 30);
        image.add_css_class("gs-dash-accent");
        image.set_valign(gtk::Align::Start);
        widget.append(&image);
        let words = column(6);
        words.set_hexpand(true);
        words.append(&text(title, "gs-dash-row-heading"));
        let value = text("—", "gs-dash-meter-value");
        value.set_ellipsize(gtk::pango::EllipsizeMode::End);
        words.append(&value);
        let bar = gtk::ProgressBar::new();
        bar.add_css_class("gs-dash-meter-bar");
        words.append(&bar);
        widget.append(&words);
        Self { widget, value, bar }
    }
    /// `used` and `total` in bytes; `free` shows free space instead of usage.
    pub fn set(&self, used: Option<f64>, total: Option<f64>, free: bool) {
        match (used, total) {
            (Some(used), Some(total)) if total > 0. && used >= 0. && used <= total => {
                // Storage in decimal units (as sold), memory in binary units.
                let unit = |v: f64| match (free, total >= 1e12) {
                    (true, true) => format!("{} To", grouped(v / 1e12, 1)),
                    (true, false) => format!("{} Go", grouped(v / 1e9, 1)),
                    (false, _) => format!("{} Gio", grouped(v / 1073741824., 1)),
                };
                let share = used / total;
                self.value.set_text(&if free {
                    format!(
                        "{} libres / {} ({:.0} %)",
                        unit(total - used),
                        unit(total),
                        100. * share
                    )
                } else {
                    format!(
                        "{} / {} ({:.0} %)",
                        unit(used).trim_end_matches(" Gio"),
                        unit(total),
                        100. * share
                    )
                });
                self.bar.set_fraction(share);
            }
            _ => {
                self.value.set_text("—");
                self.bar.set_fraction(0.);
            }
        }
    }
}
/// (used, total) bytes of the filesystem holding the user's home.
pub fn home_filesystem() -> Option<(f64, f64)> {
    let path = std::env::var_os("HOME")?;
    let path = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str())).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: valid NUL-terminated path and a writable statvfs buffer.
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let block = stat.f_frsize as f64;
    let total = stat.f_blocks as f64 * block;
    let free = stat.f_bavail as f64 * block;
    (total > 0.).then_some((total - free, total))
}

// ---------------------------------------------------------------- grille adaptative

/// (column, row, span) for a given available width.
pub type Placement = fn(i32) -> Vec<(i32, i32, i32)>;
/// Re-attaches children only when the placement changes (no relayout per frame).
/// Starts stacked so the window never inherits a wide minimum size.
pub fn responsive_grid(children: Vec<gtk::Widget>, placement: Placement) -> gtk::Grid {
    let grid = gtk::Grid::new();
    grid.set_column_homogeneous(false);
    grid.set_column_spacing(16);
    grid.set_row_spacing(16);
    grid.set_hexpand(true);
    for child in &children {
        child.set_hexpand(true);
    }
    let initial = placement(0);
    for (child, (x, y, span)) in children.iter().zip(&initial) {
        grid.attach(child, *x, *y, *span, 1);
    }
    let previous = RefCell::new(initial);
    grid.add_tick_callback(move |grid, _| {
        let available = grid
            .root()
            .and_then(|root| root.downcast::<gtk::Window>().ok())
            .and_then(|window| {
                grid.compute_bounds(&window)
                    .map(|bounds| window.width() - bounds.x().round() as i32 - 18)
            })
            .unwrap_or_else(|| grid.width());
        let next = placement(available);
        if grid.width() > 0 && next != *previous.borrow() {
            for child in &children {
                grid.remove(child);
            }
            for (child, (x, y, span)) in children.iter().zip(&next) {
                grid.attach(child, *x, *y, *span, 1);
            }
            *previous.borrow_mut() = next;
        }
        glib::ControlFlow::Continue
    });
    grid
}
fn three(width: i32, wide: i32) -> Vec<(i32, i32, i32)> {
    if width >= wide {
        vec![(0, 0, 1), (1, 0, 1), (2, 0, 1)]
    } else if width >= 1000 {
        vec![(0, 0, 1), (1, 0, 1), (0, 1, 2)]
    } else {
        vec![(0, 0, 1), (0, 1, 1), (0, 2, 1)]
    }
}
pub fn hardware_layout(width: i32) -> Vec<(i32, i32, i32)> {
    three(width, 1450)
}
pub fn charts_layout(width: i32) -> Vec<(i32, i32, i32)> {
    three(width, 1100)
}
pub fn lower_layout(width: i32) -> Vec<(i32, i32, i32)> {
    three(width, 1400)
}
pub fn strip_layout(width: i32) -> Vec<(i32, i32, i32)> {
    if width >= 1400 {
        vec![(0, 0, 1), (1, 0, 1), (2, 0, 1), (3, 0, 1)]
    } else if width >= 760 {
        vec![(0, 0, 1), (1, 0, 1), (0, 1, 1), (1, 1, 1)]
    } else {
        vec![(0, 0, 1), (0, 1, 1), (0, 2, 1), (0, 3, 1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gameshift_control::{Curve, Limits};
    #[test]
    fn fixed_fan_speed_is_a_flat_curve_accepted_by_the_driver_rules() {
        let curve = Curve {
            points: [(40, 20), (50, 35), (60, 50), (70, 70), (85, 100)]
                .into_iter()
                .map(|(temperature, pwm_percent)| Point { temperature, pwm_percent })
                .collect(),
            temperature: Some(Limits { minimum: 25, maximum: 100 }),
            pwm_percent: Some(Limits { minimum: 15, maximum: 100 }),
        };
        let points = fixed_fan_points(&curve, 45);
        assert_eq!(points.len(), 5);
        assert!(points.iter().all(|p| p.pwm_percent == 45));
        assert_eq!(points[4].temperature, 85);
        curve.validate(&points).unwrap();
        assert!(fixed_fan_points(&curve, 140).iter().all(|p| p.pwm_percent == 100));
    }
    #[test]
    fn home_tiles_have_valid_built_in_presets_within_driver_limits() {
        use gameshift_control::{Identity, Scalar, Workload};
        let catalog = Catalog {
            identity: Identity {
                pci: "0000:05:00.0".into(),
                vendor: "0x1002".into(),
                device: "0x73df".into(),
                revision: "0xc1".into(),
                subsystem_vendor: "0x1002".into(),
                subsystem_device: "0x0001".into(),
                unique_id: None,
            },
            scalars: vec![Scalar {
                target: ScalarTarget::PowerCap { channel: 1 },
                label: "Puissance".into(),
                unit: "µW".into(),
                source: "hwmon/power1_cap".into(),
                current: 186_000_000,
                limits: Some(Limits { minimum: 0, maximum: 186_000_000 }),
            }],
            curve: None,
            performance: Some("auto".into()),
            workloads: ["BOOTUP_DEFAULT", "3D_FULL_SCREEN", "POWER_SAVING", "VIDEO", "VR", "COMPUTE", "CUSTOM"]
                .iter()
                .enumerate()
                .map(|(i, n)| Workload { index: i as u32, name: (*n).into(), active: i == 0 })
                .collect(),
            clocks: vec![],
            unavailable: vec![],
        };
        for (name, _, id) in TILES {
            let profile = preset(id, name, &catalog).unwrap();
            assert_eq!((profile.id.as_str(), profile.name.as_str()), (id, name));
            assert!(!profile.request.advanced_confirmed);
            Config { profiles: vec![profile], ..Config::default() }.validate().unwrap();
        }
        let silence = preset("preset-silence", "Silence", &catalog).unwrap().request.operations;
        assert!(matches!(silence[0], Operation::Workload { index: 2 }));
        assert!(matches!(silence[1], Operation::Scalar { value: 139_500_000, .. }));
        let performance = preset("preset-performance", "Performance", &catalog).unwrap().request.operations;
        assert!(matches!(performance[1], Operation::Scalar { value: 186_000_000, .. }));
        let bare = Catalog { workloads: vec![], scalars: vec![], ..catalog };
        assert!(preset("preset-gaming", "Gaming", &bare).is_err());
    }
    #[test]
    fn a_long_apply_message_never_widens_the_quick_settings_card() {
        if gtk::init().is_err() {
            return; // no display: covered by the visual captures
        }
        let quick = QuickGpu::new(&gtk::Stack::new());
        let width = || quick.widget.measure(gtk::Orientation::Horizontal, -1).1;
        let before = width();
        quick.status.set_text(&"✓ Réglages appliqués et relus par le contrôleur · mode manuel ".repeat(6));
        assert_eq!(width(), before);
        assert!(quick.status.tooltip_text().is_some());
    }
}
