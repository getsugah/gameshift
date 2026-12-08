//! Test-only helpers: synthetic GPUs and offscreen PNG captures (no hardware access).
use adw::prelude::*;
use gameshift_control::{
    Catalog, Clock, ClockDomain, Curve, FanSetting, HwmonFan, Identity, Limits, Point, Scalar,
    ScalarTarget, Workload,
};
use std::time::{Duration, Instant};

pub fn init() {
    if gtk::is_initialized() {
        return;
    }
    gtk::init().unwrap();
    let _ = adw::init();
    let provider = gtk::CssProvider::new();
    provider.load_from_data(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &gtk::gdk::Display::default().unwrap(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

/// Renders `widget` in a window of the given width and saves it as PNG.
pub fn save(widget: &impl IsA<gtk::Widget>, path: &str, width: i32, classes: &[&str]) {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for class in classes {
        root.add_css_class(class);
    }
    root.set_margin_top(16);
    root.set_margin_bottom(16);
    root.set_margin_start(16);
    root.set_margin_end(16);
    root.append(widget);
    let window = gtk::Window::new();
    window.add_css_class("gs-window");
    window.set_default_size(width, 200);
    window.set_child(Some(&root));
    window.present();
    let context = gtk::glib::MainContext::default();
    let until = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < until {
        context.iteration(false);
    }
    let paintable = gtk::WidgetPaintable::new(Some(&window));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, window.width() as f64, window.height() as f64);
    let node = snapshot.to_node().unwrap();
    let texture = window.renderer().unwrap().render_texture(&node, None);
    texture.save_to_png(path).unwrap();
    window.destroy();
}

fn identity(device: &str) -> Identity {
    Identity {
        pci: "0000:03:00.0".into(),
        vendor: "0x1002".into(),
        device: device.into(),
        revision: "0xc8".into(),
        subsystem_vendor: "0x1002".into(),
        subsystem_device: "0x0e3b".into(),
        unique_id: None,
    }
}

/// RX 7000-like: firmware curve and tuning, OverDrive, power limit.
pub fn rx7000() -> Catalog {
    let mut scalars = Vec::new();
    for (setting, current, minimum, maximum) in [
        (FanSetting::AcousticLimit, 2450, 500, 3300),
        (FanSetting::AcousticTarget, 2200, 500, 3300),
        (FanSetting::TargetTemperature, 95, 25, 110),
        (FanSetting::MinimumPwm, 15, 15, 100),
        (FanSetting::ZeroRpm, 1, 0, 1),
        (FanSetting::ZeroRpmStopTemperature, 50, 25, 70),
    ] {
        let (_, _, _, label, unit) = setting.definition();
        scalars.push(Scalar {
            target: ScalarTarget::Fan { setting },
            label: label.into(),
            unit: unit.into(),
            source: setting.path(),
            current,
            limits: Some(Limits { minimum, maximum }),
        });
    }
    scalars.push(Scalar {
        target: ScalarTarget::PowerCap { channel: 1 },
        label: "Limite de puissance · canal 1".into(),
        unit: "µW".into(),
        source: "hwmon/hwmon3/power1_cap".into(),
        current: 263_000_000,
        limits: Some(Limits { minimum: 212_000_000, maximum: 280_000_000 }),
    });
    scalars.push(Scalar {
        target: ScalarTarget::VoltageOffset {},
        label: "Décalage de tension GPU".into(),
        unit: "mV".into(),
        source: "pp_od_clk_voltage".into(),
        current: 0,
        limits: Some(Limits { minimum: -450, maximum: 0 }),
    });
    Catalog {
        identity: identity("0x747e"),
        scalars,
        curve: Some(Curve {
            points: [(40, 15), (50, 25), (60, 40), (70, 60), (85, 100)]
                .into_iter()
                .map(|(temperature, pwm_percent)| Point { temperature, pwm_percent })
                .collect(),
            temperature: Some(Limits { minimum: 25, maximum: 100 }),
            pwm_percent: Some(Limits { minimum: 15, maximum: 100 }),
        }),
        hwmon_fan: None,
        performance: Some("auto".into()),
        workloads: ["BOOTUP_DEFAULT", "3D_FULL_SCREEN", "POWER_SAVING", "VIDEO", "VR", "COMPUTE", "CUSTOM"]
            .iter()
            .enumerate()
            .map(|(i, name)| Workload { index: i as u32, name: (*name).into(), active: i == 1 })
            .collect(),
        clocks: vec![
            Clock { domain: ClockDomain::Gpu, minimum: Some(500), maximum: Some(2544), limits: Some(Limits { minimum: 500, maximum: 3000 }) },
            Clock { domain: ClockDomain::Memory, minimum: None, maximum: Some(1249), limits: Some(Limits { minimum: 1249, maximum: 1350 }) },
        ],
        unavailable: vec![],
    }
}

/// RX 6000-like without OverDrive: classic pwm1 fan and power limit only.
pub fn rx6000() -> Catalog {
    Catalog {
        identity: identity("0x73df"),
        scalars: vec![Scalar {
            target: ScalarTarget::PowerCap { channel: 1 },
            label: "Limite de puissance · canal 1".into(),
            unit: "µW".into(),
            source: "hwmon/hwmon5/power1_cap".into(),
            current: 186_000_000,
            limits: Some(Limits { minimum: 174_000_000, maximum: 186_000_000 }),
        }],
        curve: None,
        hwmon_fan: Some(HwmonFan {
            directory: "hwmon/hwmon5".into(),
            mode: 2,
            pwm_maximum: 255,
            manual_pwm: None,
            temperature_input: "hwmon/hwmon5/temp2_input".into(),
        }),
        performance: Some("auto".into()),
        workloads: ["BOOTUP_DEFAULT", "3D_FULL_SCREEN", "POWER_SAVING"]
            .iter()
            .enumerate()
            .map(|(i, name)| Workload { index: i as u32, name: (*name).into(), active: i == 1 })
            .collect(),
        clocks: vec![],
        unavailable: vec!["OverDrive : No such file or directory (os error 2)".into()],
    }
}
