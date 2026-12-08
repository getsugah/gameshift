//! Game sessions recorded by the GameShift Vulkan layer and read by the GUI.
//!
//! The layer measures the interval between presents (CPU side, like common
//! overlays). Nothing here touches the GPU or the game: it is pure bookkeeping.
pub mod install;
pub mod library;
pub mod stats;

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
pub use stats::{FrameStats, Point};

pub const SCHEMA_VERSION: u32 = 1;
/// Sessions with less active play than this are not written (menus, launchers, tools).
pub const MIN_ACTIVE_SECONDS: f64 = 60.;
/// A present interval longer than this is a pause (loading, alt-tab), not a frame.
pub const PAUSE_SECONDS: f64 = 1.;
/// The layer rewrites a running session every [`CHECKPOINT_SECONDS`] while frames are
/// presented, and at least every [`KEEPALIVE_SECONDS`] otherwise (game paused, minimised).
pub const CHECKPOINT_SECONDS: u64 = 2;
pub const KEEPALIVE_SECONDS: u64 = 10;
/// An unfinished session not rewritten for this long ended abruptly (crash, kill).
pub const LIVE_TIMEOUT_SECONDS: u64 = 30;
/// Vulkan layer name, shared by the manifest and the GUI.
pub const LAYER_NAME: &str = "VK_LAYER_GAMESHIFT_stats";
/// Environment variable that disables the implicit layer for one launch.
pub const DISABLE_ENV: &str = "GAMESHIFT_LAYER_DISABLE";

/// Executables never recorded: GameShift itself, compositors and common non-game Vulkan users.
const BUILTIN_EXCLUSIONS: [&str; 9] = [
    "gameshift-gui",
    "gameshift-bench",
    "aurelia-host-bench",
    "gamescope",
    "steamwebhelper",
    "firefox",
    "chrome",
    "chromium",
    "vulkaninfo",
];

/// Path fragments of game installations: Steam libraries, launchers' default folders.
const GAME_FOLDERS: [&str; 9] = [
    "/steamapps/",
    "/games/",
    "/lutris/",
    "/heroic/",
    "/itch/",
    "/gog games/",
    "/.var/app/com.valvesoftware.steam/",
    "/bottles/",
    "/wineprefix",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Game {
    /// Process executable (`/proc/self/exe`), e.g. a Wine preloader under Proton.
    pub executable: String,
    /// Executable name shown when no better name is known (Windows `.exe` under Proton).
    pub name_hint: String,
    pub steam_app_id: Option<u32>,
    pub windows: bool,
}
impl Game {
    /// Identify the running game from its executable, arguments and Steam environment.
    pub fn identify(executable: &str, arguments: &[String], steam_app_id: Option<u32>) -> Self {
        let base = basename(executable);
        let lower = base.to_ascii_lowercase();
        let windows = lower.contains("wine") || lower.ends_with(".exe");
        let windows_exe = windows
            .then(|| {
                arguments
                    .iter()
                    .map(|a| basename(a))
                    .find(|a| a.to_ascii_lowercase().ends_with(".exe"))
            })
            .flatten();
        Self {
            executable: executable.to_owned(),
            name_hint: windows_exe.unwrap_or(base).to_owned(),
            steam_app_id: steam_app_id.filter(|id| *id > 0),
            windows,
        }
    }
    /// Stable key grouping the sessions of one game.
    pub fn key(&self) -> String {
        match self.steam_app_id {
            Some(id) => format!("steam:{id}"),
            None => format!("exe:{}", self.name_hint.to_lowercase()),
        }
    }
    /// Name without `.exe`, used when Steam does not know the game.
    pub fn fallback_name(&self) -> String {
        let name = &self.name_hint;
        name.strip_suffix(".exe")
            .or_else(|| name.strip_suffix(".EXE"))
            .unwrap_or(name)
            .to_owned()
    }
    /// Started by Steam, run through Proton/Wine, or installed in a games folder.
    /// Desktop applications that merely use Vulkan (file manager, browser…) are not.
    pub fn looks_like_game(&self) -> bool {
        if self.steam_app_id.is_some() || self.windows {
            return true;
        }
        let path = self.executable.to_ascii_lowercase();
        GAME_FOLDERS.iter().any(|folder| path.contains(folder))
    }
    pub fn builtin_excluded(&self) -> bool {
        let base = basename(&self.executable).to_ascii_lowercase();
        BUILTIN_EXCLUSIONS.iter().any(|name| base == *name || base.starts_with(&format!("{name}-")))
    }
}
fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FrameTimes {
    pub average: f64,
    pub p50: f64,
    pub p99: f64,
    pub p99_9: f64,
    pub max: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Session {
    pub schema_version: u32,
    pub layer_version: String,
    pub pid: u32,
    /// Unix seconds.
    pub started_at: u64,
    /// Unix seconds of the last write; a session still running is rewritten every 30 s.
    pub updated_at: u64,
    /// True once the game closed its device or exited normally.
    pub finished: bool,
    pub game: Game,
    pub gpu: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub present_mode: Option<String>,
    pub frames: u64,
    /// Time spent presenting frames, pauses excluded.
    pub active_seconds: f64,
    pub pauses: u32,
    pub fps_average: f64,
    /// FPS of the 99th-percentile frame time (« 1 % low »).
    pub fps_low_1: f64,
    pub fps_low_0_1: f64,
    pub frame_time_ms: FrameTimes,
    /// FPS over play time, at most [`stats::TIMELINE_POINTS`] points.
    pub timeline: Vec<Point>,
    /// FPS since the previous checkpoint (about 2 s) while the game is running;
    /// `None` when no frame was presented in that interval or once finished.
    #[serde(default)]
    pub fps_now: Option<f64>,
}
impl Session {
    pub fn file_name(&self) -> String {
        format!("{}-{}.json", self.started_at, self.pid)
    }
    pub fn running(&self, now: u64) -> bool {
        !self.finished && now.saturating_sub(self.updated_at) < LIVE_TIMEOUT_SECONDS
    }
    /// Short sessions are shown live but never kept in the history.
    pub fn visible(&self, now: u64) -> bool {
        self.active_seconds >= MIN_ACTIVE_SECONDS || self.running(now)
    }
}

pub fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}
pub fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}
pub fn sessions_dir() -> Option<PathBuf> {
    data_home().map(|d| d.join("gameshift/game-sessions"))
}

/// Atomic write (temporary file then rename) so the GUI never reads half a session.
/// `durable` adds an fsync, used for the final write only: checkpoints happen every
/// few seconds and must not stall the game's disk.
pub fn write_session(dir: &Path, session: &Session, durable: bool) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let target = dir.join(session.file_name());
    let temporary = dir.join(format!(".{}.tmp", session.file_name()));
    let mut file = fs::File::create(&temporary)?;
    file.write_all(&serde_json::to_vec(session).map_err(std::io::Error::other)?)?;
    if durable {
        file.sync_all()?;
    }
    fs::rename(temporary, target)
}
pub fn read_session(dir: &Path, file_name: &str) -> Option<Session> {
    serde_json::from_slice::<Session>(&fs::read(dir.join(file_name)).ok()?)
        .ok()
        .filter(|s| s.schema_version == SCHEMA_VERSION)
}
pub fn remove_session(dir: &Path, session: &Session) -> std::io::Result<()> {
    match fs::remove_file(dir.join(session.file_name())) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Session file names of the directory, sorted: cheap change detection for the GUI.
pub fn session_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut names: Vec<String> = entries
        .flatten()
        .take(10_000)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json") && !n.starts_with('.'))
        .collect();
    names.sort();
    names
}
/// Valid sessions of the directory, most recent first. Unreadable files and short
/// sessions that are no longer running are skipped.
pub fn load_sessions(dir: &Path) -> Vec<Session> {
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut out: Vec<Session> = entries
        .flatten()
        .take(10_000)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() < 1 << 20))
        .filter_map(|e| serde_json::from_slice::<Session>(&fs::read(e.path()).ok()?).ok())
        .filter(|s| s.schema_version == SCHEMA_VERSION)
        .filter(|s| s.visible(unix_now()))
        .collect();
    out.sort_by(|a, b| b.started_at.cmp(&a.started_at).then(b.pid.cmp(&a.pid)));
    out
}

/// Games excluded or added by the user (keys from [`Game::key`]).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Preferences {
    #[serde(default)]
    pub excluded: Vec<String>,
    /// Programs not detected as games but recorded anyway (native games elsewhere).
    #[serde(default)]
    pub included: Vec<String>,
}
impl Preferences {
    /// A game for GameShift: detected as one, or added by the user.
    pub fn is_game(&self, game: &Game) -> bool {
        game.looks_like_game() || self.included.contains(&game.key())
    }
    /// Whether the layer records this program from now on.
    pub fn records(&self, game: &Game) -> bool {
        !game.executable.is_empty()
            && !game.builtin_excluded()
            && !self.excluded.contains(&game.key())
            && self.is_game(game)
    }
}
/// Key of a native program from its executable path, as the layer computes it.
pub fn program_key(executable: &str) -> String {
    Game::identify(executable, &[], None).key()
}
pub fn preferences_path() -> Option<PathBuf> {
    config_home().map(|d| d.join("gameshift/games.json"))
}
pub fn load_preferences() -> Preferences {
    preferences_path()
        .and_then(|p| fs::read(p).ok())
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}
pub fn save_preferences(preferences: &Preferences) -> std::io::Result<()> {
    let path = preferences_path().ok_or_else(|| std::io::Error::other("HOME absent"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(preferences).map_err(std::io::Error::other)?)?;
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proton_games_are_named_after_their_windows_executable_and_steam_id() {
        let game = Game::identify(
            "/home/u/.steam/steam/steamapps/common/Proton 9.0/files/bin/wine64-preloader",
            &["C:\\Games\\Cyberpunk 2077\\bin\\x64\\Cyberpunk2077.exe".into()],
            Some(1091500),
        );
        assert!(game.windows);
        assert_eq!(game.name_hint, "Cyberpunk2077.exe");
        assert_eq!(game.fallback_name(), "Cyberpunk2077");
        assert_eq!(game.key(), "steam:1091500");
        let native = Game::identify("/usr/games/supertuxkart", &["supertuxkart".into()], None);
        assert!(!native.windows);
        assert_eq!(native.key(), "exe:supertuxkart");
        assert_eq!(Game::identify("/x/game", &[], Some(0)).steam_app_id, None);
    }
    #[test]
    fn gameshift_and_browsers_are_never_recorded() {
        assert!(Game::identify("/tmp/.mount_x/usr/bin/gameshift-gui", &[], None).builtin_excluded());
        assert!(Game::identify("/usr/lib/firefox/firefox", &[], None).builtin_excluded());
        assert!(!Game::identify("/usr/bin/vkcube", &[], None).builtin_excluded());
    }
    #[test]
    fn only_games_are_recorded() {
        let preferences = Preferences::default();
        let desktop = Game::identify("/usr/bin/nautilus", &[], None);
        assert!(!preferences.records(&desktop));
        let steam = Game::identify("/usr/bin/some-native-game", &[], Some(570));
        assert!(preferences.records(&steam));
        let proton = Game::identify("/opt/proton/files/bin/wine64-preloader", &["C:\\x\\Game.exe".into()], None);
        assert!(preferences.records(&proton));
        let heroic = Game::identify("/home/u/Games/Heroic/Some Game/game.x86_64", &[], None);
        assert!(preferences.records(&heroic));
        let elsewhere = Game::identify("/opt/mygame/mygame", &[], None);
        assert!(!preferences.records(&elsewhere));
        let added = Preferences { included: vec![program_key("/opt/mygame/mygame")], ..Default::default() };
        assert!(added.records(&elsewhere));
        let excluded = Preferences { excluded: vec![steam.key()], ..Default::default() };
        assert!(!excluded.records(&steam));
        // GameShift itself stays out even when launched from Steam.
        assert!(!preferences.records(&Game::identify("/x/gameshift-gui", &[], Some(1))));
    }
    #[test]
    fn sessions_round_trip_through_atomic_files_newest_first() {
        let dir = std::env::temp_dir().join(format!("gameshift-games-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut stats = FrameStats::default();
        for _ in 0..4000 {
            stats.record(0.016);
        }
        let game = Game::identify("/usr/bin/vkcube", &[], None);
        let old = stats.session(game.clone(), 1, 1000, 1100, false);
        let new = stats.session(game, 2, 2000, 2100, true);
        write_session(&dir, &old, false).unwrap();
        write_session(&dir, &new, true).unwrap();
        let mut short = FrameStats::default();
        for _ in 0..100 {
            short.record(0.016);
        }
        // Short and stale: hidden; short and live: shown; removal is idempotent.
        let stale = short.session(Game::identify("/x/tool", &[], None), 3, 1500, 1501, false);
        write_session(&dir, &stale, false).unwrap();
        let live = short.session(Game::identify("/x/live", &[], None), 4, unix_now(), unix_now(), false);
        write_session(&dir, &live, false).unwrap();
        assert_eq!(read_session(&dir, &live.file_name()).map(|s| s.pid), Some(4));
        assert_eq!(session_files(&dir).len(), 4);
        assert_eq!(load_sessions(&dir).iter().map(|s| s.pid).collect::<Vec<_>>(), [4, 2, 1]);
        remove_session(&dir, &live).unwrap();
        remove_session(&dir, &live).unwrap();
        remove_session(&dir, &stale).unwrap();
        fs::write(dir.join("broken.json"), b"{").unwrap();
        let loaded = load_sessions(&dir);
        assert_eq!(loaded.len(), 2);
        assert_eq!((loaded[0].pid, loaded[0].frames, loaded[0].finished), (2, 4000, true));
        assert!((loaded[0].fps_average - new.fps_average).abs() < 1e-9);
        assert_eq!(loaded[0].game, new.game);
        assert!(!fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
        assert!(!loaded[1].running(1100 + 31));
        let _ = fs::remove_dir_all(&dir);
    }
}
