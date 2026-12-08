//! Jeux : sessions recorded by the GameShift Vulkan layer (FPS, 1 % low, frame times),
//! the home « Dernier jeu » card and the « Statistiques de jeu » settings.
use adw::prelude::*;
use gameshift_games::{
    install::{self, Status},
    library::{played_games, PlayedGame, Steam},
    load_preferences, load_sessions, read_session, save_preferences, session_files, sessions_dir,
    stats::Point, unix_now as now, Session,
};
use gtk::glib;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

/// Live refresh while visible; a poll only lists file names and re-reads running sessions.
const REFRESH: Duration = Duration::from_secs(2);

/// Played games shared by the home card and the Jeux page.
#[derive(Default)]
struct Library {
    loaded: bool,
    files: Vec<String>,
    sessions: Vec<Session>,
    running: Vec<String>,
    steam: Option<Steam>,
    games: Rc<Vec<PlayedGame>>,
    generation: u64,
    polled: Option<Instant>,
}
thread_local! {static LIBRARY: RefCell<Library> = RefCell::new(Library::default());}
impl Library {
    fn poll(&mut self) {
        if self.polled.is_some_and(|t| t.elapsed() < REFRESH - Duration::from_millis(500)) {
            return;
        }
        self.polled = Some(Instant::now());
        let Some(dir) = sessions_dir() else {
            return;
        };
        let files = session_files(&dir);
        let now = now();
        let mut changed = false;
        if !self.loaded || files != self.files {
            // New, finished-short or removed sessions: full reload, Steam names included.
            // Programs that are not games (older versions recorded every Vulkan app)
            // are hidden; their files stay untouched.
            let preferences = load_preferences();
            self.sessions = load_sessions(&dir).into_iter().filter(|s| preferences.is_game(&s.game)).collect();
            self.files = files;
            self.steam = Some(Steam::discover());
            self.loaded = true;
            changed = true;
        } else {
            for session in self.sessions.iter_mut().filter(|s| s.running(now)) {
                if let Some(fresh) = read_session(&dir, &session.file_name()) {
                    if fresh.updated_at != session.updated_at || fresh.finished != session.finished {
                        *session = fresh;
                        changed = true;
                    }
                }
            }
            let before = self.sessions.len();
            self.sessions.retain(|s| s.visible(now));
            changed |= self.sessions.len() != before;
        }
        let running: Vec<String> = self.sessions.iter().filter(|s| s.running(now)).map(|s| s.file_name()).collect();
        changed |= running != self.running;
        self.running = running;
        if changed {
            let steam = self.steam.get_or_insert_with(Steam::discover);
            self.games = Rc::new(played_games(&self.sessions, steam));
            self.generation += 1;
        }
    }
}
/// Games played so far (recorded by the layer), most recent first.
pub fn played() -> Rc<Vec<PlayedGame>> {
    library().1
}
/// Reload everything at the next poll (after the user added a program).
fn invalidate() {
    LIBRARY.with_borrow_mut(|library| {
        library.loaded = false;
        library.polled = None;
    });
}
/// Current games and the generation that identifies them.
fn library() -> (u64, Rc<Vec<PlayedGame>>) {
    LIBRARY.with_borrow_mut(|library| {
        library.poll();
        (library.generation, library.games.clone())
    })
}
/// Run `update` every [`REFRESH`] while `widget` is shown and the library changed.
fn follow(widget: &impl IsA<gtk::Widget>, shown: Rc<Cell<u64>>, update: impl Fn(&[PlayedGame]) + 'static) {
    let update = Rc::new(update);
    let tick = {
        let shown = shown.clone();
        let update = update.clone();
        move |force: bool| {
            let (generation, games) = library();
            if force || generation != shown.get() {
                shown.set(generation);
                update(&games);
            }
        }
    };
    tick(true);
    let on_map = tick.clone();
    widget.connect_map(move |_| on_map(false));
    let weak = widget.upcast_ref::<gtk::Widget>().downgrade();
    glib::timeout_add_local(REFRESH, move || {
        let Some(widget) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if widget.is_mapped() {
            tick(false);
        }
        glib::ControlFlow::Continue
    });
}
fn text(value: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(value));
    label.set_xalign(0.);
    label.add_css_class(class);
    label
}
fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}
fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
pub fn fps(value: f64) -> String {
    if !value.is_finite() || value <= 0. {
        "—".into()
    } else if value >= 100. {
        format!("{value:.0}")
    } else {
        format!("{value:.1}").replace('.', ",")
    }
}
pub fn duration(seconds: f64) -> String {
    let minutes = (seconds / 60.).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "< 1 min".into(),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}
pub fn when(seconds: u64) -> String {
    let Ok(date) = glib::DateTime::from_unix_local(seconds as i64) else {
        return "Date inconnue".into();
    };
    let today = glib::DateTime::now_local().ok().and_then(|d| d.format("%Y%m%d").ok());
    let day = date.format("%Y%m%d").ok();
    let time = date.format("%H:%M").map(|t| t.to_string()).unwrap_or_default();
    if day.is_some() && day == today {
        format!("Aujourd’hui à {time}")
    } else {
        date.format("%d/%m/%Y").map(|d| format!("{d} à {time}")).unwrap_or_default()
    }
}
fn resolution(session: &Session) -> Option<String> {
    Some(format!("{} × {}", session.width?, session.height?))
}

/// Vertical cover from Steam, or a gamepad placeholder of the same size.
fn cover(game: Option<&PlayedGame>, width: i32, height: i32) -> gtk::Widget {
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("gs-game-cover");
    frame.set_size_request(width, height);
    frame.set_overflow(gtk::Overflow::Hidden);
    frame.set_valign(gtk::Align::Start);
    match game.and_then(|g| g.cover.as_ref()) {
        Some(path) => {
            let picture = gtk::Picture::for_filename(path);
            picture.set_content_fit(gtk::ContentFit::Cover);
            picture.set_size_request(width, height);
            picture.set_can_shrink(true);
            frame.append(&picture);
        }
        None => {
            frame.add_css_class("gs-game-cover-empty");
            let icon = crate::overview::icon("gs-gamepad", (width / 2).min(40));
            icon.set_vexpand(true);
            frame.append(&icon);
        }
    }
    frame.upcast()
}

/// FPS over a session (timeline points), filled line with the session average dashed.
fn fps_chart(points: Vec<Point>, average: f64, height: i32, labels: bool) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.add_css_class("gs-game-chart");
    area.set_content_height(height);
    area.set_hexpand(true);
    area.update_property(&[gtk::accessible::Property::Label("FPS pendant la partie")]);
    area.set_draw_func(move |area, cr, width, height| {
        let color = area.color();
        let (r, g, b) = (color.red() as f64, color.green() as f64, color.blue() as f64);
        let (width, height) = (width as f64, height as f64);
        let end = points.last().map_or(0., |p| p.t);
        if points.len() < 2 || end <= 0. {
            cr.set_source_rgba(r, g, b, 0.6);
            cr.set_font_size(12.);
            cr.move_to(4., height / 2.);
            let _ = cr.show_text("Courbe disponible après une minute de jeu");
            return;
        }
        let peak = points.iter().map(|p| p.fps).fold(average, f64::max).max(1.);
        let scale = (peak * 1.15 / 10.).ceil() * 10.;
        let right = if labels { 44. } else { 0. };
        let (top, bottom) = (6., height - if labels { 16. } else { 2. });
        let w = (width - right).max(1.);
        let x = |t: f64| t / end * w;
        let y = |v: f64| bottom - (bottom - top) * (v / scale).clamp(0., 1.);
        cr.set_line_width(1.);
        cr.set_source_rgba(r, g, b, 0.14);
        for fraction in [0., 0.5, 1.] {
            cr.move_to(0., y(scale * fraction));
            cr.line_to(w, y(scale * fraction));
        }
        let _ = cr.stroke();
        cr.move_to(x(0.), bottom);
        for p in &points {
            cr.line_to(x(p.t), y(p.fps));
        }
        cr.line_to(x(end), bottom);
        cr.close_path();
        let gradient = gtk::cairo::LinearGradient::new(0., top, 0., bottom);
        gradient.add_color_stop_rgba(0., r, g, b, 0.30);
        gradient.add_color_stop_rgba(1., r, g, b, 0.03);
        let _ = cr.set_source(&gradient);
        let _ = cr.fill();
        cr.set_source_rgba(r, g, b, 1.);
        cr.set_line_width(2.);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        for (i, p) in points.iter().enumerate() {
            if i == 0 {
                cr.move_to(x(p.t), y(p.fps));
            } else {
                cr.line_to(x(p.t), y(p.fps));
            }
        }
        let _ = cr.stroke();
        cr.set_source_rgba(r, g, b, 0.55);
        cr.set_line_width(1.);
        cr.set_dash(&[4., 4.], 0.);
        cr.move_to(0., y(average));
        cr.line_to(w, y(average));
        let _ = cr.stroke();
        cr.set_dash(&[], 0.);
        if labels {
            cr.set_font_size(11.);
            cr.set_source_rgba(r, g, b, 0.8);
            cr.move_to(w + 6., y(scale) + 9.);
            let _ = cr.show_text(&format!("{scale:.0}"));
            cr.move_to(w + 6., y(average) + 4.);
            let _ = cr.show_text(&format!("moy. {}", fps(average)));
            cr.move_to(w + 6., bottom);
            let _ = cr.show_text("0");
            cr.move_to(0., height - 2.);
            let _ = cr.show_text("Début");
            cr.move_to((w - 34.).max(0.), height - 2.);
            let _ = cr.show_text(&duration(end));
        }
    });
    area
}

fn stat(value: &str, caption: &str, class: &str) -> gtk::Box {
    let tile = column(2);
    tile.add_css_class("gs-game-stat");
    if !class.is_empty() {
        tile.add_css_class(class);
    }
    tile.set_hexpand(true);
    // Fixed width (tabular digits + reserved characters): live values must not resize the tiles.
    let number = text(value, "gs-game-stat-value");
    number.set_width_chars(7);
    tile.append(&number);
    tile.append(&text(caption, "gs-game-stat-caption"));
    tile
}

/// Layer state for the hints shown when nothing has been recorded.
fn layer_status() -> Status {
    install::Paths::user().map_or(Status::NotInstalled, |p| p.status(install::bundled_library().as_deref()))
}
/// Reinstall the user's layer when this GameShift ships a different build (switch stays on).
pub fn sync_layer() {
    if let (Some(paths), Some(bundled)) = (install::Paths::user(), install::bundled_library()) {
        if paths.status(Some(&bundled)) == Status::Outdated {
            let _ = paths.install(&bundled);
        }
    }
}
fn set_layer(enabled: bool) -> Result<(), String> {
    let paths = install::Paths::user().ok_or("Dossier personnel introuvable")?;
    if enabled {
        let bundled = install::bundled_library().ok_or("Bibliothèque du layer absente de cette version de GameShift")?;
        paths.install(&bundled).map_err(|e| e.to_string())
    } else {
        paths.uninstall().map_err(|e| e.to_string())
    }
}

// ---------------------------------------------------------------- Accueil

#[derive(Clone)]
pub struct HomeCard {
    pub widget: gtk::Button,
    body: gtk::Box,
    subtitle: gtk::Label,
}
impl HomeCard {
    pub fn new(stack: &gtk::Stack) -> Self {
        let widget = gtk::Button::new();
        widget.add_css_class("gs-dash-card");
        widget.add_css_class("gs-dash-game");
        widget.set_tooltip_text(Some("Ouvrir Jeux : historique des parties et statistiques par jeu"));
        let content = column(10);
        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let icon = crate::overview::icon("gs-gamepad", 22);
        icon.add_css_class("gs-dash-accent");
        heading.append(&icon);
        let titles = column(0);
        titles.set_hexpand(true);
        titles.append(&text("Dernier jeu", "gs-dash-title"));
        let subtitle = text("", "gs-dash-muted");
        subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
        titles.append(&subtitle);
        heading.append(&titles);
        heading.append(&crate::overview::icon("go-next-symbolic", 18));
        content.append(&heading);
        let body = column(10);
        body.set_vexpand(true);
        content.append(&body);
        widget.set_child(Some(&content));
        let weak = stack.downgrade();
        widget.connect_clicked(move |_| {
            if let Some(stack) = weak.upgrade() {
                stack.set_visible_child_name("games");
            }
        });
        let card = Self { widget, body, subtitle };
        let this = card.clone();
        follow(&card.widget, Rc::default(), move |games| this.render(games));
        card
    }
    fn render(&self, games: &[PlayedGame]) {
        clear(&self.body);
        self.subtitle.remove_css_class("gs-game-live");
        let Some(game) = games.first() else {
            self.subtitle.set_text("Aucune partie enregistrée");
            self.body.append(&text("—", "gs-dash-big"));
            let hint = text(
                if matches!(layer_status(), Status::Installed | Status::Outdated) {
                    "Lancez un jeu Vulkan : la partie s’affiche ici en direct, puis reste dans l’historique au-delà d’une minute."
                } else {
                    "Activez « Statistiques de jeu » dans Réglages pour enregistrer vos parties."
                },
                "gs-dash-muted",
            );
            hint.set_wrap(true);
            self.body.append(&hint);
            return;
        };
        let session = game.last();
        let live = session.running(now());
        if live {
            self.subtitle.add_css_class("gs-game-live");
            self.subtitle.set_text(&format!("● En direct · {}", duration(session.active_seconds)));
        } else {
            self.subtitle.set_text(&format!("{} · {}", when(session.started_at), duration(session.active_seconds)));
        }
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        row.append(&cover(Some(game), 72, 108));
        let words = column(2);
        words.set_hexpand(true);
        let name = text(&game.name, "gs-game-name");
        name.set_wrap(true);
        name.set_lines(2);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        words.append(&name);
        let value = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let (current, caption) = if live {
            (session.fps_now.map_or_else(|| "—".to_owned(), fps), "FPS actuels")
        } else {
            (fps(session.fps_average), "FPS moy.")
        };
        let big = text(&current, "gs-dash-big");
        big.add_css_class("gs-game-tnum");
        big.set_width_chars(5);
        big.set_valign(gtk::Align::Baseline);
        let unit = text(caption, "gs-dash-muted");
        unit.set_valign(gtk::Align::Baseline);
        value.append(&big);
        value.append(&unit);
        words.append(&value);
        let mut summary = format!("1 % low {} · 0,1 % low {}", fps(session.fps_low_1), fps(session.fps_low_0_1));
        if live {
            summary = format!("Moy. {} · {summary}", fps(session.fps_average));
        }
        let summary = text(&summary, "gs-dash-muted");
        summary.add_css_class("gs-game-tnum");
        words.append(&summary);
        if let Some(size) = resolution(session) {
            words.append(&text(&size, "gs-dash-muted"));
        }
        row.append(&words);
        self.body.append(&row);
        self.body.append(&fps_chart(session.timeline.clone(), session.fps_average, 48, false));
    }
}

// ---------------------------------------------------------------- Jeux

struct Page {
    banner: gtk::Box,
    hero: gtk::Box,
    sessions: gtk::Box,
    list: gtk::ListBox,
    games: RefCell<Rc<Vec<PlayedGame>>>,
    selected: RefCell<Option<String>>,
}
pub fn page() -> gtk::ScrolledWindow {
    sync_layer();
    let content = column(18);
    content.add_css_class("gs-unified-page");
    content.add_css_class("gs-games");
    content.add_css_class("gs-dash");
    content.set_margin_top(20);
    content.set_margin_bottom(24);
    content.set_margin_start(20);
    content.set_margin_end(20);
    let banner = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    banner.add_css_class("gs-dash-card");
    banner.add_css_class("gs-game-banner");
    content.append(&banner);
    let hero = column(14);
    hero.add_css_class("gs-dash-card");
    hero.add_css_class("gs-game-hero");
    content.append(&hero);
    let sessions = column(8);
    sessions.add_css_class("gs-dash-card");
    content.append(&sessions);
    let games_card = column(10);
    games_card.add_css_class("gs-dash-card");
    games_card.append(&text("Jeux joués", "gs-dash-title"));
    let list = gtk::ListBox::new();
    list.add_css_class("gs-game-list");
    list.set_selection_mode(gtk::SelectionMode::Single);
    games_card.append(&list);
    content.append(&games_card);
    let page = Rc::new(Page {
        banner,
        hero,
        sessions,
        list,
        games: RefCell::default(),
        selected: RefCell::new(None),
    });
    let weak = Rc::downgrade(&page);
    page.list.connect_row_activated(move |_, row| {
        if let Some(page) = weak.upgrade() {
            let key = page.games.borrow().get(row.index() as usize).map(|g| g.key.clone());
            *page.selected.borrow_mut() = key;
            show_selected(&page);
        }
    });
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build();
    // The banner reflects the Paramètres switch: checked when the page is shown.
    refresh_banner(&page);
    let weak = Rc::downgrade(&page);
    scrolled.connect_map(move |_| {
        if let Some(page) = weak.upgrade() {
            refresh_banner(&page);
        }
    });
    let weak = Rc::downgrade(&page);
    follow(&scrolled, Rc::default(), move |_| {
        if let Some(page) = weak.upgrade() {
            refresh(&page);
        }
    });
    // The closures hold weak references: keep the page state alive with the widget.
    unsafe {
        scrolled.set_data("gs-games-page", page);
    }
    scrolled
}
fn refresh(page: &Rc<Page>) {
    let (_, games) = library();
    let selected = page.selected.borrow().clone();
    let keep = selected.filter(|k| games.iter().any(|g| &g.key == k));
    *page.selected.borrow_mut() = keep.or_else(|| games.first().map(|g| g.key.clone()));
    while let Some(row) = page.list.row_at_index(0) {
        page.list.remove(&row);
    }
    for game in games.iter() {
        page.list.append(&game_row(game));
    }
    *page.games.borrow_mut() = games;
    show_selected(page);
}
fn refresh_banner(page: &Rc<Page>) {
    clear(&page.banner);
    let status = layer_status();
    let message = match status {
        Status::Installed | Status::Outdated => {
            page.banner.set_visible(false);
            return;
        }
        Status::NotInstalled => "Les statistiques de jeu sont désactivées : aucune partie n’est enregistrée.",
        Status::Broken => "Installation des statistiques de jeu incomplète : réactivez-les pour la réparer.",
    };
    page.banner.set_visible(true);
    page.banner.append(&crate::overview::icon("gs-gamepad", 28));
    let words = column(2);
    words.set_hexpand(true);
    let title = text(message, "gs-dash-row-heading");
    title.set_wrap(true);
    words.append(&title);
    let detail = text(
        "Un layer Vulkan mesure le rythme des images des jeux Vulkan 64 bits (natifs, DXVK, VKD3D-Proton), sans rien modifier au rendu. Installation dans votre dossier personnel, sans droits administrateur.",
        "gs-dash-muted",
    );
    detail.set_wrap(true);
    words.append(&detail);
    page.banner.append(&words);
    let button = gtk::Button::with_label("Activer");
    button.add_css_class("gs-dash-primary");
    button.set_valign(gtk::Align::Center);
    let weak = Rc::downgrade(page);
    button.connect_clicked(move |button| match set_layer(true) {
        Ok(()) => {
            if let Some(page) = weak.upgrade() {
                refresh_banner(&page);
            }
        }
        Err(error) => button.set_tooltip_text(Some(&error)),
    });
    page.banner.append(&button);
}
fn game_row(game: &PlayedGame) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    content.add_css_class("gs-game-row");
    content.append(&cover(Some(game), 40, 60));
    let words = column(2);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    let name = text(&game.name, "gs-dash-row-title");
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    words.append(&name);
    let count = game.sessions.len();
    words.append(&text(
        &format!(
            "{count} partie{} · {} au total · dernière : {}",
            if count > 1 { "s" } else { "" },
            duration(game.total_seconds),
            when(game.last().started_at)
        ),
        "gs-dash-muted",
    ));
    content.append(&words);
    for (value, caption) in [
        (fps(game.last().fps_average), "FPS moy. (dernière)"),
        (fps(game.last().fps_low_1), "1 % low"),
        (fps(game.best_fps_average), "Meilleure moy."),
    ] {
        let tile = column(0);
        tile.set_valign(gtk::Align::Center);
        tile.set_size_request(110, -1);
        let v = text(&value, "gs-game-row-value");
        v.set_xalign(1.);
        let c = text(caption, "gs-dash-muted");
        c.set_xalign(1.);
        tile.append(&v);
        tile.append(&c);
        content.append(&tile);
    }
    row.set_child(Some(&content));
    row
}
fn show_selected(page: &Rc<Page>) {
    clear(&page.hero);
    clear(&page.sessions);
    let games = page.games.borrow();
    let selected = page.selected.borrow().clone();
    let index = games.iter().position(|g| Some(&g.key) == selected.as_ref());
    if let Some(row) = index.and_then(|i| page.list.row_at_index(i as i32)) {
        page.list.select_row(Some(&row));
    }
    let Some(game) = index.map(|i| &games[i]) else {
        page.hero.append(&text("Aucune partie enregistrée", "gs-dash-title"));
        let hint = text(
            "Les jeux Vulkan apparaissent ici en direct pendant la partie (FPS actuels, moyens, 1 % et 0,1 % low, courbe) ; les parties de plus d’une minute restent dans l’historique.",
            "gs-dash-muted",
        );
        hint.set_wrap(true);
        page.hero.append(&hint);
        page.sessions.set_visible(false);
        return;
    };
    let session = game.last();
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 20);
    top.append(&cover(Some(game), 120, 180));
    let words = column(6);
    words.set_hexpand(true);
    let name = text(&game.name, "gs-game-hero-name");
    name.set_wrap(true);
    words.append(&name);
    let live = session.running(now());
    if live {
        words.append(&text(
            &format!("● En direct · {} de jeu", duration(session.active_seconds)),
            "gs-game-live",
        ));
    }
    let mut details = vec![if live {
        format!("Partie démarrée {}", when(session.started_at).to_lowercase())
    } else {
        format!("Dernière partie : {} · {}", when(session.started_at), duration(session.active_seconds))
    }];
    details.extend(resolution(session));
    details.extend(session.gpu.clone());
    let detail = text(&details.join(" · "), "gs-dash-muted");
    detail.set_wrap(true);
    words.append(&detail);
    let stats = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    stats.set_homogeneous(true);
    stats.set_margin_top(6);
    if live {
        stats.append(&stat(
            &session.fps_now.map_or_else(|| "—".to_owned(), fps),
            "FPS actuels",
            "gs-game-stat-main",
        ));
    }
    stats.append(&stat(&fps(session.fps_average), "FPS moyens", if live { "" } else { "gs-game-stat-main" }));
    stats.append(&stat(&fps(session.fps_low_1), "1 % low", ""));
    stats.append(&stat(&fps(session.fps_low_0_1), "0,1 % low", ""));
    stats.append(&stat(
        &format!("{} ms", format!("{:.1}", session.frame_time_ms.average).replace('.', ",")),
        "Temps d’image moyen",
        "",
    ));
    stats.append(&stat(&duration(game.total_seconds), "Temps de jeu total", ""));
    words.append(&stats);
    let excluded = load_preferences().excluded.contains(&game.key);
    let exclude = gtk::CheckButton::with_label("Ne plus enregistrer ce jeu");
    exclude.set_active(excluded);
    exclude.set_tooltip_text(Some("Prend effet au prochain lancement du jeu ; l’historique existant est conservé."));
    let key = game.key.clone();
    exclude.connect_toggled(move |check| {
        let mut preferences = load_preferences();
        preferences.excluded.retain(|k| k != &key);
        if check.is_active() {
            preferences.excluded.push(key.clone());
        }
        if let Err(error) = save_preferences(&preferences) {
            check.set_tooltip_text(Some(&error.to_string()));
        }
    });
    words.append(&exclude);
    top.append(&words);
    page.hero.append(&top);
    page.hero.append(&text(if live { "FPS pendant la partie en cours" } else { "FPS pendant la dernière partie" }, "gs-dash-row-heading"));
    page.hero.append(&fps_chart(session.timeline.clone(), session.fps_average, 150, true));
    page.sessions.set_visible(true);
    page.sessions.append(&text(&format!("Parties · {}", game.name), "gs-dash-title"));
    let grid = gtk::Grid::new();
    grid.add_css_class("gs-game-sessions");
    grid.set_column_spacing(18);
    grid.set_row_spacing(6);
    for (column_index, title) in ["Date", "Durée", "FPS moy.", "1 % low", "0,1 % low", "Résolution", "Mode"]
        .iter()
        .enumerate()
    {
        let label = text(title, "gs-dash-muted");
        label.set_hexpand(column_index == 0);
        grid.attach(&label, column_index as i32, 0, 1, 1);
    }
    for (line, session) in game.sessions.iter().take(50).enumerate() {
        let values = [
            when(session.started_at),
            duration(session.active_seconds),
            fps(session.fps_average),
            fps(session.fps_low_1),
            fps(session.fps_low_0_1),
            resolution(session).unwrap_or_else(|| "—".into()),
            session.present_mode.clone().unwrap_or_else(|| "—".into()),
        ];
        for (column_index, value) in values.iter().enumerate() {
            grid.attach(&text(value, "gs-game-cell"), column_index as i32, line as i32 + 1, 1, 1);
        }
    }
    page.sessions.append(&grid);
}

// ---------------------------------------------------------------- Réglages

pub fn preferences() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title("Statistiques de jeu");
    group.set_description(Some(
        "Layer Vulkan qui mesure FPS et temps d’image des jeux Vulkan 64 bits (natifs, DXVK, VKD3D-Proton). Il ne modifie pas le rendu ; les parties de moins d’une minute sont ignorées.",
    ));
    let row = adw::SwitchRow::new();
    row.set_title("Enregistrer les parties");
    let describe = |row: &adw::SwitchRow| {
        row.set_subtitle(match layer_status() {
            Status::Installed => "Actif pour les jeux lancés à partir de maintenant",
            Status::Outdated => "Actif · mise à jour vers cette version au prochain démarrage de GameShift",
            Status::Broken => "Installation incomplète : désactiver puis réactiver",
            Status::NotInstalled => "Désactivé : aucun jeu n’est mesuré",
        });
    };
    row.set_active(matches!(layer_status(), Status::Installed | Status::Outdated));
    describe(&row);
    row.connect_active_notify(move |row| {
        if let Err(error) = set_layer(row.is_active()) {
            row.set_subtitle(&format!("Échec : {error}"));
            return;
        }
        describe(row);
    });
    group.add(&row);
    // Only games are recorded; a native game installed elsewhere can be added by hand.
    let added = adw::ActionRow::new();
    added.set_title("Jeu non détecté ?");
    added.set_subtitle_lines(0);
    let describe = |row: &adw::ActionRow| {
        let included = load_preferences().included;
        let mut text = "Seuls les jeux sont enregistrés : lancés par Steam, passés par Proton/Wine ou installés dans un dossier de jeux. Ajoutez ici un jeu natif installé ailleurs.".to_owned();
        if !included.is_empty() {
            let names: Vec<&str> = included.iter().map(|k| k.strip_prefix("exe:").unwrap_or(k)).collect();
            text.push_str(&format!(" Ajoutés : {}.", names.join(", ")));
        }
        row.set_subtitle(&text);
    };
    describe(&added);
    let add = gtk::Button::with_label("Ajouter un jeu…");
    add.set_valign(gtk::Align::Center);
    {
        let row = added.clone();
        add.connect_clicked(move |button| {
            let dialog = gtk::FileDialog::new();
            dialog.set_title("Exécutable du jeu");
            let parent = button.root().and_downcast::<gtk::Window>();
            let row = row.clone();
            dialog.open(parent.as_ref(), gtk::gio::Cancellable::NONE, move |result| {
                let Some(path) = result.ok().and_then(|f| f.path()) else { return };
                let key = gameshift_games::program_key(&path.to_string_lossy());
                let mut preferences = load_preferences();
                if !preferences.included.contains(&key) {
                    preferences.included.push(key);
                }
                match save_preferences(&preferences) {
                    Ok(()) => {
                        invalidate();
                        describe(&row);
                    }
                    Err(error) => row.set_subtitle(&format!("Échec : {error}")),
                }
            });
        });
    }
    added.add_suffix(&add);
    group.add(&added);
    let disable = adw::ActionRow::new();
    disable.set_title("Désactiver pour un seul jeu");
    disable.set_subtitle(&format!(
        "Option de lancement Steam : {}=1 %command% · ou « Ne plus enregistrer ce jeu » dans Jeux",
        gameshift_games::DISABLE_ENV
    ));
    disable.set_subtitle_lines(0);
    disable.set_subtitle_selectable(true);
    group.add(&disable);
    group
}
