//! Aurelia workspace: one summary, recorded data, details on demand.
use crate::aurelia_results::SystemResult;
use adw::prelude::*;

fn label(value: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(value));
    l.set_wrap(true);
    l.set_xalign(0.);
    l.set_selectable(true);
    l.add_css_class(class);
    l
}
fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}
fn native_info_icon(kind: &str) -> gtk::DrawingArea {
    let icon = gtk::DrawingArea::new();
    icon.set_content_width(20);
    icon.set_content_height(20);
    icon.set_valign(gtk::Align::Center);
    let kind = kind.to_owned();
    icon.set_draw_func(move |widget, c, w, h| {
        let color = widget.color();
        c.set_source_rgba(
            color.red().into(),
            color.green().into(),
            color.blue().into(),
            color.alpha().into(),
        );
        c.scale(w as f64 / 20., h as f64 / 20.);
        c.set_line_width(1.5);
        c.set_line_join(gtk::cairo::LineJoin::Round);
        match kind.as_str() {
            "calendar" => {
                c.rectangle(3., 4., 14., 13.);
                c.move_to(3., 8.);
                c.line_to(17., 8.);
                for x in [6., 14.] {
                    c.move_to(x, 2.);
                    c.line_to(x, 6.);
                }
                for x in [6., 10., 14.] {
                    c.move_to(x, 10.);
                    c.line_to(x, 15.);
                }
            }
            "clock" => {
                c.arc(10., 10., 7.5, 0., std::f64::consts::TAU);
                c.move_to(10., 5.);
                c.line_to(10., 10.);
                c.line_to(14., 12.);
            }
            "check" => {
                c.move_to(3., 10.);
                c.line_to(8., 15.);
                c.line_to(17., 5.);
                c.set_line_width(2.2);
            }
            "chart" => {
                for (x, y) in [(3., 12.), (8., 8.), (13., 4.)] {
                    c.rectangle(x, y, 3., 16. - y);
                }
            }
            "monitor" => {
                c.rectangle(2., 3., 16., 11.);
                c.move_to(10., 14.);
                c.line_to(10., 18.);
                c.move_to(6., 18.);
                c.line_to(14., 18.);
            }
            "trend" => {
                c.move_to(2., 15.);
                c.line_to(8., 9.);
                c.line_to(12., 11.);
                c.line_to(18., 4.);
                c.move_to(12., 4.);
                c.line_to(18., 4.);
                c.line_to(18., 10.);
            }
            "gauge" => {
                c.arc(10., 11., 7.5, 0., std::f64::consts::TAU);
                c.move_to(10., 11.);
                c.line_to(15., 6.);
                c.move_to(4., 15.);
                c.line_to(16., 15.);
            }
            _ => {
                c.move_to(10., 2.);
                c.line_to(17., 5.);
                c.line_to(16., 13.);
                c.line_to(10., 18.);
                c.line_to(4., 13.);
                c.line_to(3., 5.);
                c.close_path();
                c.move_to(10., 6.);
                c.line_to(10., 12.);
                c.move_to(10., 14.);
                c.line_to(10., 15.);
            }
        }
        let _ = c.stroke();
    });
    icon
}

fn panel(title: &str) -> gtk::Box {
    let b = crate::gloss_card::column(10);
    b.add_css_class("gs-aurelia-panel");
    b.set_hexpand(true);
    b.set_valign(gtk::Align::Start);
    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    heading.add_css_class("gs-aurelia-panel-heading");
    heading.append(&native_info_icon(if title.contains("Dernier") {
        "calendar"
    } else if title.contains("Comparaison") {
        "trend"
    } else if title.contains("Configuration") {
        "monitor"
    } else if title.contains("Résultats") {
        "gauge"
    } else {
        "chart"
    }));
    heading.append(&label(title, "gs-aurelia-panel-title"));
    b.append(&heading);
    b
}
fn color(id: &str, hardware: &str) -> &'static str {
    match id {
        "ram" => "gs-memory",
        "storage" => "gs-storage",
        _ => crate::hardware_colors::class(hardware),
    }
}
fn grouped(value: &str) -> String {
    let (integer, decimals) = value.split_once('.').unwrap_or((value, ""));
    let mut out = String::new();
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
fn points(value: Option<f64>) -> String {
    value
        .filter(|v| v.is_finite() && *v > 0.)
        .map(|v| grouped(&format!("{v:.2}")))
        .unwrap_or_else(|| "—".into())
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Scores,
    Workspace,
    ResultPair,
    Header,
    Footer,
}
fn positions(layout: Layout, width: i32) -> Vec<(i32, i32, i32)> {
    match layout {
        Layout::Scores if width >= 1150 => {
            vec![(0, 0, 3), (3, 0, 2), (5, 0, 2), (7, 0, 2), (9, 0, 2)]
        }
        Layout::Scores if width >= 1040 => {
            vec![(0, 0, 4), (0, 1, 1), (1, 1, 1), (2, 1, 1), (3, 1, 1)]
        }
        Layout::Scores => vec![(0, 0, 2), (0, 1, 1), (1, 1, 1), (0, 2, 1), (1, 2, 1)],
        Layout::Workspace if width >= 1200 => vec![(0, 0, 3), (3, 0, 1)],
        Layout::Workspace => vec![(0, 0, 1), (0, 1, 1)],
        Layout::ResultPair if width >= 850 => vec![(0, 0, 3), (3, 0, 2)],
        Layout::ResultPair => vec![(0, 0, 1), (0, 1, 1)],
        Layout::Footer if width >= 1250 => vec![(0, 0, 7), (7, 0, 5)],
        Layout::Footer => vec![(0, 0, 1), (0, 1, 1)],
        Layout::Header if width >= 1250 => vec![(0, 0, 1), (1, 0, 1)],
        Layout::Header => vec![(0, 0, 1), (0, 1, 1)],
    }
}
// Reparent only at breakpoints, never during ordinary monitoring updates.
fn responsive(children: Vec<gtk::Widget>, layout: Layout) -> gtk::Grid {
    let grid = gtk::Grid::new();
    grid.set_column_homogeneous(true);
    grid.set_column_spacing(18);
    grid.set_row_spacing(18);
    grid.set_hexpand(true);
    for (child, (x, y, span)) in children.iter().zip(positions(layout, 1600)) {
        grid.attach(child, x, y, span, 1);
    }
    let previous = std::cell::RefCell::new(positions(layout, 1600));
    grid.add_tick_callback(move |grid, _| {
        // The grid can temporarily exceed its viewport while still arranged in
        // wide columns. Use the real window boundary to break that feedback.
        let available = grid
            .root()
            .and_then(|root| root.downcast::<gtk::Window>().ok())
            .and_then(|window| {
                grid.compute_bounds(&window)
                    .map(|bounds| window.width() - bounds.x().round() as i32 - 38)
            })
            .unwrap_or_else(|| grid.width());
        let next = positions(layout, available);
        if grid.width() > 0 && next != *previous.borrow() {
            for child in &children {
                grid.remove(child);
            }
            for (child, (x, y, span)) in children.iter().zip(&next) {
                grid.attach(child, *x, *y, *span, 1);
            }
            *previous.borrow_mut() = next;
        }
        gtk::glib::ControlFlow::Continue
    });
    grid
}
pub fn header(title: &gtk::Box, actions: &gtk::FlowBox) -> gtk::Grid {
    responsive(
        vec![title.clone().upcast(), actions.clone().upcast()],
        Layout::Header,
    )
}
fn icon(id: &str) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_valign(gtk::Align::Center);
    area.set_halign(gtk::Align::Center);
    area.set_content_width(32);
    area.set_content_height(32);
    let id = id.to_owned();
    area.set_draw_func(move |widget, c, w, h| {
        let color = widget.color();
        c.set_source_rgba(
            color.red().into(),
            color.green().into(),
            color.blue().into(),
            color.alpha().into(),
        );
        c.scale(w as f64 / 32., h as f64 / 32.);
        c.set_line_width(1.8);
        match id.as_str() {
            "gpu" => {
                c.rectangle(2., 6., 28., 20.);
                c.set_source_rgba(
                    color.red().into(),
                    color.green().into(),
                    color.blue().into(),
                    0.2,
                );
                let _ = c.fill_preserve();
                c.set_source_rgba(
                    color.red().into(),
                    color.green().into(),
                    color.blue().into(),
                    1.,
                );
                c.set_line_width(2.3);
                let _ = c.stroke();
                c.select_font_face(
                    "Sans",
                    gtk::cairo::FontSlant::Normal,
                    gtk::cairo::FontWeight::Bold,
                );
                c.set_font_size(8.);
                c.move_to(5., 19.);
                let _ = c.show_text("GPU");
            }
            "cpu" => {
                c.rectangle(7., 7., 18., 18.);
                c.set_source_rgba(
                    color.red().into(),
                    color.green().into(),
                    color.blue().into(),
                    0.2,
                );
                let _ = c.fill_preserve();
                c.set_source_rgba(
                    color.red().into(),
                    color.green().into(),
                    color.blue().into(),
                    1.,
                );
                let _ = c.stroke();
                c.rectangle(11., 11., 10., 10.);
                let _ = c.stroke();
                for p in [10., 16., 22.] {
                    c.move_to(p, 3.);
                    c.line_to(p, 7.);
                    c.move_to(p, 25.);
                    c.line_to(p, 29.);
                    c.move_to(3., p);
                    c.line_to(7., p);
                    c.move_to(25., p);
                    c.line_to(29., p);
                }
                let _ = c.stroke();
            }
            "ram" => {
                c.rectangle(3., 8., 26., 16.);
                let _ = c.stroke();
                for p in [7., 13., 19.] {
                    c.rectangle(p, 12., 4., 7.);
                }
                let _ = c.stroke();
                for p in [6., 11., 16., 21., 26.] {
                    c.move_to(p, 24.);
                    c.line_to(p, 28.);
                }
                let _ = c.stroke();
            }
            "cache" => {
                c.rectangle(6., 6., 20., 20.);
                let _ = c.stroke();
                for p in [11., 16., 21.] {
                    c.move_to(9., p);
                    c.line_to(23., p);
                }
                for p in [11., 16., 21.] {
                    c.move_to(p, 2.);
                    c.line_to(p, 6.);
                    c.move_to(p, 26.);
                    c.line_to(p, 30.);
                }
                let _ = c.stroke();
            }
            "storage" => {
                c.rectangle(5., 4., 22., 24.);
                let _ = c.stroke();
                c.move_to(5., 21.);
                c.line_to(27., 21.);
                let _ = c.stroke();
                c.arc(22., 25., 1., 0., std::f64::consts::TAU);
                let _ = c.fill();
            }
            _ => {
                // Laurel wreath, gold gradient (global score).
                let gold = gtk::cairo::LinearGradient::new(0., 2., 0., 30.);
                gold.add_color_stop_rgb(0., 1., 0.88, 0.42);
                gold.add_color_stop_rgb(0.55, 1., 0.72, 0.12);
                gold.add_color_stop_rgb(1., 0.86, 0.47, 0.03);
                let _ = c.set_source(&gold);
                c.set_line_width(1.5);
                for side in [-1., 1.] {
                    c.move_to(16., 29.);
                    c.curve_to(16. + side * 13., 26., 16. + side * 14., 12., 16. + side * 8., 3.);
                    let _ = c.stroke();
                    for (x, y, angle, size) in [
                        (7.5, 25.5, 1.1, 4.4),
                        (4.2, 20.5, 0.55, 4.6),
                        (3.4, 14.8, 0.1, 4.6),
                        (4.6, 9.4, -0.35, 4.3),
                        (7.6, 5.2, -0.75, 3.8),
                        (11.2, 2.8, -1.1, 3.0),
                    ] {
                        let _ = c.save();
                        c.translate(if side < 0. { x } else { 32. - x }, y);
                        c.rotate(angle * side);
                        c.move_to(0., -size);
                        c.curve_to(size * 0.85, -size * 0.3, size * 0.85, size * 0.4, 0., size);
                        c.curve_to(-size * 0.7, size * 0.3, -size * 0.7, -size * 0.3, 0., -size);
                        let _ = c.fill();
                        let _ = c.restore();
                    }
                }
                c.move_to(16., 9.);
                for i in 1..=10 {
                    let a = i as f64 * std::f64::consts::PI / 5. - std::f64::consts::FRAC_PI_2;
                    let r = if i % 2 == 0 { 4.6 } else { 2. };
                    c.line_to(16. + r * a.cos(), 13.6 + r * a.sin());
                }
                c.close_path();
                let _ = c.fill();
            }
        }
    });
    area
}
fn valid_index(current: f64, reference: f64) -> Option<f64> {
    let value = 100. * (current / reference);
    (current > 0. && reference > 0. && value.is_finite() && value > 0.).then_some(value)
}
fn reference_scale(r: Option<&SystemResult>) -> f64 {
    let maximum = r
        .map(|r| {
            r.categories
                .iter()
                .filter(|c| ["cpu", "gpu", "ram", "storage"].contains(&c.id.as_str()))
                .flat_map(|c| c.measures.iter().filter_map(|m| m.reference_index))
                .chain(
                    r.previous_points
                        .values()
                        .filter_map(|(a, b)| valid_index(*b, *a)),
                )
                .fold(125., f64::max)
        })
        .unwrap_or(125.);
    ((maximum / 25.).ceil() * 25.).min(f64::MAX)
}
fn rounded(c: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64) {
    let r = (h / 2.).min(w / 2.).max(0.);
    c.new_sub_path();
    c.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.);
    c.arc(x + w - r, y + h - r, r, 0., std::f64::consts::FRAC_PI_2);
    c.arc(
        x + r,
        y + h - r,
        r,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
    );
    c.arc(
        x + r,
        y + r,
        r,
        std::f64::consts::PI,
        3. * std::f64::consts::FRAC_PI_2,
    );
    c.close_path();
}
fn reference_bar(index: Option<f64>, maximum: f64, uncertain: bool) -> gtk::DrawingArea {
    let bar = gtk::DrawingArea::new();
    bar.add_css_class("gs-aurelia-reference-bar");
    bar.set_content_height(14);
    bar.set_width_request(84);
    bar.set_hexpand(true);
    bar.set_valign(gtk::Align::Center);
    bar.set_tooltip_text(Some(
        &index
            .map(|v| {
                format!(
                    "Indice {v:.2} · référence A = 100 · échelle 0–{maximum:.0}{}",
                    if uncertain { " · À confirmer" } else { "" }
                )
            })
            .unwrap_or_else(|| {
                "Aucune référence compatible ; barre indisponible, pas un score zéro".into()
            }),
    ));
    bar.set_draw_func(move |_, c, w, h| {
        let w = w as f64;
        let h = (h as f64).min(14.);
        let track = gtk::cairo::LinearGradient::new(0., 0., 0., h);
        track.add_color_stop_rgb(0., 0.19, 0.22, 0.25);
        track.add_color_stop_rgb(0.5, 0.35, 0.39, 0.42);
        track.add_color_stop_rgb(1., 0.18, 0.21, 0.23);
        let _ = c.set_source(&track);
        rounded(c, 0., 0., w, h);
        let _ = c.fill();
        if let Some(value) = index {
            let gradient = gtk::cairo::LinearGradient::new(0., 0., 0., h);
            if value < 100. || uncertain {
                gradient.add_color_stop_rgb(0., 1., 0.91, 0.34);
                gradient.add_color_stop_rgb(0.45, 1., 0.84, 0.03);
                gradient.add_color_stop_rgb(1., 0.84, 0.56, 0.01);
            } else {
                gradient.add_color_stop_rgb(0., 0.25, 1., 0.39);
                gradient.add_color_stop_rgb(0.45, 0.05, 0.94, 0.2);
                gradient.add_color_stop_rgb(1., 0., 0.62, 0.12);
            }
            let _ = c.set_source(&gradient);
            rounded(c, 0., 0., w * (value / maximum).clamp(0., 1.), h);
            let _ = c.fill();
            let x = w * 100. / maximum;
            c.set_source_rgba(1., 1., 1., 0.92);
            c.set_line_width(1.5);
            c.move_to(x, 0.);
            c.line_to(x, h);
            let _ = c.stroke();
        } else {
            c.set_source_rgba(0.7, 0.75, 0.8, 0.25);
            c.move_to(w / 2. - 3., h / 2.);
            c.line_to(w / 2. + 3., h / 2.);
            let _ = c.stroke();
        }
    });
    bar
}

use gameshift_system_bench::system::scoring::abp;
fn abp_text(value: Option<f64>) -> String {
    value
        .filter(|v| v.is_finite() && *v > 0.)
        .map(|v| grouped(&format!("{v:.0}")))
        .unwrap_or_else(|| "—".into())
}
fn category_rgb(id: &str) -> (f64, f64, f64) {
    match id {
        "cpu" => (0.13, 0.55, 1.),
        "gpu" => (1., 0.24, 0.27),
        "ram" => (0.66, 0.36, 1.),
        "storage" => (0.15, 0.88, 0.38),
        _ => (1., 0.6, 0.1),
    }
}
/// Filled share of a bar; `None` draws an empty track, never a zero score.
fn fill_bar(fraction: Option<f64>, rgb: (f64, f64, f64), height: i32) -> gtk::DrawingArea {
    let bar = gtk::DrawingArea::new();
    bar.add_css_class("gs-aurelia-reference-bar");
    bar.set_content_height(height);
    bar.set_width_request(84);
    bar.set_hexpand(true);
    bar.set_valign(gtk::Align::Center);
    bar.set_draw_func(move |_, c, w, h| {
        let w = w as f64;
        let h = (h as f64).min(height as f64);
        c.set_source_rgb(0.22, 0.25, 0.29);
        rounded(c, 0., 0., w, h);
        let _ = c.fill();
        if let Some(fraction) = fraction.filter(|f| f.is_finite() && *f > 0.) {
            let (r, g, b) = rgb;
            let gradient = gtk::cairo::LinearGradient::new(0., 0., 0., h);
            gradient.add_color_stop_rgb(0., (r * 1.15).min(1.), (g * 1.15).min(1.), (b * 1.15).min(1.));
            gradient.add_color_stop_rgb(1., r * 0.8, g * 0.8, b * 0.8);
            let _ = c.set_source(&gradient);
            rounded(c, 0., 0., (w * fraction.clamp(0., 1.)).max(h), h);
            let _ = c.fill();
        }
    });
    bar
}
fn percent_rgb(percent: f64) -> (f64, f64, f64) {
    if percent >= 85. {
        (0.13, 0.86, 0.38)
    } else if percent >= 60. {
        (0.98, 0.82, 0.16)
    } else {
        (1., 0.36, 0.3)
    }
}
fn score_card(id: &str, name: &str, r: Option<&SystemResult>) -> gtk::Box {
    let global = id == "global";
    let card = crate::gloss_card::column(10);
    card.add_css_class("gs-aurelia-score-card");
    card.set_hexpand(true);
    card.add_css_class(if global {
        "gs-aurelia-global"
    } else {
        "gs-aurelia-category"
    });
    if !global {
        card.add_css_class(&format!("gs-cat-{id}"));
    }
    let hardware = r
        .and_then(|r| r.hardware.get(id))
        .map(String::as_str)
        .unwrap_or("Matériel non enregistré");
    let value = r.and_then(|r| {
        if global {
            r.abp.global
        } else {
            r.abp.categories.get(id).copied().flatten()
        }
    });
    let row = gtk::Box::new(gtk::Orientation::Horizontal, if global { 18 } else { 16 });
    let symbol = icon(id);
    symbol.set_content_width(if global { 76 } else { 46 });
    symbol.set_content_height(if global { 76 } else { 46 });
    symbol.add_css_class("gs-hardware-accent");
    row.append(&symbol);
    let content = column(2);
    content.set_hexpand(true);
    content.set_valign(gtk::Align::Center);
    let title = label(name, "gs-aurelia-score-heading");
    if global {
        title.set_xalign(0.5);
    }
    content.append(&title);
    let score = label(
        &abp_text(value),
        if global {
            "gs-aurelia-global-number"
        } else {
            "gs-aurelia-category-number"
        },
    );
    score.set_wrap(false);
    score.set_ellipsize(gtk::pango::EllipsizeMode::End);
    if global {
        score.set_xalign(0.5);
    }
    content.append(&score);
    if global {
        let unit = label("Points Aurelia", "gs-aurelia-unit");
        unit.set_xalign(0.5);
        content.append(&unit);
        if value.is_none() {
            let message = label(
                if r.is_some() {
                    "CPU, GPU, mémoire et stockage requis"
                } else {
                    "En attente du premier résultat"
                },
                "gs-aurelia-muted",
            );
            message.set_xalign(0.5);
            content.append(&message);
        } else if abp::PROVISIONAL {
            let note = label("Référence stockage provisoire", "gs-aurelia-muted");
            note.set_xalign(0.5);
            content.append(&note);
        }
    }
    row.append(&content);
    card.append(&row);
    if !global {
        card.append(&fill_bar(
            value.map(|v| v / (abp::BASE * 1.5)),
            category_rgb(id),
            12,
        ));
        let state = r
            .and_then(|r| r.categories.iter().find(|c| c.id == id))
            .map(|c| c.state.clone())
            .unwrap_or_else(|| "Non testé".into());
        card.set_tooltip_text(Some(&format!(
            "{hardware}\n{}",
            value
                .map(|v| format!("{} points · {:.0} % de la machine de référence", abp_text(Some(v)), 100. * v / abp::BASE))
                .unwrap_or(state)
        )));
    } else {
        card.set_tooltip_text(Some(&abp::method()));
    }
    card
}
pub fn empty(root: &gtk::Box) {
    compose(root, None);
}
pub fn render(root: &gtk::Box, r: &SystemResult) {
    compose(root, Some(r));
}
fn compose(root: &gtk::Box, r: Option<&SystemResult>) {
    while let Some(child) = root.first_child() {
        root.remove(&child);
    }
    root.set_spacing(12);
    let cards = [
        ("global", "Score global"),
        ("cpu", "CPU"),
        ("gpu", "GPU"),
        ("ram", "Mémoire"),
        ("storage", "Stockage"),
    ]
    .into_iter()
    .map(|(id, name)| score_card(id, name, r).upcast())
    .collect();
    root.append(&responsive(cards, Layout::Scores));
    let tests = tests(r);
    let graphs = column(16);
    graphs.set_valign(gtk::Align::Start);
    graphs.append(&radar_sized(r, 185));
    graphs.append(&fps(r.map(|r| r.fps.as_slice()).unwrap_or(&[])));
    graphs.append(&storage_panel(r, 110));
    let side = column(16);
    side.set_valign(gtk::Align::Start);
    side.append(&latest(r));
    side.append(&comparison(r));
    let tabs = gtk::Stack::new();
    tabs.set_vhomogeneous(false);
    tabs.set_hhomogeneous(false);
    let switcher = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    switcher.add_css_class("gs-aurelia-view-tabs");
    switcher.set_halign(gtk::Align::Start);
    let mut group: Option<gtk::ToggleButton> = None;
    for (page, title, symbol) in [
        ("summary", "Résumé", "gs-bars"),
        ("details", "Détails", "gs-list"),
        ("graphs", "Graphiques", "gs-trend"),
        ("comparison", "Comparaison", "gs-compare"),
    ] {
        let button = gtk::ToggleButton::new();
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        content.append(&crate::overview::icon(symbol, 20));
        content.append(&gtk::Label::new(Some(title)));
        button.set_child(Some(&content));
        button.set_group(group.as_ref());
        if group.is_none() {
            button.set_active(true);
            group = Some(button.clone());
        }
        let weak = tabs.downgrade();
        button.connect_toggled(move |button| {
            if let (true, Some(tabs)) = (button.is_active(), weak.upgrade()) {
                tabs.set_visible_child_name(page);
            }
        });
        switcher.append(&button);
    }
    let views = column(12);
    views.append(&switcher);
    views.append(&tabs);
    tabs.add_titled(
        &responsive(vec![tests.upcast(), graphs.upcast()], Layout::ResultPair),
        Some("summary"),
        "Résumé",
    );
    let details = column(12);
    if let Some(r) = r {
        crate::aurelia_results::render_system_details(&details, r);
        details.append(&label(&abp::method(), "gs-aurelia-caption"));
    } else {
        details.append(&label(
            "Les détails apparaîtront après un benchmark.",
            "gs-aurelia-muted",
        ));
    }
    tabs.add_titled(&details, Some("details"), "Détails");
    let plots = responsive(
        vec![
            radar_sized(r, 260).upcast(),
            fps_sized(r.map(|r| r.fps.as_slice()).unwrap_or(&[]), 300).upcast(),
        ],
        Layout::Header,
    );
    let plots = {
        let all = column(18);
        all.append(&plots);
        all.append(&storage_panel(r, 220));
        all
    };
    tabs.add_titled(&plots, Some("graphs"), "Graphiques");
    let compare = column(16);
    compare.append(&comparison(r));
    let history = gtk::Button::with_label("Choisir les résultats à comparer…");
    history.set_halign(gtk::Align::Start);
    history.connect_clicked(|button| {
        if let Some(root) = button
            .root()
            .and_then(|root| root.downcast::<gtk::Window>().ok())
        {
            crate::benchmark::navigate(root.upcast_ref(), "history");
        }
    });
    compare.append(&history);
    tabs.add_titled(&compare, Some("comparison"), "Comparaison");
    root.append(&responsive(
        vec![views.upcast(), side.upcast()],
        Layout::Workspace,
    ));
    let config = panel("Configuration testée");
    if let Some(r) = r {
        let pairs = |rows: Vec<(String, String)>| {
            let grid = gtk::Grid::new();
            grid.set_column_spacing(10);
            grid.set_row_spacing(6);
            for (i, (name, value)) in rows.into_iter().enumerate() {
                grid.attach(&label(&name, "gs-aurelia-caption"), 0, i as i32, 1, 1);
                grid.attach(&label(":", "gs-aurelia-caption"), 1, i as i32, 1, 1);
                let text = label(&value, "gs-aurelia-caption");
                text.set_wrap(false);
                text.set_hexpand(true);
                text.set_ellipsize(gtk::pango::EllipsizeMode::End);
                text.set_tooltip_text(Some(&value));
                grid.attach(&text, 2, i as i32, 1, 1);
            }
            grid
        };
        let hardware = pairs(
            [("cpu", "CPU"), ("gpu", "GPU"), ("ram", "RAM"), ("storage", "Stockage")]
                .into_iter()
                .map(|(id, name)| (name.to_owned(), r.hardware[id].clone()))
                .collect(),
        );
        hardware.add_css_class("gs-aurelia-config-column");
        let software = pairs(r.configuration.clone());
        config.set_tooltip_text(Some(&r.metadata));
        let columns = gtk::Box::new(gtk::Orientation::Horizontal, 24);
        columns.append(&hardware);
        columns.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        columns.append(&software);
        config.append(&columns);
    } else {
        config.append(&label(
            "Le matériel et les conditions du résultat apparaîtront ici.",
            "gs-aurelia-muted",
        ));
    }
    let actions = gtk::FlowBox::new();
    actions.set_selection_mode(gtk::SelectionMode::None);
    actions.set_max_children_per_line(3);
    actions.set_column_spacing(12);
    actions.set_row_spacing(8);
    actions.set_valign(gtk::Align::Center);
    let saved = icon_button("gs-bookmark", if r.is_some() {
        "Enregistré"
    } else {
        "Enregistrement auto"
    });
    saved.set_sensitive(false);
    saved.add_css_class("gs-aurelia-saved");
    saved.set_tooltip_text(Some(
        "Les résultats sont conservés automatiquement, indépendamment de l’export.",
    ));
    actions.insert(&saved, -1);
    let export = icon_button("gs-export", "Exporter…");
    export.set_sensitive(r.is_some());
    export.connect_clicked(|button| {
        if let Some(window) = button.root().and_then(|r| r.downcast::<gtk::Window>().ok()) {
            if let Some(export) =
                crate::benchmark::named_widget(window.upcast_ref(), "aurelia-export-result")
                    .and_then(|w| w.downcast::<gtk::Button>().ok())
            {
                export.emit_clicked();
            }
        }
    });
    actions.insert(&export, -1);
    let history = history_button("Voir l’historique");
    history.set_child(Some(&icon_label("gs-bars", "Voir l’historique")));
    actions.insert(&history, -1);
    root.append(&responsive(
        vec![config.upcast(), actions.upcast()],
        Layout::Footer,
    ));
}
/// Summary rows: (category, label, measure id prefix, unit).
const TEST_ROWS: [(&str, &str, &str, &str); 9] = [
    ("cpu", "CPU monocœur", "cpu/single/", "étapes/s"),
    ("cpu", "CPU multicœur", "cpu/multi_sustained/", "étapes/s"),
    ("gpu", "GPU rasterisation (1080p)", "gpu/raster", "images/s"),
    ("ram", "Mémoire (lecture)", "ram/read/", "Go/s logiques"),
    ("ram", "Mémoire (écriture)", "ram/write/", "Go/s logiques"),
    ("ram", "Mémoire (copie)", "ram/copy/", "Go/s logiques"),
    ("cache", "Cache (latence)", "cache/dependent/33554432", "accès/s"),
    ("storage", "Stockage (lecture)", "storage/read", "Go/s"),
    ("storage", "Stockage (écriture)", "storage/write", "Go/s"),
];
fn tests(r: Option<&SystemResult>) -> gtk::Box {
    let p = panel("Résultats par test");
    p.set_vexpand(false);
    for (category, name, prefix, unit) in TEST_ROWS {
        let measure = r.and_then(|r| {
            r.categories
                .iter()
                .find(|c| c.id == category)
                .and_then(|c| c.measures.iter().find(|m| m.id.starts_with(prefix) && m.unit == unit))
        });
        let percent = measure
            .and_then(|m| r.and_then(|r| r.abp.tests.get(&m.id)))
            .map(|points| 100. * points / abp::BASE);
        let threads = measure
            .filter(|_| category == "cpu" && prefix.contains("multi"))
            .and_then(|m| m.id.rsplit('/').next())
            .map(|n| format!("{name} ({n}T)"));
        let row = test_row(
            category,
            threads.as_deref().unwrap_or(name),
            &measure
                .map(|m| measure_text(m.value, &m.unit))
                .unwrap_or_else(|| "—".into()),
            percent,
        );
        if let Some(m) = measure {
            let ceiling = r
                .and_then(|r| r.storage.as_ref())
                .and_then(|s| s.ceiling)
                .filter(|_| category == "storage")
                .map(|c| {
                    format!(
                        " · {:.0} % du plafond de l’interface ({})",
                        100. * m.value / c,
                        measure_text(c, "Go/s")
                    )
                })
                .unwrap_or_default();
            row.set_tooltip_text(Some(&format!(
                "{} · CV {:.2} %{} · {} % de la machine de référence{ceiling}",
                m.name,
                m.variation,
                if m.uncertain { " · À confirmer" } else { "" },
                percent.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into())
            )));
        }
        p.append(&row);
    }
    p
}
fn measure_text(value: f64, unit: &str) -> String {
    if !value.is_finite() || value <= 0. {
        return "—".into();
    }
    match unit {
        "étapes/s" => format!("{} étapes/s", grouped(&format!("{value:.0}"))),
        "images/s" => format!("{} FPS", grouped(&format!("{value:.0}"))),
        "accès/s" => format!("{} ns", grouped(&format!("{:.1}", 1e9 / value))),
        "Go/s" => format!("{} Go/s", grouped(&format!("{value:.2}"))),
        "Go/s logiques" => format!("{} Go/s", grouped(&format!("{value:.1}"))),
        other => format!("{} {other}", grouped(&format!("{value:.2}"))),
    }
}
fn test_row(id: &str, name: &str, value: &str, percent: Option<f64>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    row.add_css_class("gs-aurelia-test-row");
    row.add_css_class(&format!("gs-cat-{id}"));
    let symbol = icon(id);
    symbol.set_content_width(24);
    symbol.set_content_height(24);
    symbol.add_css_class("gs-hardware-accent");
    row.append(&symbol);
    let title = label(name, "gs-aurelia-caption");
    title.set_width_chars(4);
    title.set_wrap(false);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.set_hexpand(true);
    title.set_tooltip_text(Some(name));
    row.append(&title);
    let value = label(value, "gs-aurelia-measure-value");
    value.set_wrap(false);
    value.set_width_chars(13);
    value.set_xalign(1.);
    row.append(&value);
    let bar = fill_bar(
        percent.map(|v| v / 100.),
        percent.map(percent_rgb).unwrap_or((0.5, 0.5, 0.5)),
        12,
    );
    bar.set_width_request(150);
    row.append(&bar);
    let number = label(
        &percent
            .map(|v| format!("{v:.0} %"))
            .unwrap_or_else(|| "—".into()),
        "gs-aurelia-measure-value",
    );
    number.set_width_chars(6);
    number.set_xalign(1.);
    row.append(&number);
    row
}
fn icon_label(symbol: &str, title: &str) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    content.set_halign(gtk::Align::Center);
    content.append(&crate::overview::icon(symbol, 22));
    content.append(&gtk::Label::new(Some(title)));
    content
}
fn icon_button(symbol: &str, title: &str) -> gtk::Button {
    let button = gtk::Button::new();
    button.set_child(Some(&icon_label(symbol, title)));
    button
}
fn history_button(title: &str) -> gtk::Button {
    let button = gtk::Button::with_label(title);
    button.connect_clicked(|button| {
        if let Some(window) = button.root().and_then(|r| r.downcast::<gtk::Window>().ok()) {
            crate::benchmark::navigate(window.upcast_ref(), "history");
        }
    });
    button
}
fn info_row(kind: &str, text: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.append(&native_info_icon(kind));
    row.append(&label(text, "gs-aurelia-caption"));
    row
}
fn duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0. {
        return "—".into();
    }
    if seconds < 60. {
        return format!("{seconds:.1} s").replace('.', ",");
    }
    let seconds = seconds.round() as u64;
    format!("{} min {:02} s", seconds / 60, seconds % 60)
}
fn latest(r: Option<&SystemResult>) -> gtk::Box {
    let p = panel("Dernier résultat");
    p.add_css_class("gs-aurelia-latest");
    p.set_spacing(8);
    p.append(&info_row(
        "calendar",
        r.map(|r| r.date.as_str())
            .unwrap_or("Aucune session enregistrée"),
    ));
    let badge = info_row(
        if r.is_some_and(|r| r.completed) {
            "check"
        } else {
            "shield"
        },
        r.map(|r| {
            if r.completed {
                "Test terminé"
            } else {
                "Résultat partiel"
            }
        })
        .unwrap_or("Non testé"),
    );
    badge.add_css_class("gs-result-badge");
    badge.add_css_class(if r.is_some_and(|r| r.completed) {
        "success"
    } else if r.is_some() {
        "warning"
    } else {
        "unavailable"
    });
    badge.set_halign(gtk::Align::Start);
    p.append(&badge);
    p.append(&info_row(
        "clock",
        &format!(
            "Durée : {}",
            r.map(|r| duration(r.duration_seconds))
                .unwrap_or_else(|| "—".into())
        ),
    ));
    let protocol = r
        .map(|r| match r.protocol.as_str() {
            "aurelia-system-v3-storage" => format!("{} · système v3", abp::VERSION),
            "aurelia-system-v2" => format!("{} · système v2", abp::VERSION),
            other => other.to_owned(),
        })
        .unwrap_or_else(|| "—".into());
    let row = info_row("protocol", &format!("Protocole : {protocol}"));
    row.set_tooltip_text(r.map(|r| r.protocol.as_str()));
    p.append(&row);
    if let Some(r) = r {
        p.set_tooltip_text(Some(&r.status));
    }
    p
}
fn comparison(r: Option<&SystemResult>) -> gtk::Box {
    let p = panel("Comparaison rapide");
    p.set_spacing(6);
    let reference = history_button(
        &r.and_then(|r| r.reference_date.as_ref().or(r.reference.as_ref()))
            .map(|name| format!("vs. {name}  ⌄"))
            .unwrap_or_else(|| "Choisir une référence  ⌄".into()),
    );
    reference.set_tooltip_text(Some("Choisir les résultats A et B dans l’historique"));
    if let Some(label) = reference
        .child()
        .and_then(|w| w.downcast::<gtk::Label>().ok())
    {
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars(28);
    }
    p.append(&reference);
    if let Some((a, b)) = r.and_then(|r| r.previous_abp.get("global")) {
        let gain = label(
            &format!(
                "{}{:+.1} %",
                if r.is_some_and(|r| r.categories.iter().any(|c| c.uncertain)) {
                    "≈ "
                } else {
                    ""
                },
                100. * (b / a - 1.)
            )
            .replace('.', ","),
            "gs-aurelia-comparison-number",
        );
        gain.add_css_class(if b >= a { "gs-positive" } else { "gs-negative" });
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let trend = crate::overview::icon("gs-trend", 34);
        trend.add_css_class(if b >= a { "gs-positive" } else { "gs-negative" });
        row.append(&trend);
        row.append(&gain);
        let delta = label(
            &format!("({}{} pts)", if b >= a { "+" } else { "−" }, grouped(&format!("{:.0}", (b - a).abs()))),
            "gs-aurelia-caption",
        );
        delta.set_hexpand(true);
        delta.set_xalign(1.);
        delta.set_valign(gtk::Align::End);
        row.append(&delta);
        p.append(&row);
    } else if let Some(r) = r.filter(|r| r.reference_date.is_some() || r.reference.is_some()) {
        let partial = !r.previous_abp.is_empty();
        let title = label(
            if partial { "Global indisponible" } else { "Référence incompatible" },
            "gs-aurelia-measure-value",
        );
        title.add_css_class("gs-aurelia-warning");
        p.append(&title);
        let why = label(
            if partial {
                "Certaines catégories ne sont pas comparables ; le score global exige les quatre."
            } else {
                "Moteur, protocole ou charges de travail différents : aucune catégorie n’est comparable. Choisissez un résultat obtenu avec la même version d’Aurelia."
            },
            "gs-aurelia-muted",
        );
        why.set_wrap(true);
        p.append(&why);
    } else {
        p.append(&label("—", "gs-aurelia-comparison-number"));
    }
    let has_reference = r.is_some_and(|r| r.reference_date.is_some() || r.reference.is_some());
    for (id, name) in [
        ("cpu", "CPU"),
        ("gpu", "GPU"),
        ("ram", "Mémoire"),
        ("storage", "Stockage"),
    ] {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.add_css_class("gs-aurelia-comparison-row");
        let title = label(name, "gs-aurelia-caption");
        title.set_hexpand(true);
        row.append(&title);
        let pair = r.and_then(|r| r.previous_abp.get(id));
        let value = label(
            &pair
                .map(|(a, b)| format!("{:+.1} %", 100. * (b / a - 1.)).replace('.', ","))
                .unwrap_or_else(|| if has_reference { "Incomparable".into() } else { "—".into() }),
            "gs-aurelia-measure-value",
        );
        if pair.is_none() && has_reference {
            value.add_css_class("gs-aurelia-muted");
        }
        if let Some((a, b)) = pair {
            value.add_css_class(if b >= a { "gs-positive" } else { "gs-negative" });
            row.set_tooltip_text(Some(&format!(
                "{} → {} points ABP",
                abp_text(Some(*a)),
                abp_text(Some(*b))
            )));
        }
        row.append(&value);
        p.append(&row);
    }
    if r.is_some_and(|r| r.categories.iter().any(|c| c.uncertain)) {
        p.set_tooltip_text(Some("Mesures ou écarts à confirmer ; les réserves de variabilité et la méthode restent disponibles dans Détails."));
    }
    p
}
fn unavailable(p: &gtk::Box, message: &str, height: i32) {
    let empty = label(message, "gs-aurelia-muted");
    empty.set_justify(gtk::Justification::Center);
    empty.set_xalign(0.5);
    empty.set_valign(gtk::Align::Center);
    empty.set_height_request(height);
    p.append(&empty);
}
fn radar(r: Option<&SystemResult>) -> gtk::Box {
    radar_sized(r, 150)
}
fn radar_sized(r: Option<&SystemResult>, height: i32) -> gtk::Box {
    let p = panel("Aperçu des performances");
    const AXES: [(&str, &str); 5] = [
        ("cpu", "CPU"),
        ("gpu", "GPU"),
        ("ram", "Mémoire"),
        ("storage", "Stockage"),
        ("cache", "Cache"),
    ];
    let values: Vec<Option<f64>> = AXES
        .iter()
        .map(|(id, _)| {
            r.and_then(|r| r.abp.categories.get(*id).copied().flatten())
                .map(|v| v / abp::BASE)
        })
        .collect();
    if values.iter().filter(|v| v.is_some()).count() < 3 {
        unavailable(&p, "Aperçu disponible après un benchmark\n(au moins trois catégories)", height - 30);
        return p;
    }
    let maximum = values.iter().flatten().copied().fold(1., f64::max) * 1.1;
    let area = gtk::DrawingArea::new();
    area.set_content_height(height);
    area.set_hexpand(true);
    area.set_draw_func(move |_, c, w, h| {
        let cx = w as f64 / 2.;
        let cy = h as f64 / 2. + 6.;
        let radius = (w.min(h) as f64 / 2. - 26.).max(1.);
        let xy = |i: usize, v: f64| {
            let a = i as f64 * std::f64::consts::TAU / 5. - std::f64::consts::FRAC_PI_2;
            (cx + radius * v / maximum * a.cos(), cy + radius * v / maximum * a.sin())
        };
        c.set_line_width(1.);
        for ring in 1..=4 {
            for i in 0..5 {
                let (x, y) = xy(i, maximum * ring as f64 / 4.);
                if i == 0 { c.move_to(x, y) } else { c.line_to(x, y) }
            }
            c.close_path();
            c.set_source_rgba(0.7, 0.75, 0.8, 0.2);
            let _ = c.stroke();
        }
        for i in 0..5 {
            c.move_to(cx, cy);
            let (x, y) = xy(i, maximum);
            c.line_to(x, y);
        }
        let _ = c.stroke();
        for (i, value) in values.iter().enumerate() {
            let (x, y) = xy(i, value.unwrap_or(0.));
            if i == 0 { c.move_to(x, y) } else { c.line_to(x, y) }
        }
        c.close_path();
        c.set_source_rgba(0.96, 0.58, 0.04, 0.55);
        let _ = c.fill_preserve();
        c.set_source_rgb(1., 0.62, 0.06);
        c.set_line_width(2.2);
        let _ = c.stroke();
        for (i, value) in values.iter().enumerate() {
            if let Some(v) = value {
                let (x, y) = xy(i, *v);
                c.arc(x, y, 3.6, 0., std::f64::consts::TAU);
                let _ = c.fill();
            }
        }
        c.select_font_face("Inter", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Normal);
        c.set_font_size(13.);
        c.set_source_rgb(0.92, 0.94, 0.96);
        for (i, (_, name)) in AXES.iter().enumerate() {
            let (x, y) = xy(i, maximum * 1.12);
            let tw = c.text_extents(name).map(|e| e.width()).unwrap_or(0.);
            let dx = match i { 1 | 2 => 0., 3 | 4 => -tw, _ => -tw / 2. };
            c.move_to((x + dx).clamp(2., w as f64 - tw - 2.), (y + 4.).clamp(14., h as f64 - 2.));
            let _ = c.show_text(name);
        }
    });
    p.append(&area);
    p.set_tooltip_text(Some(&format!(
        "Points ABP par catégorie, 10 000 = machine de référence ({})",
        abp::REFERENCE_MACHINE
    )));
    p
}
#[derive(Debug)]
struct FpsSummary {
    minimum: f64,
    maximum: f64,
    average: f64,
    upper: f64,
}
fn fps_summary(samples: &[f64]) -> Option<FpsSummary> {
    if samples.is_empty() || samples.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return None;
    }
    let minimum = samples.iter().copied().fold(f64::INFINITY, f64::min);
    let maximum = samples.iter().copied().fold(0., f64::max);
    // Equal frame work, unequal intervals: total frames / total seconds.
    let average = samples.len() as f64 / samples.iter().map(|v| 1. / v).sum::<f64>();
    let step = 10_f64.powf(maximum.log10().floor()) / 5.;
    let upper = (maximum * 1.05 / step).ceil() * step;
    if !upper.is_finite() || !average.is_finite() || average <= 0. {
        return None;
    }
    Some(FpsSummary {
        minimum,
        maximum,
        average,
        upper,
    })
}
/// Disk interface, share of its ceiling and temperature during the storage test.
fn storage_panel(r: Option<&SystemResult>, height: i32) -> gtk::Box {
    let p = panel("Stockage : interface et température");
    p.set_spacing(6);
    let Some(info) = r.and_then(|r| r.storage.clone()) else {
        unavailable(&p, "Interface et température enregistrées à partir du prochain benchmark", height / 2);
        return p;
    };
    let mut line = info.interface.clone();
    if let Some(c) = info.ceiling {
        line.push_str(&format!(" · plafond ≈ {}", measure_text(c, "Go/s")));
        let rate = |prefix: &str| {
            r.and_then(|r| r.categories.iter().find(|c| c.id == "storage"))
                .and_then(|c| c.measures.iter().find(|m| m.id.starts_with(prefix)))
                .map(|m| m.value)
        };
        if let (Some(read), Some(write)) = (rate("storage/read"), rate("storage/write")) {
            line.push_str(&format!(
                " · lecture {:.0} %, écriture {:.0} % du plafond",
                100. * read / c,
                100. * write / c
            ));
        }
    }
    let text = label(&line, "gs-aurelia-caption");
    text.set_wrap(true);
    p.append(&text);
    for warning in [&info.degraded, &info.stopped].into_iter().flatten() {
        let w = label(&format!("⚠ {warning}"), "gs-aurelia-caption");
        w.add_css_class("gs-aurelia-warning");
        w.set_wrap(true);
        p.append(&w);
    }
    if info.temperatures.is_empty() {
        unavailable(&p, "Aucun capteur de température exposé par ce disque", height / 2);
        return p;
    }
    let limit = info.limit;
    let samples = info.temperatures.clone();
    let seconds = samples.last().map(|s| s.0).unwrap_or(1.).max(1.);
    let hottest = samples.iter().map(|s| s.1).fold(f64::MIN, f64::max);
    let coolest = samples.iter().map(|s| s.1).fold(f64::MAX, f64::min);
    let upper = ((limit.unwrap_or(hottest).max(hottest) + 5.) / 10.).ceil() * 10.;
    let lower = ((coolest - 5.) / 10.).floor().max(0.) * 10.;
    p.append(&label(
        &format!(
            "Min {coolest:.0} °C · Max {hottest:.0} °C{}",
            limit
                .map(|l| format!(
                    " · arrêt à {l:.0} °C ({})",
                    info.limit_source.as_deref().unwrap_or("limite")
                ))
                .unwrap_or_default()
        ),
        "gs-aurelia-muted",
    ));
    let area = gtk::DrawingArea::new();
    area.set_content_height(height);
    area.set_hexpand(true);
    area.set_draw_func(move |_, c, w, h| {
        let left = 34.;
        let top = 8.;
        let width = (w as f64 - left - 10.).max(1.);
        let height = (h as f64 - top - 18.).max(1.);
        let y = |t: f64| top + height * (1. - (t - lower) / (upper - lower));
        c.set_font_size(10.);
        c.set_line_width(1.);
        let mut t = lower;
        while t <= upper + 0.1 {
            c.set_source_rgba(0.65, 0.7, 0.75, 0.18);
            c.move_to(left, y(t));
            c.line_to(left + width, y(t));
            let _ = c.stroke();
            c.set_source_rgb(0.75, 0.79, 0.83);
            c.move_to(2., y(t) + 4.);
            let _ = c.show_text(&format!("{t:.0}°"));
            t += 10.;
        }
        c.move_to(left, h as f64 - 3.);
        let _ = c.show_text("0 s");
        let end = format!("{seconds:.1} s").replace('.', ",");
        let tw = c.text_extents(&end).map(|e| e.width()).unwrap_or(0.);
        c.move_to(left + width - tw, h as f64 - 3.);
        let _ = c.show_text(&end);
        if let Some(l) = limit {
            c.set_source_rgba(1., 0.35, 0.3, 0.85);
            c.set_dash(&[5., 4.], 0.);
            c.move_to(left, y(l));
            c.line_to(left + width, y(l));
            let _ = c.stroke();
            c.set_dash(&[], 0.);
        }
        c.new_path();
        for (i, (s, t)) in samples.iter().enumerate() {
            let x = left + s / seconds * width;
            if i == 0 {
                c.move_to(x, y(*t));
            } else {
                c.line_to(x, y(*t));
            }
        }
        c.set_source_rgb(0.15, 0.88, 0.38);
        c.set_line_width(2.);
        let _ = c.stroke();
    });
    p.append(&area);
    p
}
fn fps(samples: &[f64]) -> gtk::Box {
    fps_sized(samples, 120)
}
fn fps_sized(samples: &[f64], height: i32) -> gtk::Box {
    let p = panel("Évolution des FPS (test GPU)");
    p.set_spacing(6);
    p.add_css_class("gs-aurelia-fps");
    let Some(summary) = fps_summary(samples) else {
        unavailable(&p, "Aucun échantillon GPU enregistré", height - 10);
        p.append(&label(
            "Rendu hors écran · pas la fréquence d’affichage",
            "gs-aurelia-muted",
        ));
        return p;
    };
    let statistics = format!(
        "Min {:.1} · Moy {:.1} · Max {:.1} FPS",
        summary.minimum, summary.average, summary.maximum
    )
    .replace('.', ",");
    let samples = samples.to_vec();
    let times = samples
        .iter()
        .scan(0., |elapsed, value| {
            *elapsed += 1. / value;
            Some(*elapsed)
        })
        .collect::<Vec<f64>>();
    let seconds = *times.last().unwrap_or(&1.);
    let area = gtk::DrawingArea::new();
    area.set_content_height(height);
    area.set_hexpand(true);
    area.set_draw_func(move |_, c, w, h| {
        let left = 42.;
        let top = 15.;
        let width = (w as f64 - left - 10.).max(1.);
        let height = (h as f64 - top - 8.).max(1.);
        c.set_font_size(10.);
        c.set_line_width(1.);
        for i in 0..=4 {
            let value = summary.upper * i as f64 / 4.;
            let y = top + height * (1. - value / summary.upper);
            c.set_source_rgba(0.65, 0.7, 0.75, 0.18);
            c.move_to(left, y);
            c.line_to(left + width, y);
            let _ = c.stroke();
            c.set_source_rgb(0.75, 0.79, 0.83);
            c.move_to(2., y + 4.);
            let _ = c.show_text(&format!("{value:.0}"));
        }
        let average = format!("Moy. : {:.0} FPS", summary.average);
        c.set_font_size(12.);
        c.set_source_rgb(0.9, 0.92, 0.95);
        let tw = c.text_extents(&average).map(|e| e.width()).unwrap_or(0.);
        c.move_to(left + width - tw, 10.);
        let _ = c.show_text(&average);
        let chunk = samples.len().div_ceil(width as usize).max(1);
        let path = |c: &gtk::cairo::Context| {
            for (i, part) in samples.chunks(chunk).enumerate() {
                let value = part.len() as f64 / part.iter().map(|v| 1. / v).sum::<f64>();
                let end = (i * chunk + part.len() - 1).min(times.len() - 1);
                let x = left + times[end] / seconds * width;
                let y = top + height * (1. - value / summary.upper);
                if i == 0 {
                    c.move_to(x, y);
                } else {
                    c.line_to(x, y);
                }
            }
        };
        c.new_path();
        path(c);
        c.line_to(left + width, top + height);
        c.line_to(left, top + height);
        c.close_path();
        let fill = gtk::cairo::LinearGradient::new(0., top, 0., top + height);
        fill.add_color_stop_rgba(0., 1., 0.53, 0.01, 0.45);
        fill.add_color_stop_rgba(1., 1., 0.43, 0., 0.035);
        let _ = c.set_source(&fill);
        let _ = c.fill();
        c.new_path();
        path(c);
        c.set_source_rgb(1., 0.64, 0.07);
        c.set_line_width(2.);
        let _ = c.stroke();
        c.set_line_width(1.);
        c.set_source_rgba(1., 0.62, 0.04, 0.65);
        for (i, part) in samples.chunks(chunk).enumerate() {
            let lo = part.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = part.iter().copied().fold(0., f64::max);
            let end = (i * chunk + part.len() - 1).min(times.len() - 1);
            let x = left + times[end] / seconds * width;
            c.move_to(x, top + height * (1. - hi / summary.upper));
            c.line_to(x, top + height * (1. - lo / summary.upper));
        }
        let _ = c.stroke();
    });
    p.append(&area);
    p.set_tooltip_text(Some(&format!("{statistics}\nRendu synthétique hors écran. Temps cumulé des intervalles CPU entre images ; aucun horodatage d’affichage physique. Pics min/max conservés.")));
    p
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_scale_is_explicit_and_has_no_artificial_ceiling() {
        assert_eq!(reference_scale(None), 125.);
        assert_eq!(valid_index(300., 100.), Some(300.));
        assert_eq!(valid_index(1., 0.), None);
        let mut s = crate::aurelia_results::system(
            &crate::aurelia_visual_tests::fixture_for_scale_test(),
            None,
            false,
        );
        s.previous_points.insert("cpu".into(), (100., 350.));
        assert_eq!(reference_scale(Some(&s)), 350.);
        assert_eq!(duration(132.), "2 min 12 s");
        assert_eq!(duration(f64::NAN), "—");
    }
    #[test]
    fn summary_units_keep_recorded_rates_and_convert_only_latency() {
        assert_eq!(measure_text(1838.49, "étapes/s"), "1\u{202f}838 étapes/s");
        assert_eq!(measure_text(60.4, "images/s"), "60 FPS");
        assert_eq!(measure_text(75.93, "Go/s logiques"), "75,9 Go/s");
        assert_eq!(measure_text(3.0, "Go/s"), "3,00 Go/s");
        assert_eq!(measure_text(1.836, "Go/s"), "1,84 Go/s");
        assert_eq!(measure_text(100_000_000., "accès/s"), "10,0 ns");
        assert_eq!(measure_text(f64::NAN, "images/s"), "—");
    }
    #[test]
    fn fps_average_uses_total_frame_time_and_scale_never_crops_peaks() {
        let s = fps_summary(&[50., 100.]).unwrap();
        assert!((s.average - 200. / 3.).abs() < 1e-9);
        assert_eq!(s.minimum, 50.);
        assert_eq!(s.maximum, 100.);
        assert!(s.upper >= s.maximum);
        assert!(fps_summary(&[]).is_none());
        assert!(fps_summary(&[f64::NAN]).is_none());
    }
    #[test]
    fn responsive_breakpoints_keep_every_card_and_use_one_column_when_narrow() {
        for width in [480, 800, 1100, 1600, 2200] {
            assert_eq!(positions(Layout::Scores, width).len(), 5);
            assert_eq!(positions(Layout::Workspace, width).len(), 2);
            assert_eq!(positions(Layout::ResultPair, width).len(), 2);
        }
        assert!(positions(Layout::Workspace, 600)
            .iter()
            .all(|(x, _, _)| *x == 0));
        assert_eq!(positions(Layout::Scores, 1600)[0].2, 3);
    }
}
