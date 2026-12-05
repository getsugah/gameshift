//! Line icons of the redesigned shell, drawn in a 24 × 24 box with the
//! current CSS colour. Returns false for names handled elsewhere.
use std::f64::consts::{PI, TAU};

use gtk::cairo::Context;

fn rounded(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2., 0.);
    cr.arc(x + w - r, y + h - r, r, 0., PI / 2.);
    cr.arc(x + r, y + h - r, r, PI / 2., PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

fn line(cr: &Context, points: &[(f64, f64)]) {
    if let Some((x, y)) = points.first() {
        cr.move_to(*x, *y);
        for (x, y) in &points[1..] {
            cr.line_to(*x, *y);
        }
    }
}

/// GameShift mark: open orange ring crossed by a swoosh, filled with a gradient.
pub fn logo(cr: &Context) {
    let gradient = gtk::cairo::LinearGradient::new(2., 22., 22., 2.);
    gradient.add_color_stop_rgb(0., 1., 0.33, 0.02);
    gradient.add_color_stop_rgb(0.55, 1., 0.55, 0.06);
    gradient.add_color_stop_rgb(1., 1., 0.76, 0.25);
    let _ = cr.set_source(&gradient);
    cr.new_path();
    cr.arc(12., 12., 10.2, -0.28 * PI, 1.18 * PI);
    cr.arc_negative(12., 12., 6.4, 1.18 * PI, -0.28 * PI);
    cr.close_path();
    let _ = cr.fill();
    cr.move_to(12.6, 11.);
    cr.line_to(22.2, 11.);
    cr.line_to(21.4, 14.2);
    cr.line_to(12.6, 14.2);
    cr.close_path();
    let _ = cr.fill();
    cr.move_to(0.8, 21.2);
    cr.curve_to(6.5, 18.8, 12.5, 15.8, 22.6, 3.6);
    cr.curve_to(15.5, 13.2, 9.5, 18.4, 3.6, 22.4);
    cr.close_path();
    let _ = cr.fill();
    cr.new_path();
}

pub fn draw(name: &str, cr: &Context) -> bool {
    match name {
        "gs-home" => {
            line(cr, &[(3., 11.), (12., 3.5), (21., 11.)]);
            line(cr, &[(5.5, 9.), (5.5, 20.5), (18.5, 20.5), (18.5, 9.)]);
            line(cr, &[(10., 20.5), (10., 14.5), (14., 14.5), (14., 20.5)]);
        }
        "gs-gauge" => {
            cr.arc(12., 13., 9., 0.8 * PI, 2.2 * PI);
            cr.new_sub_path();
            cr.arc(12., 13., 1.6, 0., TAU);
            line(cr, &[(13.2, 11.8), (16.5, 8.)]);
            for angle in [0.9, 1.25, 1.5, 1.75, 2.1] {
                let a: f64 = angle * PI;
                cr.move_to(12. + 7. * a.cos(), 13. + 7. * a.sin());
                cr.line_to(12. + 8.2 * a.cos(), 13. + 8.2 * a.sin());
            }
        }
        "gs-bars" => {
            for (x, top) in [(4., 13.), (9., 8.), (14., 11.), (19., 4.)] {
                rounded(cr, x - 1.6, top, 3.2, 18.5 - top, 0.8);
            }
            line(cr, &[(2., 21.), (22., 21.)]);
        }
        "gs-users" => {
            cr.arc(9., 8., 3.6, 0., TAU);
            cr.new_sub_path();
            cr.arc(9., 21.5, 7., 1.08 * PI, 1.92 * PI);
            cr.new_sub_path();
            cr.arc(16.5, 7.5, 2.8, -0.6 * PI, 0.6 * PI);
            cr.new_sub_path();
            cr.arc(17., 20., 5.5, 1.5 * PI, 1.95 * PI);
        }
        "gs-gamepad" => {
            cr.move_to(7., 6.5);
            cr.line_to(17., 6.5);
            cr.curve_to(21., 6.5, 22.5, 11., 22.8, 15.5);
            cr.curve_to(23., 19., 20., 20.5, 18., 18.);
            cr.line_to(16., 15.5);
            cr.line_to(8., 15.5);
            cr.line_to(6., 18.);
            cr.curve_to(4., 20.5, 1., 19., 1.2, 15.5);
            cr.curve_to(1.5, 11., 3., 6.5, 7., 6.5);
            cr.close_path();
            line(cr, &[(5.5, 11.), (9.5, 11.)]);
            line(cr, &[(7.5, 9.), (7.5, 13.)]);
            cr.new_sub_path();
            cr.arc(16., 10., 0.7, 0., TAU);
            cr.new_sub_path();
            cr.arc(18.2, 12.3, 0.7, 0., TAU);
        }
        "gs-gear" => {
            let teeth = 8;
            for i in 0..teeth * 2 {
                let a = i as f64 * PI / teeth as f64 - PI / (teeth as f64 * 2.);
                let b = a + PI / teeth as f64;
                let r = if i % 2 == 0 { 9.5 } else { 7.4 };
                if i == 0 {
                    cr.move_to(12. + r * a.cos(), 12. + r * a.sin());
                } else {
                    cr.line_to(12. + r * a.cos(), 12. + r * a.sin());
                }
                cr.line_to(12. + r * b.cos(), 12. + r * b.sin());
            }
            cr.close_path();
            cr.new_sub_path();
            cr.arc(12., 12., 3.2, 0., TAU);
        }
        "gs-cpu" => {
            rounded(cr, 5., 5., 14., 14., 2.);
            rounded(cr, 8.5, 8.5, 7., 7., 1.);
            for n in [8.5, 12., 15.5] {
                line(cr, &[(n, 2.), (n, 5.)]);
                line(cr, &[(n, 19.), (n, 22.)]);
                line(cr, &[(2., n), (5., n)]);
                line(cr, &[(19., n), (22., n)]);
            }
        }
        "gs-gpu" => {
            rounded(cr, 1.5, 5., 21., 13., 2.);
            line(cr, &[(5., 18.), (5., 21.)]);
            line(cr, &[(19., 18.), (19., 21.)]);
            cr.new_sub_path();
            cr.arc(15., 11.5, 3.8, 0., TAU);
            for x in [5., 7.8, 10.6] {
                line(cr, &[(x, 8.5), (x, 14.5)]);
            }
        }
        "gs-ram" => {
            rounded(cr, 1.5, 6.5, 21., 10., 1.5);
            for x in [5., 9.5, 14., 18.5] {
                cr.rectangle(x - 1.2, 9., 2.4, 4.5);
            }
            for x in [4., 7., 10., 13., 16., 19.] {
                line(cr, &[(x, 16.5), (x, 19.)]);
            }
        }
        "gs-ssd" => {
            rounded(cr, 2., 4., 20., 16., 2.5);
            line(cr, &[(2., 13.), (22., 13.)]);
            cr.new_sub_path();
            cr.arc(17.5, 16.5, 1.1, 0., TAU);
            for x in [6., 9., 12.] {
                line(cr, &[(x, 7.), (x, 10.)]);
            }
        }
        "gs-aurelia" => {
            cr.move_to(3., 21.);
            cr.line_to(12.5, 3.);
            cr.line_to(14.5, 7.);
            cr.line_to(7.5, 21.);
            cr.close_path();
            cr.move_to(13.5, 11.);
            cr.line_to(16., 6.5);
            cr.line_to(23., 21.);
            cr.line_to(18., 21.);
            cr.close_path();
        }
        "gs-stack" => {
            for y in [5., 11., 17.] {
                cr.save().ok();
                cr.translate(12., y);
                cr.scale(1., 0.32);
                cr.new_sub_path();
                cr.arc(0., 0., 8.5, 0., TAU);
                cr.restore().ok();
            }
            line(cr, &[(3.5, 5.), (3.5, 17.)]);
            line(cr, &[(20.5, 5.), (20.5, 17.)]);
        }
        "gs-scales" => {
            line(cr, &[(12., 3.), (12., 21.)]);
            line(cr, &[(7., 21.), (17., 21.)]);
            line(cr, &[(4., 6.5), (20., 6.5)]);
            line(cr, &[(4., 6.5), (1.5, 13.), (6.5, 13.), (4., 6.5)]);
            line(cr, &[(20., 6.5), (17.5, 13.), (22.5, 13.), (20., 6.5)]);
        }
        "gs-info" => {
            cr.arc(12., 12., 9.5, 0., TAU);
            line(cr, &[(12., 11.), (12., 17.)]);
            line(cr, &[(12., 7.4), (12., 7.5)]);
        }
        "gs-refresh" => {
            cr.arc(12., 12., 7.5, -0.35 * PI, 1.55 * PI);
            line(cr, &[(15.5, 2.5), (18.5, 5.5), (14.8, 7.6)]);
        }
        "gs-list" => {
            rounded(cr, 3., 4., 18., 16., 2.);
            for y in [9., 13., 17.] {
                line(cr, &[(7., y), (8., y)]);
                line(cr, &[(11., y), (18., y)]);
            }
        }
        "gs-trend" => {
            line(cr, &[(2.5, 18.), (9., 11.5), (13., 15.), (21., 6.5)]);
            line(cr, &[(15.5, 6.5), (21., 6.5), (21., 12.)]);
        }
        "gs-compare" => {
            rounded(cr, 3., 5., 18., 14., 2.);
            line(cr, &[(12., 3.), (12., 21.)]);
            line(cr, &[(6., 14.), (8., 10.), (10., 14.)]);
            line(cr, &[(14., 10.), (16., 14.), (18., 10.)]);
        }
        "gs-bookmark" => line(cr, &[(6., 3.), (18., 3.), (18., 21.), (12., 16.), (6., 21.), (6., 3.)]),
        "gs-export" => {
            line(cr, &[(12., 15.), (12., 3.)]);
            line(cr, &[(7.5, 7.5), (12., 3.), (16.5, 7.5)]);
            line(cr, &[(4., 13.), (4., 21.), (20., 21.), (20., 13.)]);
        }
        "gs-leaf" => {
            cr.move_to(4., 20.);
            cr.curve_to(4., 9., 11., 4., 20., 4.);
            cr.curve_to(20., 13., 15., 20., 4., 20.);
            cr.close_path();
            line(cr, &[(4., 20.), (13., 11.)]);
        }
        "gs-rocket" => {
            cr.move_to(12., 2.5);
            cr.curve_to(16.5, 6., 17., 11., 15.5, 16.);
            cr.line_to(8.5, 16.);
            cr.curve_to(7., 11., 7.5, 6., 12., 2.5);
            cr.close_path();
            cr.new_sub_path();
            cr.arc(12., 9.5, 1.8, 0., TAU);
            line(cr, &[(8.5, 13.), (5., 17.), (8.8, 17.5)]);
            line(cr, &[(15.5, 13.), (19., 17.), (15.2, 17.5)]);
            line(cr, &[(10.5, 19.), (12., 22.), (13.5, 19.)]);
        }
        "gs-pencil" => {
            line(cr, &[(4., 20.), (5., 15.5), (16., 4.5), (19.5, 8.), (8.5, 19.), (4., 20.)]);
            line(cr, &[(13.5, 7.), (17., 10.5)]);
        }
        "gs-sliders" => {
            for (y, x) in [(6., 15.), (12., 8.), (18., 13.)] {
                line(cr, &[(3., y), (21., y)]);
                cr.new_sub_path();
                cr.arc(x, y, 2.2, 0., TAU);
            }
        }
        "gs-play" => {
            line(cr, &[(7., 4.5), (19., 12.), (7., 19.5), (7., 4.5)]);
        }
        "gs-trophy" => {
            line(cr, &[(7., 3.5), (17., 3.5), (17., 9.)]);
            cr.arc(12., 9., 5., 0., PI);
            line(cr, &[(7., 9.), (7., 3.5)]);
            cr.new_sub_path();
            cr.arc(5., 7.5, 2.5, 0.5 * PI, 1.5 * PI);
            cr.new_sub_path();
            cr.arc(19., 7.5, 2.5, -0.5 * PI, 0.5 * PI);
            line(cr, &[(12., 14.), (12., 18.)]);
            line(cr, &[(7.5, 21.), (16.5, 21.), (15., 18.), (9., 18.), (7.5, 21.)]);
        }
        "gs-pulse" => line(cr, &[(2., 12.), (7., 12.), (9.5, 5.), (13., 19.), (15.5, 9.), (17.5, 12.), (22., 12.)]),
        "gs-target" => {
            cr.arc(12., 12., 9., 0., TAU);
            cr.new_sub_path();
            cr.arc(12., 12., 4.5, 0., TAU);
            cr.new_sub_path();
            cr.arc(12., 12., 1., 0., TAU);
        }
        "gs-minimize" => line(cr, &[(6., 12.), (18., 12.)]),
        "gs-maximize" => rounded(cr, 6., 6., 12., 12., 1.2),
        "gs-close" => {
            line(cr, &[(6.5, 6.5), (17.5, 17.5)]);
            line(cr, &[(17.5, 6.5), (6.5, 17.5)]);
        }
        _ => return false,
    }
    true
}
