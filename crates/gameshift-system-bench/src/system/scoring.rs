//! Absolute, uncapped rate scores. K=1 in the recorded unit for each input.
use super::State;
use crate::session::Session;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const VERSION: &str = "aurelia-rate-points-v1";
pub const PROTOCOL: &str = "aurelia-system-v3-storage";
#[derive(Debug, Serialize, Deserialize)]
pub struct Scores {
    pub version: String,
    pub categories: BTreeMap<String, Option<f64>>,
    pub global: Option<f64>,
    pub method: String,
}
fn geometric(values: &[f64]) -> Option<f64> {
    if values.is_empty() || values.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return None;
    }
    Some((values.iter().map(|v| v.ln()).sum::<f64>() / values.len() as f64).exp())
}
pub fn calculate(s: &Session) -> Scores {
    let mut categories = BTreeMap::new();
    for (id, prefixes, unit) in [
        (
            "cpu",
            vec!["cpu/single/", "cpu/multi_sustained/"],
            "étapes/s",
        ),
        ("gpu", vec!["gpu/raster"], "images/s"),
        (
            "ram",
            vec!["ram/read/", "ram/write/", "ram/copy/"],
            "Go/s logiques",
        ),
        ("storage", vec!["storage/read", "storage/write"], "Go/s"),
    ] {
        let score = s
            .system
            .as_ref()
            .filter(|b| {
                b.protocol == s.protocol
                    && [super::PROTOCOL, PROTOCOL].contains(&b.protocol.as_str())
            })
            .and_then(|b| {
                b.categories
                    .iter()
                    .find(|c| c.id == id && c.state == State::Executed)
            })
            .and_then(|c| {
                let rates: Option<Vec<f64>> = prefixes
                    .iter()
                    .map(|prefix| {
                        let found: Vec<_> = c
                            .metrics
                            .iter()
                            .filter(|m| m.id.starts_with(prefix) && m.unit == unit)
                            .collect();
                        (found.len() == 1)
                            .then(|| found[0])
                            .filter(|m| {
                                m.values.len() == 3
                                    && m.values.iter().all(|v| v.is_finite() && *v > 0.)
                            })
                            .map(|m| m.mean())
                    })
                    .collect();
                rates.and_then(|rates| geometric(&rates))
            });
        categories.insert(id.to_owned(), score);
    }
    let global = if s.protocol == PROTOCOL {
        categories
            .values()
            .copied()
            .collect::<Option<Vec<_>>>()
            .and_then(|v| geometric(&v))
    } else {
        None
    };
    Scores {version:VERSION.into(),categories,global,method:"K=1 point par étape/s CPU, image/s GPU, Go/s logique RAM et Go/s stockage. Moyenne géométrique des sous-tests par catégorie ; global = (CPU × GPU × RAM × stockage)^(1/4). Poids égaux. Mesures manquantes : aucun global. Aucun plafond.".into()}
}
/// Aurelia Benchmark Points (ABP): display-only scale, never stored in a session,
/// so recorded results keep validating against their own `rate_scores`.
///
/// points(test) = 10 000 × mean / reference. Category = geometric mean of its tests,
/// global = geometric mean of CPU, GPU, RAM and storage. Proportional, uncapped.
pub mod abp {
    use super::{geometric, State, PROTOCOL};
    use crate::session::Session;
    use std::collections::BTreeMap;

    pub const VERSION: &str = "ABP v1";
    /// True while at least one reference (storage) is not yet measured.
    pub const PROVISIONAL: bool = true;
    pub const BASE: f64 = 10_000.;
    pub const REFERENCE_MACHINE: &str = "AMD Ryzen 7 7800X3D · Radeon RX 7800 XT";
    /// (metric id prefix, unit, reference mean). CPU, cache, RAM and GPU: means of
    /// a recorded run on the reference machine (Veyra OS / Debian 13, Mesa RADV,
    /// protocol aurelia-system-v2, run of 01/11/2026). Storage: placeholder until a
    /// protocol v3 run is recorded on the same machine.
    pub const REFERENCES: &[(&str, &str, f64)] = &[
        ("cpu/single/", "étapes/s", 1838.49),
        ("cpu/multi_sustained/", "étapes/s", 8938.43),
        ("gpu/raster", "images/s", 982.69),
        ("ram/read/", "Go/s logiques", 75.93),
        ("ram/write/", "Go/s logiques", 42.85),
        ("ram/copy/", "Go/s logiques", 46.93),
        ("storage/read", "Go/s", 3.0),
        ("storage/write", "Go/s", 2.5),
        ("cache/sequential/33554432", "Go/s logiques", 80.01),
        ("cache/dependent/33554432", "accès/s", 87_770_596.),
    ];
    pub const CATEGORIES: [&str; 5] = ["cpu", "gpu", "ram", "storage", "cache"];
    pub const GLOBAL_CATEGORIES: [&str; 4] = ["cpu", "gpu", "ram", "storage"];

    #[derive(Debug, Clone, Default)]
    pub struct Points {
        /// Per metric id.
        pub tests: BTreeMap<String, f64>,
        pub categories: BTreeMap<String, Option<f64>>,
        pub global: Option<f64>,
    }

    /// Points for one recorded mean, when the metric has a reference.
    pub fn test_points(id: &str, unit: &str, mean: f64) -> Option<f64> {
        let (_, _, reference) = REFERENCES
            .iter()
            .find(|(prefix, u, _)| id.starts_with(prefix) && *u == unit)?;
        let value = BASE * mean / reference;
        (value.is_finite() && value > 0.).then_some(value)
    }

    pub fn calculate(s: &Session) -> Points {
        let mut points = Points::default();
        let body = s.system.as_ref().filter(|b| b.protocol == s.protocol);
        for id in CATEGORIES {
            let category = body.and_then(|b| {
                b.categories
                    .iter()
                    .find(|c| c.id == id && c.state == State::Executed)
            });
            let mut values = Vec::new();
            if let Some(c) = category {
                for m in &c.metrics {
                    if m.values.len() != 3 || !m.values.iter().all(|v| v.is_finite() && *v > 0.) {
                        continue;
                    }
                    if let Some(p) = test_points(&m.id, &m.unit, m.mean()) {
                        points.tests.insert(m.id.clone(), p);
                        values.push(p);
                    }
                }
            }
            points.categories.insert(id.to_owned(), geometric(&values));
        }
        points.global = if s.protocol == PROTOCOL {
            GLOBAL_CATEGORIES
                .iter()
                .map(|id| points.categories.get(*id).copied().flatten())
                .collect::<Option<Vec<_>>>()
                .and_then(|v| geometric(&v))
        } else {
            None
        };
        points
    }

    pub fn method() -> String {
        format!(
            "{VERSION}{} : 10 000 points = machine de référence ({REFERENCE_MACHINE}) pour chaque test. \
             Points proportionnels à la mesure, sans plafond. Catégorie = moyenne géométrique de ses tests ; \
             global = moyenne géométrique CPU, GPU, mémoire et stockage. Mesure manquante : aucun global.",
            if PROVISIONAL { " (stockage provisoire)" } else { "" }
        )
    }
}

/// Compatibility is decided on the workloads, never on a score's magnitude.
pub fn compatible(a: &Session, b: &Session, id: &str, across_hardware: bool) -> bool {
    if a.protocol != b.protocol
        || a.fingerprint.engine_sha256 != b.fingerprint.engine_sha256
        || a.fingerprint.helper_sha256 != b.fingerprint.helper_sha256
    {
        return false;
    }
    let signature = |s: &Session| -> BTreeMap<String, (String, String)> {
        s.metrics
            .iter()
            .filter(|m| m.category == id)
            .map(|m| {
                (
                    super::reporting::metric_key(m, across_hardware),
                    (m.unit.clone(), super::reporting::work(m, across_hardware)),
                )
            })
            .collect()
    };
    let aa = signature(a);
    !aa.is_empty() && aa == signature(b)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn doubling_rates_doubles_geometric_score() {
        let a = geometric(&[10., 20., 40.]).unwrap();
        let b = geometric(&[20., 40., 80.]).unwrap();
        assert!((b / a - 2.).abs() < 1e-12);
    }
    #[test]
    fn abp_reference_mean_is_base_and_scale_is_proportional() {
        let base = abp::test_points("ram/read/268435456", "Go/s logiques", 75.93).unwrap();
        assert!((base - abp::BASE).abs() < 1e-9);
        let double = abp::test_points("ram/read/268435456", "Go/s logiques", 151.86).unwrap();
        assert!((double / base - 2.).abs() < 1e-12);
        assert_eq!(abp::test_points("ram/read/1", "Go/s", 10.), None);
        assert_eq!(abp::test_points("glibc/memcpy/64", "appels/s", 10.), None);
    }
    #[test]
    fn missing_and_invalid_are_never_zero_scores() {
        assert_eq!(geometric(&[]), None);
        assert_eq!(geometric(&[1., f64::NAN]), None);
        assert_eq!(geometric(&[1., 0.]), None);
    }
}
