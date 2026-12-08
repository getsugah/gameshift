//! Session recording inside the game process. The present path only stores a timestamp
//! and increments a histogram bucket; files are written by a background thread every
//! 2 s while frames are presented (10 s otherwise), when the device is destroyed and at
//! normal process exit. A session ending before [`MIN_ACTIVE_SECONDS`] is removed.
use gameshift_games::{
    load_preferences, remove_session, sessions_dir, unix_now, write_session, FrameStats, Game, Session,
    CHECKPOINT_SECONDS, KEEPALIVE_SECONDS, MIN_ACTIVE_SECONDS,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{LazyLock, Mutex, MutexGuard},
    time::{Duration, Instant},
};

const CHECKPOINT: Duration = Duration::from_secs(CHECKPOINT_SECONDS);
const KEEPALIVE: Duration = Duration::from_secs(KEEPALIVE_SECONDS);

struct Recorder {
    enabled: bool,
    game: Game,
    pid: u32,
    dir: Option<PathBuf>,
    started_at: Option<u64>,
    stats: FrameStats,
    last_present: HashMap<u64, Instant>,
    swapchains: HashMap<u64, (u32, u32, String)>,
    current: Option<u64>,
    gpu: Option<String>,
    background: bool,
    /// Frames, active seconds and time of the previous write, for `fps_now` and pacing.
    written: Option<(u64, f64, Instant)>,
}
static RECORDER: LazyLock<Mutex<Recorder>> = LazyLock::new(|| Mutex::new(Recorder::new()));

fn lock() -> MutexGuard<'static, Recorder> {
    RECORDER.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
fn process_identity() -> Game {
    let executable = std::fs::read_link("/proc/self/exe")
        .map(|p| p.to_string_lossy().trim_end_matches(" (deleted)").to_owned())
        .unwrap_or_default();
    let arguments: Vec<String> = std::fs::read("/proc/self/cmdline")
        .unwrap_or_default()
        .split(|b| *b == 0)
        .take(64)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    let steam = ["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID"]
        .iter()
        .find_map(|name| std::env::var(name).ok()?.trim().parse::<u32>().ok());
    Game::identify(&executable, &arguments, steam)
}
impl Recorder {
    fn new() -> Self {
        let game = process_identity();
        // Games only: Steam, Proton/Wine, games folders, or added by the user.
        let enabled = load_preferences().records(&game);
        Self {
            enabled,
            game,
            pid: std::process::id(),
            dir: sessions_dir(),
            started_at: None,
            stats: FrameStats::default(),
            last_present: HashMap::new(),
            swapchains: HashMap::new(),
            current: None,
            gpu: None,
            background: false,
            written: None,
        }
    }
    /// Session to write now, or `None` when nothing changed and the keepalive is not due.
    fn snapshot(&mut self, finished: bool) -> Option<Session> {
        if self.pid != std::process::id() {
            return None;
        }
        let started_at = self.started_at?;
        let (frames, active, now) = (self.stats.frames(), self.stats.active_seconds(), Instant::now());
        let fps_now = match self.written {
            Some((f, _, at)) if !finished && f == frames && now.duration_since(at) < KEEPALIVE => return None,
            Some((f, a, _)) if frames > f && active > a => Some((frames - f) as f64 / (active - a)),
            _ => None,
        };
        self.written = Some((frames, active, now));
        let mut session = self.stats.session(self.game.clone(), self.pid, started_at, unix_now(), finished);
        session.fps_now = fps_now.filter(|_| !finished);
        session.gpu = self.gpu.clone();
        if let Some((width, height, mode)) = self.current.and_then(|c| self.swapchains.get(&c)) {
            session.width = Some(*width);
            session.height = Some(*height);
            session.present_mode = Some(mode.clone());
        }
        Some(session)
    }
}

pub fn set_gpu(name: String) {
    let mut recorder = lock();
    if recorder.gpu.is_none() {
        recorder.gpu = Some(name);
    }
}
pub fn swapchain_created(handle: u64, width: u32, height: u32, present_mode: String) {
    lock().swapchains.insert(handle, (width, height, present_mode));
}
pub fn swapchain_destroyed(handle: u64) {
    let mut recorder = lock();
    recorder.last_present.remove(&handle);
    // Keep the extent of the swapchain shown last, for the session summary.
    if recorder.current != Some(handle) {
        recorder.swapchains.remove(&handle);
    }
}
/// Called for every `vkQueuePresentKHR` with the first presented swapchain.
pub fn present(swapchain: u64) {
    let now = Instant::now();
    let mut recorder = lock();
    if !recorder.enabled {
        return;
    }
    if recorder.started_at.is_none() {
        recorder.started_at = Some(unix_now());
    }
    if let Some(previous) = recorder.last_present.insert(swapchain, now) {
        recorder.stats.record(now.duration_since(previous).as_secs_f64());
    }
    recorder.current = Some(swapchain);
    if !recorder.background {
        recorder.background = true;
        drop(recorder);
        start_background();
    }
}
/// Write the session if it is long enough. `blocking` is false at process exit, where
/// waiting for a lock held by another thread is not acceptable.
pub fn flush(finished: bool, blocking: bool) {
    let mut recorder = if blocking {
        lock()
    } else {
        match RECORDER.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        }
    };
    let snapshot = recorder.snapshot(finished);
    let dir = recorder.dir.clone();
    drop(recorder);
    if let (Some(session), Some(dir)) = (snapshot, dir) {
        let _ = if session.active_seconds < MIN_ACTIVE_SECONDS && finished {
            remove_session(&dir, &session)
        } else {
            write_session(&dir, &session, finished)
        };
    }
}

/// The checkpoint thread and the exit hook run layer code after the loader may have
/// unloaded the library (vkDestroyInstance): only start them once the library is pinned.
fn start_background() {
    if !pin_library() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("gameshift-layer".into())
        .spawn(|| loop {
            std::thread::sleep(CHECKPOINT);
            let _ = std::panic::catch_unwind(|| flush(false, true));
        });
    unsafe {
        libc::atexit(at_exit);
    }
}
extern "C" fn at_exit() {
    let _ = std::panic::catch_unwind(|| flush(true, false));
}
/// Re-open this library with RTLD_NODELETE so dlclose by the loader never unmaps it.
fn pin_library() -> bool {
    unsafe {
        let mut info: libc::Dl_info = std::mem::zeroed();
        if libc::dladdr(pin_library as *const libc::c_void, &mut info) == 0 || info.dli_fname.is_null() {
            return false;
        }
        !libc::dlopen(info.dli_fname, libc::RTLD_NOW | libc::RTLD_NOLOAD | libc::RTLD_NODELETE).is_null()
    }
}
