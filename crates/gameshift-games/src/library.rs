//! Played games grouped from sessions, with names and covers from the local Steam library.
use crate::{Game, Session};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct PlayedGame {
    pub key: String,
    pub game: Game,
    pub name: String,
    pub cover: Option<PathBuf>,
    /// Most recent first.
    pub sessions: Vec<Session>,
    pub total_seconds: f64,
    pub best_fps_average: f64,
}
impl PlayedGame {
    pub fn last(&self) -> &Session {
        &self.sessions[0]
    }
}

/// Group sessions by game, most recently played first. `steam` resolves names and covers.
pub fn played_games(sessions: &[Session], steam: &Steam) -> Vec<PlayedGame> {
    let mut groups: BTreeMap<String, Vec<Session>> = BTreeMap::new();
    for session in sessions {
        groups.entry(session.game.key()).or_default().push(session.clone());
    }
    let mut games: Vec<PlayedGame> = groups
        .into_iter()
        .map(|(key, mut sessions)| {
            sessions.sort_by(|a, b| b.started_at.cmp(&a.started_at));
            let game = sessions[0].game.clone();
            let id = game.steam_app_id;
            PlayedGame {
                name: id.and_then(|id| steam.name(id)).unwrap_or_else(|| game.fallback_name()),
                cover: id.and_then(|id| steam.cover(id)),
                total_seconds: sessions.iter().map(|s| s.active_seconds).sum(),
                best_fps_average: sessions.iter().map(|s| s.fps_average).fold(0., f64::max),
                key,
                game,
                sessions,
            }
        })
        .collect();
    games.sort_by(|a, b| b.last().started_at.cmp(&a.last().started_at));
    games
}

/// Local Steam installations (native and the usual symlinks), read-only.
#[derive(Debug, Clone, Default)]
pub struct Steam {
    roots: Vec<PathBuf>,
    libraries: Vec<PathBuf>,
}
impl Steam {
    pub fn discover() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let candidates = home
            .iter()
            .flat_map(|h| [h.join(".local/share/Steam"), h.join(".steam/steam"), h.join(".steam/root")])
            .collect::<Vec<_>>();
        Self::from_roots(&candidates)
    }
    pub fn from_roots(candidates: &[PathBuf]) -> Self {
        let mut roots: Vec<PathBuf> = Vec::new();
        for root in candidates {
            if let Ok(canonical) = fs::canonicalize(root) {
                if canonical.join("steamapps").is_dir() && !roots.contains(&canonical) {
                    roots.push(canonical);
                }
            }
        }
        let mut libraries: Vec<PathBuf> = roots.iter().map(|r| r.join("steamapps")).collect();
        for root in &roots {
            let Ok(text) = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) else {
                continue;
            };
            for path in vdf_values(&text, "path") {
                let library = PathBuf::from(path).join("steamapps");
                if library.is_dir() && !libraries.contains(&library) {
                    libraries.push(library);
                }
            }
        }
        Self { roots, libraries }
    }
    /// Game name from `appmanifest_<id>.acf`.
    pub fn name(&self, app_id: u32) -> Option<String> {
        self.libraries.iter().find_map(|library| {
            let text = fs::read_to_string(library.join(format!("appmanifest_{app_id}.acf"))).ok()?;
            vdf_values(&text, "name").into_iter().next().filter(|n| !n.trim().is_empty())
        })
    }
    /// Vertical cover from the Steam library cache (old flat and newer per-app layouts).
    pub fn cover(&self, app_id: u32) -> Option<PathBuf> {
        self.roots.iter().find_map(|root| {
            let cache = root.join("appcache/librarycache");
            let flat = cache.join(format!("{app_id}_library_600x900.jpg"));
            if flat.is_file() {
                return Some(flat);
            }
            find_file(&cache.join(app_id.to_string()), &["library_600x900.jpg", "library_capsule.jpg"], 2)
                .or_else(|| {
                    let header = cache.join(format!("{app_id}_header.jpg"));
                    header.is_file().then_some(header)
                })
                .or_else(|| find_file(&cache.join(app_id.to_string()), &["header.jpg"], 2))
        })
    }
}
fn find_file(dir: &Path, names: &[&str], depth: u32) -> Option<PathBuf> {
    for name in names {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct);
        }
    }
    if depth == 0 {
        return None;
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir).ok()?.flatten().take(64).map(|e| e.path()).collect();
    entries.sort();
    entries.into_iter().filter(|p| p.is_dir()).find_map(|p| find_file(&p, names, depth - 1))
}
/// Values of `"key" "value"` pairs in a Valve KeyValues text, unescaped.
fn vdf_values(text: &str, key: &str) -> Vec<String> {
    let quoted = format!("\"{key}\"");
    text.lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix(&quoted)?.trim();
            let value = rest.strip_prefix('"')?.strip_suffix('"')?;
            Some(value.replace("\\\\", "\\").replace("\\\"", "\""))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FrameStats;
    #[test]
    fn steam_names_and_covers_come_from_every_library() {
        let base = std::env::temp_dir().join(format!("gameshift-steam-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("Steam");
        let extra = base.join("Games");
        fs::create_dir_all(root.join("steamapps")).unwrap();
        fs::create_dir_all(extra.join("steamapps")).unwrap();
        fs::create_dir_all(root.join("appcache/librarycache/570/abc")).unwrap();
        fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!("\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", extra.display()),
        )
        .unwrap();
        fs::write(
            extra.join("steamapps/appmanifest_570.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"570\"\n\t\"name\"\t\t\"Dota \\\"2\\\"\"\n}\n",
        )
        .unwrap();
        fs::write(root.join("appcache/librarycache/570/abc/library_600x900.jpg"), b"jpg").unwrap();
        let steam = Steam::from_roots(&[root.clone()]);
        assert_eq!(steam.name(570).as_deref(), Some("Dota \"2\""));
        assert!(steam.cover(570).unwrap().ends_with("570/abc/library_600x900.jpg"));
        assert_eq!(steam.name(1), None);
        let _ = fs::remove_dir_all(&base);
    }
    #[test]
    fn sessions_are_grouped_per_game_newest_first() {
        let mut stats = FrameStats::default();
        for _ in 0..100 {
            stats.record(0.01);
        }
        let steam_game = Game::identify("/p/wine64-preloader", &["C:\\G\\Game.exe".into()], Some(42));
        let native = Game::identify("/usr/bin/vkcube", &[], None);
        let sessions = vec![
            stats.session(native.clone(), 1, 300, 300, true),
            stats.session(steam_game.clone(), 2, 200, 200, true),
            stats.session(steam_game, 3, 100, 100, true),
        ];
        let games = played_games(&sessions, &Steam::default());
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].name, "vkcube");
        assert_eq!(games[1].name, "Game");
        assert_eq!(games[1].sessions.len(), 2);
        assert_eq!(games[1].last().started_at, 200);
        assert!((games[1].total_seconds - 2.).abs() < 1e-9);
    }
}
