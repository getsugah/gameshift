//! Profile management; IPC and filesystem operations run outside the GTK thread.
use adw::prelude::*;
use gameshift_profiles::{self as profiles, Config, Matcher, Mode, Profile, Rule};
use gtk::{gio, glib};
use serde_json::json;
use std::{cell::RefCell, rc::Rc, sync::mpsc, time::Duration};
thread_local! {static TRAY_ON_CLOSE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub fn keep_tray_on_close() -> bool {
    TRAY_ON_CLOSE.with(|v| v.get())
}
pub fn session_open() {
    std::thread::spawn(|| {
        let launcher = std::env::var_os("APPIMAGE")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::current_exe().ok())
            .map(|p| p.to_string_lossy().into_owned());
        if profiles::component().is_ok() {
            let _ = profiles::start();
        }
        let _ = update(move |config| {
            config.preferences.gui_launcher = launcher;
            Ok(())
        });
        let _ = profiles::call(json!({"command":"tray","visible":true}));
    });
}
fn label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::Word);
    l.set_xalign(0.);
    l
}
thread_local! {static PENDING_APPLY:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
pub fn pending_apply() -> bool {
    PENDING_APPLY.with(|v| v.get() > 0)
}
pub fn task(status: &gtk::Label, work: impl FnOnce() -> Result<String, String> + Send + 'static) {
    run_task(status, work, false);
}
pub fn profile_task(
    status: &gtk::Label,
    work: impl FnOnce() -> Result<String, String> + Send + 'static,
) {
    run_task(status, work, true);
}
fn run_task(
    status: &gtk::Label,
    work: impl FnOnce() -> Result<String, String> + Send + 'static,
    pending: bool,
) {
    if pending {
        PENDING_APPLY.with(|v| v.set(v.get() + 1));
    }
    status.set_text("Traitement en cours…");
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    let weak = status.downgrade();
    glib::timeout_add_local(Duration::from_millis(100), move || {
        let Some(status) = weak.upgrade() else {
            if pending {
                PENDING_APPLY.with(|v| v.set(v.get().saturating_sub(1)));
            }
            return glib::ControlFlow::Break;
        };
        let response = rx.try_recv();
        if pending && !matches!(response, Err(mpsc::TryRecvError::Empty)) {
            PENDING_APPLY.with(|v| v.set(v.get().saturating_sub(1)));
        }
        match response {
            Ok(Ok(text)) => {
                status.set_text(&text);
                glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                status.set_text(&error);
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                status.set_text("Traitement interrompu");
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        }
    });
}
static CONFIG_UPDATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub fn update(edit: impl FnOnce(&mut Config) -> Result<(), String>) -> Result<(), String> {
    let _guard = CONFIG_UPDATE.lock().map_err(|e| e.to_string())?;
    match profiles::call(json!({"command":"get"})) {
        Ok(state) => {
            let mut config: Config =
                serde_json::from_value(state["config"].clone()).map_err(|e| e.to_string())?;
            edit(&mut config)?;
            config.validate()?;
            profiles::call(
                json!({"command":"configure","config":config,"revision":state["revision"]}),
            )?;
            Ok(())
        }
        Err(error) => {
            if profiles::runtime().is_ok_and(|r| r.join("profiles.sock").exists()) {
                return Err(error);
            }
            let mut config = Config::load()?;
            edit(&mut config)?;
            config.save()
        }
    }
}
/// Package installs only ever need the account enrolled; AppImage installs may need an update.
fn install_label(component: bool, current: bool) -> &'static str {
    if current {
        "Contrôles GPU activés"
    } else if profiles::packaged() || !component || !profiles::enrolled() && profiles::component().is_ok_and(|c| profiles::current_component_version(&c)) {
        "Activer les contrôles GPU"
    } else {
        "Mettre à jour les contrôles GPU"
    }
}
pub fn activation() -> gtk::Box {
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let state = label("Contrôles GPU : vérification à la demande");
    let buttons = gtk::FlowBox::new();
    buttons.set_selection_mode(gtk::SelectionMode::None);
    buttons.set_max_children_per_line(3);
    let component = profiles::component().ok();
    let current = profiles::controls_ready();
    let install = gtk::Button::with_label(install_label(component.is_some(), current));
    let nix = std::path::Path::new("/etc/NIXOS").exists();
    if nix {
        state.set_text("Nix : surveillance et benchmarks sans helper ; les composants privilégiés demandent une installation déclarative, non fournie dans cette alpha.");
    }
    install.set_sensitive(!current && !nix);
    install.set_visible(!current && !nix);
    if let Some(version) = component {
        state.set_text(&format!(
            "Contrôleur installé · version {} · profils persistants disponibles",
            version["version"].as_str().unwrap_or("inconnue")
        ));
    }
    install.add_css_class("suggested-action");
    let start = gtk::Button::with_label("Démarrer l’agent");
    let uninstall = gtk::Button::with_label("Désinstaller les contrôles");
    for button in [&start, &uninstall] {
        buttons.insert(button, -1);
    }
    box_.append(&install);
    install.connect_clicked({let state=state.clone();let install=install.clone();move |_|{install.set_sensitive(false);let install=install.clone();let (tx,rx)=mpsc::sync_channel(1);state.set_text("Autorisation Polkit pour activer les composants…");std::thread::spawn(move||{let _=tx.send(profiles::activate());});let state=state.clone();glib::timeout_add_local(Duration::from_millis(100),move||match rx.try_recv(){Ok(result)=>{install.set_sensitive(result.is_err());if result.is_ok(){install.set_label("Contrôles GPU activés");install.set_visible(false);}state.set_text(&result.map(|_|"Contrôles activés ; agent démarré. Aucune autorisation supplémentaire lors des changements de profils.".into()).unwrap_or_else(|e|e));glib::ControlFlow::Break},Err(mpsc::TryRecvError::Empty)=>glib::ControlFlow::Continue,Err(_)=>{install.set_sensitive(true);state.set_text("Activation interrompue");glib::ControlFlow::Break}});}});
    start.connect_clicked({
        let state = state.clone();
        move |_| {
            task(&state, || {
                profiles::start()?;
                Ok("Agent utilisateur démarré".into())
            })
        }
    });
    uninstall.connect_clicked({let state=state.clone();move|button|{let dialog=gtk::AlertDialog::builder().message("Désinstaller les contrôles GPU ?").detail("Les réglages seront restaurés et les composants système retirés. Vos profils personnels seront conservés.").buttons(["Annuler","Désinstaller"]).cancel_button(0).default_button(0).build();let parent=button.root().and_then(|w|w.downcast::<gtk::Window>().ok());let state=state.clone();dialog.choose(parent.as_ref(),None::<&gio::Cancellable>,move|answer|if answer==Ok(1){task(&state,||{profiles::deactivate()?;Ok("Composants désinstallés. Profils personnels conservés.".into())});});}});
    box_.append(&state);
    // Update sibling activation panels after install/update/uninstall without repeated version probes.
    use std::os::unix::fs::MetadataExt;
    let fingerprint = || {
        std::fs::symlink_metadata("/usr/libexec/gameshift-control")
            .ok()
            .map(|m| (m.ino(), m.mtime(), m.mtime_nsec()))
    };
    let mut last = fingerprint();
    let weak = box_.downgrade();
    let install = install.clone();
    glib::timeout_add_local(Duration::from_secs(1), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let now = fingerprint();
        if now != last && !nix {
            last = now;
            let component = profiles::component().ok();
            let current = profiles::controls_ready();
            install.set_sensitive(!current);
            install.set_visible(!current);
            install.set_label(install_label(component.is_some(), current));
        }
        glib::ControlFlow::Continue
    });
    let maintenance = gtk::Expander::new(Some("Composants et diagnostic"));
    maintenance.set_child(Some(&buttons));
    box_.append(&maintenance);
    box_
}
fn parent(widget: &impl IsA<gtk::Widget>) -> Option<gtk::Window> {
    widget.root().and_then(|w| w.downcast::<gtk::Window>().ok())
}
fn prompt(
    widget: &impl IsA<gtk::Widget>,
    title: &str,
    value: &str,
    done: impl Fn(String) + 'static,
) {
    let dialog = gtk::Window::builder()
        .title(title)
        .modal(true)
        .default_width(420)
        .build();
    if let Some(parent) = parent(widget) {
        dialog.set_transient_for(Some(&parent));
    }
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for side in [0, 1, 2, 3] {
        match side {
            0 => content.set_margin_top(20),
            1 => content.set_margin_bottom(20),
            2 => content.set_margin_start(20),
            _ => content.set_margin_end(20),
        }
    }
    let entry = gtk::Entry::new();
    entry.set_text(value);
    let save = gtk::Button::with_label("Enregistrer");
    save.add_css_class("suggested-action");
    content.append(&entry);
    content.append(&save);
    dialog.set_child(Some(&content));
    let weak = dialog.downgrade();
    save.connect_clicked(move |_| {
        done(entry.text().to_string());
        if let Some(dialog) = weak.upgrade() {
            dialog.close();
        }
    });
    dialog.present();
}
fn edit_gpu(widget: &impl IsA<gtk::Widget>, profile: Profile) {
    crate::amd_controls::edit_profile(profile);
    if let Some(app) = gio::Application::default() {
        app.activate_action("edit-gpu-profile", None);
    }
    let _ = widget;
}

// ------------------------------------------------------------------ page

/// What GameShift does with the GPU, in the words shown everywhere.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    /// `Mode::Driver`: GameShift changes nothing.
    Origin,
    /// `Mode::Manual`: one profile, whatever runs.
    Always,
    /// `Mode::Automatic`: the profile associated with the running game.
    PerGame,
}
fn choice(mode: &Mode) -> Choice {
    match mode {
        Mode::Driver {} => Choice::Origin,
        Mode::Manual { .. } => Choice::Always,
        Mode::Automatic {} => Choice::PerGame,
    }
}
fn text(value: &str, class: &str) -> gtk::Label {
    let l = label(value);
    l.add_css_class(class);
    l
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

/// A profile's content in plain words, e.g. « Ventilation : vitesse fixe 70 % · Puissance 230 W ».
pub fn summary(profile: &Profile) -> String {
    use gameshift_control::{ClockDomain, FanSetting, Operation, ScalarTarget};
    let mut parts = Vec::new();
    for operation in &profile.request.operations {
        let part = match operation {
            Operation::FanAutomatic {} => "Ventilation automatique".to_owned(),
            Operation::FanCurve { points } | Operation::FanSoftware { points } => {
                let flat = points.windows(2).all(|w| w[0].pwm_percent == w[1].pwm_percent);
                match (flat, points.first()) {
                    (true, Some(p)) => format!("Ventilation : vitesse fixe {} %", p.pwm_percent),
                    _ => "Ventilation : courbe personnalisée".to_owned(),
                }
            }
            Operation::Scalar { target, value } => match target {
                ScalarTarget::PowerCap { .. } => format!("Puissance {} W", value / 1_000_000),
                ScalarTarget::VoltageOffset {} => format!("Tension {value} mV"),
                ScalarTarget::Fan { setting } => match setting {
                    FanSetting::TargetTemperature => format!("Température visée {value} °C"),
                    FanSetting::AcousticLimit => format!("Vitesse max {value} tr/min"),
                    FanSetting::AcousticTarget => format!("Vitesse visée {value} tr/min"),
                    FanSetting::MinimumPwm => format!("Vitesse minimale {value} %"),
                    FanSetting::ZeroRpm => {
                        if *value == 0 { "Ventilateur toujours en marche" } else { "Arrêt au repos" }.to_owned()
                    }
                    FanSetting::ZeroRpmStopTemperature => format!("Arrêt sous {value} °C"),
                },
            },
            Operation::Clocks { domain, minimum, maximum } => {
                let what = if *domain == ClockDomain::Gpu { "GPU" } else { "mémoire" };
                match (minimum, maximum) {
                    (_, Some(max)) => format!("Fréquence {what} max {max} MHz"),
                    (Some(min), None) => format!("Fréquence {what} min {min} MHz"),
                    _ => continue,
                }
            }
            Operation::Workload { .. } => "Profil de charge du pilote".to_owned(),
            Operation::Performance { mode } => {
                if mode == "auto" {
                    continue;
                }
                format!("Mode du pilote : {mode}")
            }
        };
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    if parts.is_empty() {
        "Aucun réglage".into()
    } else {
        parts.join(" · ")
    }
}

/// Display name of an association: the played game's name when known.
fn rule_name(rule: &Rule, games: &[gameshift_games::library::PlayedGame]) -> String {
    let known = games.iter().find(|g| match &rule.matcher {
        Matcher::Native { path } => &g.game.executable == path,
        Matcher::WindowsExecutable { basename, steam_app_id } => {
            g.game.windows
                && g.game.name_hint.eq_ignore_ascii_case(basename)
                && (steam_app_id.is_none() || *steam_app_id == g.game.steam_app_id)
        }
    });
    match (known, &rule.matcher) {
        (Some(game), _) => game.name.clone(),
        (None, Matcher::Native { path }) => {
            std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned()
        }
        (None, Matcher::WindowsExecutable { basename, .. }) => basename.clone(),
    }
}
fn matcher_for(game: &gameshift_games::Game) -> Matcher {
    if game.windows {
        Matcher::WindowsExecutable { basename: game.name_hint.clone(), steam_app_id: game.steam_app_id }
    } else {
        Matcher::Native { path: game.executable.clone() }
    }
}

fn menu_button(items: &[(&'static str, Rc<dyn Fn(&gtk::Button)>)]) -> gtk::MenuButton {
    let popover = gtk::Popover::new();
    let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
    for (name, action) in items {
        let item = gtk::Button::with_label(name);
        item.add_css_class("flat");
        item.set_halign(gtk::Align::Fill);
        if let Some(child) = item.child().and_downcast::<gtk::Label>() {
            child.set_xalign(0.);
        }
        let (action, popover) = (action.clone(), popover.clone());
        item.connect_clicked(move |button| {
            popover.popdown();
            action(button);
        });
        list.append(&item);
    }
    popover.set_child(Some(&list));
    let button = gtk::MenuButton::new();
    button.set_icon_name("view-more-symbolic");
    button.set_tooltip_text(Some("Plus d’actions"));
    button.set_popover(Some(&popover));
    button.set_valign(gtk::Align::Center);
    button
}

fn profile_row(profile: &Profile, status: &gtk::Label, active: bool, default: bool) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("gs-dash-slider-row");
    let words = gtk::Box::new(gtk::Orientation::Vertical, 3);
    words.set_hexpand(true);
    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    heading.append(&text(&profile.name, "gs-dash-row-title"));
    if active {
        heading.append(&text("● Actif", "gs-dash-accent"));
    }
    if default {
        heading.append(&text("Par défaut", "gs-dash-muted"));
    }
    words.append(&heading);
    words.append(&text(&summary(profile), "gs-dash-muted"));
    row.append(&words);
    let use_it = gtk::Button::with_label("Utiliser");
    use_it.set_valign(gtk::Align::Center);
    use_it.set_sensitive(!active);
    use_it.set_tooltip_text(Some("Garder ce profil tout le temps, quel que soit le jeu"));
    {
        let (id, status) = (profile.id.clone(), status.clone());
        use_it.connect_clicked(move |_| {
            let id = id.clone();
            profile_task(&status, move || {
                profiles::call(json!({"command":"manual","profile":id}))?;
                profiles::wait_transition()?;
                Ok("✓ Profil utilisé tout le temps".into())
            })
        });
    }
    row.append(&use_it);
    let modify = gtk::Button::with_label("Modifier");
    modify.set_valign(gtk::Align::Center);
    {
        let profile = profile.clone();
        modify.connect_clicked(move |button| edit_gpu(button, profile.clone()));
    }
    row.append(&modify);
    let rename_or_copy = |duplicate: bool| -> Rc<dyn Fn(&gtk::Button)> {
        let (profile, status) = (profile.clone(), status.clone());
        Rc::new(move |button: &gtk::Button| {
            let (profile, status) = (profile.clone(), status.clone());
            let (title, initial) = if duplicate {
                ("Dupliquer", format!("{} — copie", profile.name))
            } else {
                ("Renommer", profile.name.clone())
            };
            prompt(button, title, &initial, move |name| {
                let mut profile = profile.clone();
                profile.name = name;
                if duplicate {
                    match profiles::new_id() {
                        Ok(id) => profile.id = id,
                        Err(error) => {
                            status.set_text(&error);
                            return;
                        }
                    }
                }
                task(&status, move || {
                    update(move |c| {
                        if duplicate {
                            c.profiles.push(profile);
                        } else if let Some(p) = c.profiles.iter_mut().find(|p| p.id == profile.id) {
                            *p = profile;
                        }
                        Ok(())
                    })?;
                    Ok("Profil enregistré".into())
                });
            });
        })
    };
    let set_default: Rc<dyn Fn(&gtk::Button)> = {
        let (id, status) = (profile.id.clone(), status.clone());
        Rc::new(move |_: &gtk::Button| {
            let id = id.clone();
            task(&status, move || {
                update(move |c| {
                    c.default_profile = if c.default_profile.as_ref() == Some(&id) { None } else { Some(id) };
                    Ok(())
                })?;
                Ok("Profil par défaut mis à jour".into())
            })
        })
    };
    let export: Rc<dyn Fn(&gtk::Button)> = {
        let (profile, status) = (profile.clone(), status.clone());
        Rc::new(move |button: &gtk::Button| {
            let dialog = gtk::FileDialog::builder()
                .title("Exporter le profil")
                .initial_name(format!("{}.gsgpuprofile", profile.name))
                .build();
            let (profile, status) = (profile.clone(), status.clone());
            dialog.save(parent(button).as_ref(), None::<&gio::Cancellable>, move |result| {
                if let Some(path) = result.ok().and_then(|f| f.path()) {
                    task(&status, move || {
                        let data = profiles::export_profile(&profile)?;
                        std::fs::write(path, data).map_err(|e| e.to_string())?;
                        Ok("Copie du profil exportée".into())
                    });
                }
            });
        })
    };
    let remove: Rc<dyn Fn(&gtk::Button)> = {
        let (id, status) = (profile.id.clone(), status.clone());
        Rc::new(move |_: &gtk::Button| {
            let id = id.clone();
            task(&status, move || {
                update(move |c| {
                    c.profiles.retain(|p| p.id != id);
                    c.rules.retain(|r| r.profile != id);
                    if c.default_profile.as_ref() == Some(&id) {
                        c.default_profile = None;
                    }
                    if matches!(&c.mode, Mode::Manual { profile } if *profile == id) {
                        c.mode = Mode::Driver {};
                    }
                    Ok(())
                })?;
                Ok("Profil supprimé".into())
            })
        })
    };
    row.append(&menu_button(&[
        ("Renommer", rename_or_copy(false)),
        ("Dupliquer", rename_or_copy(true)),
        (if default { "Ne plus utiliser par défaut" } else { "Utiliser par défaut" }, set_default),
        ("Exporter…", export),
        ("Supprimer", remove),
    ]));
    row
}

struct Widgets {
    tiles: Vec<(Choice, gtk::ToggleButton)>,
    explain: gtk::Label,
    picker_row: gtk::Box,
    picker: gtk::DropDown,
    now: gtk::Label,
    retry: gtk::Button,
    status: gtk::Label,
    profiles: gtk::Box,
    rules: gtk::Box,
    game_choice: gtk::DropDown,
    rule_profile: gtk::DropDown,
    autostart: gtk::Switch,
    keep: gtk::Switch,
    /// Profile ids in the order of both profile drop-downs.
    ids: RefCell<Vec<String>>,
    /// Played games in the order of the game drop-down (last entry: another program).
    games: RefCell<Vec<gameshift_games::Game>>,
    config: RefCell<Config>,
    updating: std::cell::Cell<bool>,
}
fn explanation(choice: Choice, config: &Config) -> String {
    match choice {
        Choice::Origin => "La carte fonctionne comme à la sortie d’usine : ventilation et performances automatiques. GameShift ne change rien.".into(),
        Choice::Always => match &config.mode {
            Mode::Manual { profile } => config
                .profiles
                .iter()
                .find(|p| &p.id == profile)
                .map_or("Le profil choisi reste actif, quel que soit le programme lancé.".to_owned(), |p| {
                    format!("Le profil « {} » reste actif, quel que soit le programme lancé. Pour en changer : « Utiliser » sur un autre profil.", p.name)
                }),
            _ => "Choisissez le profil qui restera actif, quel que soit le programme lancé.".into(),
        },
        Choice::PerGame => {
            let fallback = config
                .default_profile
                .as_ref()
                .and_then(|id| config.profiles.iter().find(|p| &p.id == id))
                .map_or("les réglages d’origine".to_owned(), |p| format!("le profil « {} »", p.name));
            format!(
                "Chaque jeu associé ci-dessous reçoit son profil quand il se lance. Sans jeu associé en cours : {fallback}."
            )
        }
    }
}

pub fn page() -> gtk::ScrolledWindow {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.add_css_class("gs-unified-page");
    content.add_css_class("gs-dash");
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(24);
    content.set_margin_end(24);
    let title = label("Profils");
    title.add_css_class("gs-page-title");
    content.append(&title);
    content.append(&text(
        "Un profil regroupe des réglages de la carte graphique (ventilation, puissance…). Choisissez ici lesquels GameShift applique, et quand.",
        "gs-dash-muted",
    ));
    let installed = profiles::controls_ready();
    if !installed {
        content.append(&activation());
    }

    // ---------------------------------------------- 1. which settings
    let mode_card = card("Quels réglages utiliser ?", "");
    let tiles_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    tiles_box.set_homogeneous(true);
    let mut tiles = Vec::new();
    for (value, name) in [
        (Choice::Origin, "Réglages d’origine"),
        (Choice::Always, "Un profil, tout le temps"),
        (Choice::PerGame, "Selon le jeu lancé"),
    ] {
        let tile = gtk::ToggleButton::with_label(name);
        tile.add_css_class("gs-dash-tile");
        if let Some((_, first)) = tiles.first() {
            tile.set_group(Some::<&gtk::ToggleButton>(first));
        }
        tiles_box.append(&tile);
        tiles.push((value, tile));
    }
    mode_card.append(&tiles_box);
    let explain = text("", "gs-dash-muted");
    mode_card.append(&explain);
    let picker_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    picker_row.append(&text("Profil", "gs-dash-row-title"));
    let picker = gtk::DropDown::from_strings(&[]);
    picker.set_hexpand(true);
    picker_row.append(&picker);
    let use_profile = gtk::Button::with_label("Utiliser ce profil");
    use_profile.add_css_class("gs-dash-apply");
    picker_row.append(&use_profile);
    picker_row.set_visible(false);
    mode_card.append(&picker_row);
    let now_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let now = text("Lecture de l’état…", "gs-dash-row-title");
    now.set_hexpand(true);
    now_row.append(&now);
    let retry = gtk::Button::with_label("Réessayer");
    retry.set_visible(false);
    now_row.append(&retry);
    mode_card.append(&now_row);
    let status = text("", "gs-dash-muted");
    status.set_selectable(true);
    status.set_visible(false);
    status.connect_label_notify(|s| s.set_visible(!s.text().is_empty()));
    mode_card.append(&status);
    content.append(&mode_card);

    // ---------------------------------------------- 2. profiles
    let profiles_card = card("Mes profils", "");
    let profiles_list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    profiles_card.append(&profiles_list);
    let profile_actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let create = gtk::Button::with_label("Nouveau profil");
    create.set_tooltip_text(Some("Ouvre Performances › Réglages pour choisir les réglages, puis « Enregistrer comme profil… »"));
    create.connect_clicked(|_| {
        crate::amd_controls::new_profile();
        if let Some(app) = gio::Application::default() {
            app.activate_action("edit-gpu-profile", None);
        }
    });
    let import = gtk::Button::with_label("Importer…");
    {
        let status = status.clone();
        import.connect_clicked(move |button| {
            let dialog = gtk::FileDialog::builder().title("Importer un profil").build();
            let status = status.clone();
            dialog.open(parent(button).as_ref(), None::<&gio::Cancellable>, move |result| {
                if let Some(path) = result.ok().and_then(|f| f.path()) {
                    task(&status, move || {
                        use std::io::Read;
                        let mut bytes = Vec::new();
                        std::fs::File::open(path)
                            .and_then(|f| f.take(65537).read_to_end(&mut bytes))
                            .map_err(|e| e.to_string())?;
                        let profile = profiles::import_profile(&bytes)?;
                        update(move |c| {
                            c.profiles.push(profile);
                            Ok(())
                        })?;
                        Ok("Profil importé".into())
                    });
                }
            });
        });
    }
    profile_actions.append(&create);
    profile_actions.append(&import);
    profiles_card.append(&profile_actions);
    content.append(&profiles_card);

    // ---------------------------------------------- 3. games and profiles
    let rules_card = card(
        "Jeux et profils",
        "Utilisé en mode « Selon le jeu lancé » : quand un de ces jeux tourne, son profil s’applique.",
    );
    let rules_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
    rules_card.append(&rules_list);
    let add_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let game_choice = gtk::DropDown::from_strings(&["Autre programme…"]);
    game_choice.set_hexpand(true);
    game_choice.set_tooltip_text(Some("Jeux déjà joués avec les statistiques de jeu, ou un autre programme"));
    let rule_profile = gtk::DropDown::from_strings(&[]);
    let associate = gtk::Button::with_label("Associer");
    add_row.append(&game_choice);
    add_row.append(&text("→", "gs-dash-muted"));
    add_row.append(&rule_profile);
    add_row.append(&associate);
    rules_card.append(&add_row);
    content.append(&rules_card);

    // ---------------------------------------------- 4. start-up
    let start_card = card("Au démarrage", "");
    let switch_row = |title: &str, help: &str| {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.add_css_class("gs-dash-slider-row");
        let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
        words.set_hexpand(true);
        words.append(&text(title, "gs-dash-row-title"));
        words.append(&text(help, "gs-dash-muted"));
        row.append(&words);
        let switch = gtk::Switch::new();
        switch.set_valign(gtk::Align::Center);
        row.append(&switch);
        (row, switch)
    };
    let (row, autostart) = switch_row(
        "Appliquer les profils dès l’ouverture de session",
        "Un petit service démarre sans ouvrir la fenêtre de GameShift.",
    );
    start_card.append(&row);
    let (row, keep) = switch_row(
        "Garder l’icône quand la fenêtre est fermée",
        "Les profils restent appliqués ; l’icône permet de changer de mode rapidement.",
    );
    start_card.append(&row);
    content.append(&start_card);
    if installed {
        let components = gtk::Expander::new(Some("Contrôleur GameShift"));
        components.set_child(Some(&activation()));
        content.append(&components);
    }

    let w = Rc::new(Widgets {
        tiles,
        explain,
        picker_row,
        picker,
        now,
        retry: retry.clone(),
        status: status.clone(),
        profiles: profiles_list,
        rules: rules_list,
        game_choice,
        rule_profile,
        autostart,
        keep,
        ids: RefCell::new(Vec::new()),
        games: RefCell::new(Vec::new()),
        config: RefCell::new(Config::default()),
        updating: std::cell::Cell::new(false),
    });

    // Mode tiles: « Réglages d’origine » and « Selon le jeu » apply at once; « Un profil »
    // first asks which one.
    for (value, tile) in &w.tiles {
        let (value, w2) = (*value, Rc::downgrade(&w));
        tile.connect_toggled(move |tile| {
            let Some(w) = w2.upgrade() else { return };
            if !tile.is_active() || w.updating.get() {
                return;
            }
            w.explain.set_text(&explanation(value, &w.config.borrow()));
            w.picker_row.set_visible(value == Choice::Always);
            let command = match value {
                Choice::Origin => "driver_automatic",
                Choice::PerGame => "automatic",
                Choice::Always => return,
            };
            profile_task(&w.status, move || {
                profiles::call(json!({"command":command}))?;
                profiles::wait_transition()?;
                Ok(if command == "automatic" {
                    "✓ Les profils suivent maintenant le jeu lancé".into()
                } else {
                    "✓ Réglages d’origine rétablis".into()
                })
            });
        });
    }
    {
        let w2 = Rc::downgrade(&w);
        use_profile.connect_clicked(move |_| {
            let Some(w) = w2.upgrade() else { return };
            let Some(id) = w.ids.borrow().get(w.picker.selected() as usize).cloned() else {
                w.status.set_text("Créez d’abord un profil.");
                return;
            };
            profile_task(&w.status, move || {
                profiles::call(json!({"command":"manual","profile":id}))?;
                profiles::wait_transition()?;
                Ok("✓ Profil utilisé tout le temps".into())
            });
        });
    }
    {
        let status = status.clone();
        retry.connect_clicked(move |_| {
            task(&status, || {
                profiles::call(json!({"command":"retry"}))?;
                Ok("Nouvel essai demandé".into())
            })
        });
    }
    {
        let w2 = Rc::downgrade(&w);
        associate.connect_clicked(move |button| {
            let Some(w) = w2.upgrade() else { return };
            let Some(profile) = w.ids.borrow().get(w.rule_profile.selected() as usize).cloned() else {
                w.status.set_text("Créez d’abord un profil.");
                return;
            };
            let add = {
                let status = w.status.clone();
                move |matcher: Matcher| {
                    let profile = profile.clone();
                    task(&status, move || {
                        let rule = Rule { id: profiles::new_id()?, profile, matcher, priority: 0, enabled: true };
                        update(move |c| {
                            c.rules.push(rule);
                            Ok(())
                        })?;
                        Ok("✓ Jeu associé. Il sera utilisé en mode « Selon le jeu lancé ».".into())
                    })
                }
            };
            let index = w.game_choice.selected() as usize;
            if let Some(game) = w.games.borrow().get(index) {
                add(matcher_for(game));
                return;
            }
            // Another program: its executable (.exe name for Wine/Proton games).
            gtk::FileDialog::new().open(parent(button).as_ref(), None::<&gio::Cancellable>, move |result| {
                let Some(path) = result.ok().and_then(|f| f.path()) else { return };
                if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
                    add(Matcher::WindowsExecutable {
                        basename: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                        steam_app_id: None,
                    });
                } else if let Ok(path) = path.canonicalize() {
                    add(Matcher::Native { path: path.to_string_lossy().into_owned() });
                }
            });
        });
    }
    for (switch, autostart) in [(w.autostart.clone(), true), (w.keep.clone(), false)] {
        let w2 = Rc::downgrade(&w);
        switch.connect_active_notify(move |switch| {
            let Some(w) = w2.upgrade() else { return };
            if w.updating.get() {
                return;
            }
            let value = switch.is_active();
            task(&w.status, move || {
                update(move |c| {
                    if autostart {
                        c.preferences.autostart = value;
                    } else {
                        c.preferences.keep_tray_on_close = value;
                    }
                    Ok(())
                })?;
                Ok("✓ Préférence enregistrée".into())
            });
        });
    }

    content.set_hexpand(true);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build();
    let (tx, rx) = mpsc::channel();
    let busy = Rc::new(std::cell::Cell::new(false));
    let mut last_config = String::new();
    let mut last_games = 0usize;
    let mut last_fetch = std::time::Instant::now() - Duration::from_secs(3);
    let weak = scroll.downgrade();
    glib::timeout_add_local(Duration::from_millis(200), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        if last_fetch.elapsed() >= Duration::from_secs(2) && !busy.get() {
            last_fetch = std::time::Instant::now();
            busy.set(true);
            let tx = tx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(profiles::call(json!({"command":"get"})));
            });
        }
        while let Ok(result) = rx.try_recv() {
            busy.set(false);
            let (config, state) = match result {
                Ok(state) => {
                    TRAY_ON_CLOSE.with(|v| {
                        v.set(
                            state["config"]["preferences"]["keep_tray_on_close"] == true
                                && state["tray_available"] == true,
                        )
                    });
                    (serde_json::from_value::<Config>(state["config"].clone()).unwrap_or_default(), Some(state))
                }
                Err(_) => match Config::load() {
                    Ok(config) => (config, None),
                    Err(error) => {
                        w.now.set_text(&error);
                        continue;
                    }
                },
            };
            // What is in force right now, in the same words as the tiles.
            let active = state
                .as_ref()
                .and_then(|s| s["active"].as_str())
                .and_then(|id| config.profiles.iter().find(|p| p.id == id));
            let reason = state.as_ref().and_then(|s| s["reason"].as_str()).unwrap_or("");
            let error = state.as_ref().and_then(|s| s["error"].as_str());
            w.now.set_text(&match (&state, active) {
                (None, _) => "Service de profils arrêté : les réglages d’origine s’appliquent.".to_owned(),
                (_, Some(p)) => format!("En ce moment : profil « {} » · {reason}", p.name),
                (_, None) => "En ce moment : réglages d’origine".to_owned(),
            });
            w.now.remove_css_class("gs-dash-warning");
            if let Some(error) = error {
                w.now.add_css_class("gs-dash-warning");
                w.now.set_text(&format!("⚠ Le profil n’a pas pu s’appliquer : {error}"));
            }
            w.retry.set_visible(error.is_some());
            let current = choice(&config.mode);
            w.updating.set(true);
            for (value, tile) in &w.tiles {
                tile.set_active(*value == current);
            }
            w.updating.set(false);
            if !w.picker_row.is_visible() || current != Choice::Always {
                w.explain.set_text(&explanation(current, &config));
            }
            let games = crate::games_page::played();
            let signature = serde_json::to_string(&config).unwrap_or_default();
            if signature == last_config && games.len() == last_games {
                continue;
            }
            last_config = signature;
            last_games = games.len();
            *w.config.borrow_mut() = config.clone();
            w.updating.set(true);
            w.autostart.set_active(config.preferences.autostart);
            w.keep.set_active(config.preferences.keep_tray_on_close);
            w.updating.set(false);
            // Profiles.
            while let Some(child) = w.profiles.first_child() {
                w.profiles.remove(&child);
            }
            for (index, profile) in config.profiles.iter().enumerate() {
                if index > 0 {
                    let line = gtk::Separator::new(gtk::Orientation::Horizontal);
                    line.set_margin_top(8);
                    line.set_margin_bottom(8);
                    w.profiles.append(&line);
                }
                w.profiles.append(&profile_row(
                    profile,
                    &w.status,
                    active.is_some_and(|a| a.id == profile.id),
                    config.default_profile.as_ref() == Some(&profile.id),
                ));
            }
            if config.profiles.is_empty() {
                w.profiles.append(&text(
                    "Aucun profil pour l’instant. « Nouveau profil » ouvre les réglages de la carte : choisissez, puis « Enregistrer comme profil… ».",
                    "gs-dash-muted",
                ));
            }
            let names: Vec<&str> = config.profiles.iter().map(|p| p.name.as_str()).collect();
            for dropdown in [&w.picker, &w.rule_profile] {
                let previous = w.ids.borrow().get(dropdown.selected() as usize).cloned();
                dropdown.set_model(Some(&gtk::StringList::new(&names)));
                if let Some(index) = previous.and_then(|id| config.profiles.iter().position(|p| p.id == id)) {
                    dropdown.set_selected(index as u32);
                } else if let Mode::Manual { profile } = &config.mode {
                    if let Some(index) = config.profiles.iter().position(|p| &p.id == profile) {
                        dropdown.set_selected(index as u32);
                    }
                }
            }
            *w.ids.borrow_mut() = config.profiles.iter().map(|p| p.id.clone()).collect();
            // Games played so far, then another program.
            let mut game_names: Vec<String> = games.iter().map(|g| g.name.clone()).collect();
            game_names.push("Autre programme…".into());
            w.game_choice.set_model(Some(&gtk::StringList::new(
                &game_names.iter().map(String::as_str).collect::<Vec<_>>(),
            )));
            *w.games.borrow_mut() = games.iter().map(|g| g.game.clone()).collect();
            // Associations.
            while let Some(child) = w.rules.first_child() {
                w.rules.remove(&child);
            }
            for rule in &config.rules {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                row.add_css_class("gs-dash-slider-row");
                let profile = config
                    .profiles
                    .iter()
                    .find(|p| p.id == rule.profile)
                    .map_or("profil supprimé", |p| p.name.as_str());
                let label = text(&format!("{} → {profile}", rule_name(rule, &games)), "gs-dash-row-title");
                label.set_hexpand(true);
                row.append(&label);
                let enabled = gtk::Switch::new();
                enabled.set_active(rule.enabled);
                enabled.set_valign(gtk::Align::Center);
                enabled.set_tooltip_text(Some("Désactiver sans supprimer l’association"));
                row.append(&enabled);
                let remove = gtk::Button::from_icon_name("user-trash-symbolic");
                remove.set_tooltip_text(Some("Retirer l’association"));
                remove.set_valign(gtk::Align::Center);
                row.append(&remove);
                {
                    let (id, status) = (rule.id.clone(), w.status.clone());
                    enabled.connect_active_notify(move |switch| {
                        let (id, value) = (id.clone(), switch.is_active());
                        task(&status, move || {
                            update(move |c| {
                                if let Some(r) = c.rules.iter_mut().find(|r| r.id == id) {
                                    r.enabled = value;
                                }
                                Ok(())
                            })?;
                            Ok("Association mise à jour".into())
                        });
                    });
                }
                {
                    let (id, status) = (rule.id.clone(), w.status.clone());
                    remove.connect_clicked(move |_| {
                        let id = id.clone();
                        task(&status, move || {
                            update(move |c| {
                                c.rules.retain(|r| r.id != id);
                                Ok(())
                            })?;
                            Ok("Association retirée".into())
                        });
                    });
                }
                w.rules.append(&row);
            }
            if config.rules.is_empty() {
                w.rules.append(&text("Aucun jeu associé.", "gs-dash-muted"));
            }
        }
        glib::ControlFlow::Continue
    });
    scroll
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "Explicit GTK capture only; requires GAMESHIFT_PROFILES_VISUAL_TEST=<dir> and a display"]
    fn profiles_capture() {
        let Ok(directory) = std::env::var("GAMESHIFT_PROFILES_VISUAL_TEST") else { return };
        crate::capture_util::init();
        let page = super::page();
        page.set_min_content_height(1400);
        // Let the first state read (agent or saved configuration) arrive.
        let context = gtk::glib::MainContext::default();
        let until = std::time::Instant::now() + std::time::Duration::from_millis(3000);
        while std::time::Instant::now() < until {
            context.iteration(false);
        }
        crate::capture_util::save(&page, &format!("{directory}/profils.png"), 1100, &["gs-gpu"]);
    }
}
