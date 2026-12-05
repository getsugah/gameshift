//! Global destinations above the workspace; contextual destinations on the left.
use adw::prelude::*;

/// Top-level section of a workspace page name.
pub fn section(page: Option<&str>) -> &'static str {
    match page {
        Some("Système" | "Mémoire" | "Stockage") | None => "overview",
        Some("Carte graphique" | "Processeur") => "performances",
        Some("laboratory") => "laboratory",
        Some("profiles") => "profiles",
        Some("games") => "games",
        Some("settings") => "settings",
        Some(_) => "overview",
    }
}
fn window_button(icon: &'static str, tooltip: &str, action: &'static str) -> gtk::Button {
    let button = gtk::Button::new();
    button.set_child(Some(&crate::overview::icon(icon, 16)));
    button.set_tooltip_text(Some(tooltip));
    button.add_css_class("gs-window-button");
    button.set_valign(gtk::Align::Center);
    button.connect_clicked(move |button| {
        let _ = button.activate_action(action, None);
    });
    button
}
pub fn top(stack: &gtk::Stack, refresh: &gtk::Button, window_title: &gtk::Label) -> gtk::WindowHandle {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    bar.add_css_class("gs-workspace-topbar");
    let brand = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    brand.add_css_class("gs-workspace-brand");
    brand.set_valign(gtk::Align::Center);
    let mark = crate::overview::icon("gameshift", 52);
    mark.add_css_class("gs-brand-mark");
    brand.append(&mark);
    let words = gtk::Box::new(gtk::Orientation::Vertical, 3);
    let title = gtk::Label::new(Some("GameShift"));
    title.add_css_class("gs-brand-name");
    title.set_xalign(0.);
    words.append(&title);
    let subtitle = gtk::Label::new(Some("Contrôle • Performances • Benchmarks"));
    subtitle.add_css_class("gs-brand-caption");
    subtitle.set_xalign(0.);
    words.append(&subtitle);
    brand.append(&words);
    bar.append(&brand);
    let navigation = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    navigation.add_css_class("gs-workspace-tabs");
    navigation.set_homogeneous(false);
    navigation.set_halign(gtk::Align::Center);
    navigation.set_hexpand(true);
    let mut first = None;
    let destinations = [
        ("overview", "overview", "Accueil", "gs-home"),
        ("performances", "Carte graphique", "Performances", "gs-gauge"),
        ("laboratory", "laboratory", "Benchmarks", "gs-bars"),
        ("profiles", "profiles", "Profils", "gs-users"),
        ("games", "games", "Jeux", "gs-gamepad"),
        ("settings", "settings", "Réglages", "gs-gear"),
    ];
    for (index, (key, page, label, icon)) in destinations.into_iter().enumerate() {
        if index > 0 {
            let divider = gtk::Separator::new(gtk::Orientation::Vertical);
            divider.add_css_class("gs-workspace-divider");
            divider.set_valign(gtk::Align::Center);
            navigation.append(&divider);
        }
        let button = gtk::ToggleButton::new();
        button.add_css_class("gs-workspace-tab");
        button.set_group(first.as_ref());
        if first.is_none() {
            first = Some(button.clone());
            button.set_active(true);
        }
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        content.set_halign(gtk::Align::Center);
        content.append(&crate::overview::icon(icon, 28));
        content.append(&gtk::Label::new(Some(label)));
        button.set_child(Some(&content));
        button.set_tooltip_text(Some(label));
        let weak = stack.downgrade();
        button.connect_clicked(move |button| {
            if let Some(stack) = weak.upgrade() {
                if section(stack.visible_child_name().as_deref()) != key {
                    stack.set_visible_child_name(page);
                } else if !button.is_active() {
                    button.set_active(true);
                }
            }
        });
        let weak = button.downgrade();
        stack.connect_visible_child_name_notify(move |stack| {
            if let Some(button) = weak.upgrade() {
                button.set_active(section(stack.visible_child_name().as_deref()) == key);
            }
        });
        navigation.append(&button);
    }
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .child(&navigation)
        .hexpand(true)
        .build();
    bar.append(&scroll);
    window_title.add_css_class("gs-window-title");
    window_title.set_visible(false);
    bar.append(window_title);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    controls.add_css_class("gs-window-controls");
    controls.set_valign(gtk::Align::Center);
    refresh.add_css_class("gs-window-button");
    refresh.set_valign(gtk::Align::Center);
    controls.append(refresh);
    controls.append(&window_button("gs-minimize", "Réduire", "window.minimize"));
    controls.append(&window_button("gs-maximize", "Agrandir", "window.toggle-maximized"));
    controls.append(&window_button("gs-close", "Fermer", "window.close"));
    bar.append(&controls);
    let weak = refresh.downgrade();
    stack.connect_visible_child_name_notify(move |stack| {
        if let Some(refresh) = weak.upgrade() {
            refresh.set_visible(section(stack.visible_child_name().as_deref()) == "overview");
        }
    });
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&bar));
    handle
}
pub fn sidebar(stack: &gtk::Stack) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("gs-sidebar");
    root.add_css_class("gs-context-sidebar");
    root.set_width_request(250);
    root.set_hexpand(false);
    let pages = gtk::Stack::new();
    pages.set_vexpand(true);
    pages.set_hhomogeneous(false);
    pages.set_vhomogeneous(false);
    for (name, items) in [
        (
            "overview",
            vec![
                ("Tableau de bord", "overview", "view-grid-symbolic"),
                ("Système", "Système", "computer-symbolic"),
                ("Mémoire", "Mémoire", "media-flash-symbolic"),
                ("Stockage", "Stockage", "drive-harddisk-symbolic"),
            ],
        ),
        (
            "performances",
            vec![
                ("GPU", "Carte graphique", "gs-gpu"),
                ("CPU", "Processeur", "gs-cpu"),
            ],
        ),
        (
            "laboratory",
            vec![
                ("Aurelia", "summary", "gs-aurelia"),
                ("Résultats & Historique", "history", "gs-stack"),
                ("Comparaison", "comparison", "gs-scales"),
                ("Protocoles", "protocol", "gs-gear"),
                ("Configuration", "configuration", "gs-info"),
            ],
        ),
        ("profiles", vec![("Profils GPU", "profiles", "gs-users")]),
        ("games", vec![("Bibliothèque", "games", "gs-gamepad")]),
        ("settings", vec![("Réglages", "settings", "gs-gear")]),
    ] {
        let menu = gtk::Box::new(gtk::Orientation::Vertical, 6);
        menu.set_margin_top(16);
        let mut first = None;
        let context_buttons =
            std::rc::Rc::new(std::cell::RefCell::new(std::collections::BTreeMap::new()));
        for (title, target, icon) in items {
            let button = gtk::ToggleButton::new();
            button.set_group(first.as_ref());
            if first.is_none() {
                first = Some(button.clone());
                button.set_active(true);
            }
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.append(&crate::overview::icon(icon, 24));
            let text = gtk::Label::new(Some(title));
            text.set_xalign(0.);
            text.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row.append(&text);
            button.set_child(Some(&row));
            button.set_tooltip_text(Some(title));
            let weak = stack.downgrade();
            button.connect_clicked(move |_| {
                if let Some(stack) = weak.upgrade() {
                    if name == "laboratory" {
                        stack.set_visible_child_name("laboratory");
                        if let Some(page) = stack.child_by_name("laboratory") {
                            crate::benchmark::navigate(&page, target);
                        }
                    } else {
                        stack.set_visible_child_name(target);
                    }
                }
            });
            context_buttons.borrow_mut().insert(target, button.clone());
            menu.append(&button);
        }
        if name != "laboratory" {
            let buttons = context_buttons.clone();
            stack.connect_visible_child_name_notify(move |stack| {
                if let Some(visible) = stack.visible_child_name() {
                    if let Some(button) = buttons.borrow().get(visible.as_str()) {
                        button.set_active(true);
                    }
                }
            });
        }
        if name == "laboratory" {
            let connected = std::cell::Cell::new(false);
            stack.connect_visible_child_name_notify(move |stack| {
                if connected.get() {
                    return;
                }
                if let Some(inner) = stack
                    .child_by_name("laboratory")
                    .and_then(|page| crate::benchmark::named_stack(&page, "aurelia-workspace"))
                {
                    connected.set(true);
                    let buttons = context_buttons.clone();
                    inner.connect_visible_child_name_notify(move |inner| {
                        let buttons = buttons.borrow();
                        let target = match inner.visible_child_name().as_deref() {
                            Some("results") => "summary",
                            Some("history") => "history",
                            Some("launch") => {
                                if buttons.get("configuration").is_some_and(|b| b.is_active()) {
                                    return;
                                }
                                "protocol"
                            }
                            _ => return,
                        };
                        if let Some(button) = buttons.get(target) {
                            button.set_active(true);
                        }
                    });
                }
            });
        }
        pages.add_named(&menu, Some(name));
    }
    let decoration = decoration();
    decoration.set_visible(false);
    let weak = pages.downgrade();
    let weak_decoration = decoration.downgrade();
    let weak_root = root.downgrade();
    stack.connect_visible_child_name_notify(move |stack| {
        let selected = section(stack.visible_child_name().as_deref());
        if let Some(pages) = weak.upgrade() {
            pages.set_visible_child_name(selected);
        }
        // Monitoring sections (Accueil, Performances) use the teal accent.
        let teal = matches!(selected, "overview" | "performances");
        if let Some(decoration) = weak_decoration.upgrade() {
            decoration.set_visible(!teal);
        }
        if let Some(root) = weak_root.upgrade().and_then(|r| r.root()) {
            if teal {
                root.add_css_class("gs-section-home");
            } else {
                root.remove_css_class("gs-section-home");
            }
        }
    });
    let overlay = gtk::Overlay::new();
    let ground = gtk::Box::new(gtk::Orientation::Vertical, 0);
    ground.add_css_class("gs-context-ground");
    ground.append(&decoration);
    overlay.set_child(Some(&ground));
    overlay.add_overlay(&pages);
    overlay.set_measure_overlay(&pages, true);
    overlay.set_vexpand(true);
    root.append(&overlay);
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    footer.add_css_class("gs-context-footer");
    footer.set_margin_bottom(20);
    footer.set_margin_start(22);
    let dot = gtk::Label::new(Some("●"));
    dot.add_css_class("gs-context-dot");
    dot.set_valign(gtk::Align::Start);
    footer.append(&dot);
    let version = gtk::Label::new(Some(&format!(
        "GameShift v{}\nAurelia {} (système v3)",
        env!("CARGO_PKG_VERSION"),
        gameshift_system_bench::system::scoring::abp::VERSION
    )));
    version.add_css_class("gs-context-version");
    version.set_xalign(0.);
    footer.append(&version);
    root.append(&footer);
    root
}
fn decoration() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_vexpand(true);
    area.set_hexpand(true);
    area.set_draw_func(|_, c, width, height| {
        let w = width as f64;
        let h = height as f64;
        c.set_source_rgb(0.043, 0.063, 0.086);
        let _ = c.paint();
        let halo =
            gtk::cairo::RadialGradient::new(w * 0.15, h * 0.9, 0., w * 0.15, h * 0.9, w * 0.9);
        halo.add_color_stop_rgba(0., 1., 0.43, 0.01, 0.20);
        halo.add_color_stop_rgba(0.45, 0.75, 0.18, 0.01, 0.08);
        halo.add_color_stop_rgba(1., 0., 0., 0., 0.);
        let _ = c.set_source(&halo);
        let _ = c.paint();
        for family in 0..2 {
            for i in 0..37 {
                let offset = (i as f64 - 18.) * 2.25;
                let path = |c: &gtk::cairo::Context| {
                    c.new_path();
                    if family == 0 {
                        c.move_to(-0.1 * w, 1.02 * h + offset * 1.4);
                        c.curve_to(
                            0.38 * w,
                            0.97 * h + offset,
                            0.52 * w,
                            0.70 * h + offset * 0.8,
                            1.15 * w,
                            0.64 * h + offset * 0.6,
                        );
                    } else {
                        c.move_to(-0.1 * w, 0.90 * h + offset * 0.7);
                        c.curve_to(
                            0.30 * w,
                            0.93 * h + offset * 1.2,
                            0.62 * w,
                            0.80 * h + offset,
                            1.15 * w,
                            0.78 * h + offset * 0.5,
                        );
                    }
                };
                let strength = 1. - ((i as f64 - 18.) / 21.).abs();
                let gradient = gtk::cairo::LinearGradient::new(0., 0., w, 0.);
                gradient.add_color_stop_rgba(0., 1., 0.29, 0.0, 0.18 + strength * 0.15);
                gradient.add_color_stop_rgba(0.4, 1., 0.72, 0.04, 0.45 + strength * 0.45);
                gradient.add_color_stop_rgba(0.68, 1., 0.43, 0., 0.4 + strength * 0.35);
                gradient.add_color_stop_rgba(1., 0.95, 0.26, 0., 0.2 + strength * 0.25);
                let _ = c.set_source(&gradient);
                path(c);
                c.set_line_width(0.85);
                let _ = c.stroke();
                if i == 18 {
                    path(c);
                    c.set_source_rgba(1., 0.72, 0.08, 0.10);
                    c.set_line_width(12.);
                    let _ = c.stroke();
                    path(c);
                    c.set_source_rgb(1., 0.88, 0.32);
                    c.set_line_width(1.8);
                    let _ = c.stroke();
                }
            }
        }
    });
    area
}
