//! Read-only description of the disk behind the storage test (sysfs), and a
//! temperature watch that stops the test before the drive gets too hot.
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Limit used when the drive exposes no plausible threshold. Most SSD data
/// sheets give 70 °C as the maximum operating temperature.
pub const GENERIC_LIMIT_CELSIUS: f64 = 70.;
const SAMPLE_PERIOD: Duration = Duration::from_millis(250);

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && !s.contains("unknown"))
}

/// PCIe transfer rate ("16.0 GT/s PCIe") → (generation, usable Go/s per lane).
pub fn pcie_generation(speed: &str) -> Option<(u8, f64)> {
    let rate: f64 = speed.split_whitespace().next()?.parse().ok()?;
    [
        (2.5, 1, 0.25),
        (5., 2, 0.5),
        (8., 3, 0.985),
        (16., 4, 1.969),
        (32., 5, 3.938),
        (64., 6, 7.563),
    ]
    .into_iter()
    .find(|(gt, _, _)| (gt - rate).abs() < 0.1)
    .map(|(_, generation, lane)| (generation, lane))
}

/// SATA link ("6.0 Gbps") → usable Go/s (8b/10b encoding).
pub fn sata_ceiling(speed: &str) -> Option<f64> {
    let gbps: f64 = speed.split_whitespace().next()?.parse().ok()?;
    (gbps > 0.).then_some(gbps / 10.)
}

/// Stop threshold: manufacturer warning temperature, else critical − 5 °C,
/// else the generic limit. Implausible values (sensor defaults) are ignored.
pub fn limit(warning: Option<f64>, critical: Option<f64>) -> (f64, &'static str) {
    let plausible = |v: &f64| (50.0..=110.0).contains(v);
    match (warning.filter(plausible), critical.filter(plausible)) {
        (Some(w), Some(c)) => (w.min(c - 2.), "seuil d’avertissement du fabricant"),
        (Some(w), None) => (w, "seuil d’avertissement du fabricant"),
        (None, Some(c)) => (c - 5., "seuil critique du fabricant − 5 °C"),
        (None, None) => (GENERIC_LIMIT_CELSIUS, "valeur générale des SSD (70 °C)"),
    }
}

fn celsius(path: &Path) -> Option<f64> {
    read(path)?
        .parse::<f64>()
        .ok()
        .map(|m| m / 1000.)
        .filter(|v| v.is_finite() && *v > -40. && *v < 200.)
}

fn hwmon_in(directory: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = [directory.to_path_buf(), directory.join("hwmon")]
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("hwmon") && n.len() > 5)
                && p.join("temp1_input").exists()
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Physical disks under a block device, through partitions and device-mapper.
fn disks(majmin: &str, depth: usize) -> Vec<PathBuf> {
    let Ok(mut node) = std::fs::canonicalize(format!("/sys/dev/block/{majmin}")) else {
        return vec![];
    };
    if node.join("partition").exists() {
        if let Some(parent) = node.parent() {
            node = parent.to_path_buf();
        }
    }
    let slaves: Vec<String> = std::fs::read_dir(node.join("slaves"))
        .map(|d| d.flatten().filter_map(|e| read(&e.path().join("dev"))).collect())
        .unwrap_or_default();
    if slaves.is_empty() || depth > 8 {
        return vec![node];
    }
    let mut all: Vec<PathBuf> = slaves.iter().flat_map(|s| disks(s, depth + 1)).collect();
    all.sort();
    all.dedup();
    all
}

/// NVMe controller of a namespace block device, including native multipath heads.
fn nvme_controller(node: &Path) -> Option<PathBuf> {
    let name = node.file_name()?.to_str()?;
    let path = std::fs::read_dir(node.join("multipath"))
        .ok()
        .and_then(|d| d.flatten().filter_map(|e| e.file_name().into_string().ok()).min());
    let controller = match path {
        // nvme<subsystem>c<controller>n<namespace>
        Some(p) => p.split_once('c')?.1.split_once('n')?.0.to_owned(),
        None => name.strip_prefix("nvme")?.split_once('n')?.0.to_owned(),
    };
    std::fs::canonicalize(format!("/sys/class/nvme/nvme{controller}")).ok()
}

fn describe(node: &Path) -> serde_json::Value {
    let name = node
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    let mut out = serde_json::json!({ "name": name });
    let rotational = read(&node.join("queue/rotational")).as_deref() == Some("1");
    let sensor_dir;
    if let Some(controller) = name.starts_with("nvme").then(|| nvme_controller(node)).flatten() {
        out["bus"] = "nvme".into();
        out["model"] = read(&controller.join("model")).into();
        let pci = controller.join("device");
        let current = read(&pci.join("current_link_speed"));
        let maximum = read(&pci.join("max_link_speed"));
        let lanes = read(&pci.join("current_link_width")).and_then(|w| w.parse::<u32>().ok());
        let max_lanes = read(&pci.join("max_link_width")).and_then(|w| w.parse::<u32>().ok());
        let generation = current.as_deref().and_then(pcie_generation);
        let max_generation = maximum.as_deref().and_then(pcie_generation);
        out["link"] = serde_json::json!({
            "current": current, "maximum": maximum,
            "generation": generation.map(|g| g.0), "lanes": lanes,
            "max_generation": max_generation.map(|g| g.0), "max_lanes": max_lanes,
        });
        if let (Some((_, per_lane)), Some(lanes)) = (generation, lanes) {
            out["ceiling_gbps"] = (per_lane * lanes as f64).into();
        }
        if let (Some(g), Some(mg), Some(l), Some(ml)) = (generation, max_generation, lanes, max_lanes) {
            out["degraded"] = (g.0 < mg.0 || l < ml).into();
        }
        sensor_dir = Some(controller);
    } else {
        let device = std::fs::canonicalize(node.join("device")).ok();
        out["model"] = [read(&node.join("device/vendor")), read(&node.join("device/model"))]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
            .into();
        let text = device.as_ref().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let ata = device.as_ref().and_then(|d| {
            d.ancestors()
                .find(|a| {
                    a.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.strip_prefix("ata").is_some_and(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit()))
                    })
                })
                .map(Path::to_path_buf)
        });
        if name.starts_with("vd") || text.contains("/virtio") {
            out["bus"] = "virtio".into();
            out["model"] = serde_json::Value::Null;
        } else if text.contains("/usb") {
            out["bus"] = "usb".into();
        } else if let Some(ata) = ata {
            out["bus"] = "sata".into();
            let speed = std::fs::read_dir(&ata)
                .into_iter()
                .flat_map(|d| d.flatten())
                .filter(|e| e.file_name().to_string_lossy().starts_with("link"))
                .find_map(|link| {
                    let n = link.file_name();
                    read(&link.path().join("ata_link").join(&n).join("sata_spd"))
                });
            if let Some(c) = speed.as_deref().and_then(sata_ceiling) {
                out["ceiling_gbps"] = c.into();
            }
            out["link"] = serde_json::json!({ "current": speed });
        } else {
            out["bus"] = "other".into();
        }
        sensor_dir = Some(node.join("device"));
    }
    out["rotational"] = rotational.into();
    if let Some(hwmon) = sensor_dir.as_deref().and_then(hwmon_in) {
        let warning = celsius(&hwmon.join("temp1_max"));
        let critical = celsius(&hwmon.join("temp1_crit"));
        let (limit, source) = limit(warning, critical);
        out["sensor"] = serde_json::json!({
            "path": hwmon.join("temp1_input"),
            "label": read(&hwmon.join("temp1_label")),
            "warning_celsius": warning, "critical_celsius": critical,
            "limit_celsius": limit, "limit_source": source,
        });
    }
    out
}

/// Disks behind the volume; `source` is the mount source used when the
/// filesystem reports an anonymous device (btrfs, overlay).
pub fn inspect(majmin: &str, source: Option<&str>) -> Vec<serde_json::Value> {
    use std::os::unix::fs::MetadataExt;
    let mut nodes = disks(majmin, 0);
    if nodes.is_empty() {
        if let Some(rdev) = source
            .filter(|s| s.starts_with("/dev/"))
            .and_then(|s| std::fs::metadata(s).ok())
            .map(|m| m.rdev())
        {
            nodes = disks(&format!("{}:{}", libc::major(rdev), libc::minor(rdev)), 0);
        }
    }
    nodes.iter().map(|n| describe(n)).collect()
}

/// Background sampling of one temperature input; `hot()` turns true once the
/// limit is reached. Reading the sensor costs one admin command per sample.
pub struct Watch {
    stop: Arc<AtomicBool>,
    hot: Arc<AtomicU64>,
    handle: Option<JoinHandle<Vec<(f64, f64)>>>,
}
impl Watch {
    pub fn start(input: PathBuf, limit: f64) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let hot = Arc::new(AtomicU64::new(0));
        let (s, h) = (stop.clone(), hot.clone());
        let handle = std::thread::spawn(move || {
            let started = Instant::now();
            let mut samples = Vec::new();
            loop {
                if let Some(t) = celsius(&input) {
                    samples.push((started.elapsed().as_secs_f64(), t));
                    if t >= limit {
                        h.store(t.to_bits(), Ordering::Relaxed);
                    }
                }
                if s.load(Ordering::Relaxed) {
                    break samples;
                }
                std::thread::sleep(SAMPLE_PERIOD);
            }
        });
        Self { stop, hot, handle: Some(handle) }
    }
    /// Temperature that reached the limit, if any.
    pub fn hot(&self) -> Option<f64> {
        let bits = self.hot.load(Ordering::Relaxed);
        (bits != 0).then(|| f64::from_bits(bits))
    }
    pub fn finish(mut self) -> Vec<(f64, f64)> {
        self.stop.store(true, Ordering::Relaxed);
        self.handle.take().and_then(|h| h.join().ok()).unwrap_or_default()
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_rates_map_to_generation_and_usable_bandwidth() {
        assert_eq!(pcie_generation("16.0 GT/s PCIe"), Some((4, 1.969)));
        assert_eq!(pcie_generation("8.0 GT/s PCIe").map(|g| g.0), Some(3));
        assert_eq!(pcie_generation("Unknown"), None);
        assert_eq!(sata_ceiling("6.0 Gbps"), Some(0.6));
        assert_eq!(sata_ceiling("<unknown>"), None);
    }
    #[test]
    fn stop_limit_prefers_manufacturer_values_and_ignores_implausible_ones() {
        assert_eq!(limit(Some(82.), Some(85.)).0, 82.);
        assert_eq!(limit(Some(90.), Some(85.)).0, 83.);
        assert_eq!(limit(None, Some(85.)).0, 80.);
        assert_eq!(limit(Some(-273.15), Some(500.)).0, GENERIC_LIMIT_CELSIUS);
    }
    #[test]
    fn inspecting_the_root_disk_is_read_only_and_never_panics() {
        use std::os::unix::fs::MetadataExt;
        let dev = std::fs::metadata("/").unwrap().dev();
        let disks = inspect(&format!("{}:{}", libc::major(dev), libc::minor(dev)), None);
        eprintln!("{disks:?}");
        assert!(disks.iter().all(|d| d["bus"].is_string()));
    }
    #[test]
    fn watch_records_samples_and_flags_the_limit() {
        let input = std::env::temp_dir().join(format!("aurelia-temp-{}", std::process::id()));
        std::fs::write(&input, "91000\n").unwrap();
        let watch = Watch::start(input.clone(), 80.);
        let deadline = Instant::now() + Duration::from_secs(2);
        while watch.hot().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(watch.hot(), Some(91.));
        let samples = watch.finish();
        assert!(!samples.is_empty() && samples.iter().all(|s| s.1 == 91.));
        std::fs::remove_file(input).unwrap();
    }
}
