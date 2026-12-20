//! AMDGPU OverDrive switch: one fixed modprobe.d file, then the boot image rebuilt.
//!
//! OverDrive (bit 0x4000 of `amdgpu.ppfeaturemask`) exposes fan, clock and voltage
//! controls. GameShift only ever writes [`CONF`], keeps every other bit of the mask in
//! use, refuses when the mask is set elsewhere, and takes effect at the next boot.
use std::{fs, path::Path};

pub const CONF: &str = "/etc/modprobe.d/99-gameshift-overdrive.conf";
pub const BIT: u64 = 0x4000;
const MASK: &str = "/sys/module/amdgpu/parameters/ppfeaturemask";

/// Mask the driver runs with now, when amdgpu is loaded.
/// State seen by an unprivileged user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// No amdgpu driver loaded.
    Absent,
    Active,
    Inactive,
    /// GameShift's file is in place, the driver still runs without OverDrive.
    PendingReboot,
    /// OverDrive still on, GameShift's file removed: off after the next boot.
    PendingOff,
    /// Inactive, but the mask is set elsewhere (shown in the message).
    Elsewhere(String),
}
pub fn state() -> State {
    let Some(mask) = active_mask() else { return State::Absent };
    let ours = Path::new(CONF).exists();
    match (mask & BIT != 0, ours) {
        (true, false) if set_elsewhere().is_none() && was_ours() => State::PendingOff,
        (true, _) => State::Active,
        (false, true) => State::PendingReboot,
        (false, false) => set_elsewhere().map_or(State::Inactive, State::Elsewhere),
    }
}
/// Marker left when GameShift turns OverDrive off, until the next boot.
const OFF_MARKER: &str = "/run/gameshift-overdrive-off";
fn was_ours() -> bool {
    Path::new(OFF_MARKER).exists()
}
pub fn mark_off() {
    let _ = fs::write(OFF_MARKER, b"");
}
pub fn active_mask() -> Option<u64> {
    let text = fs::read_to_string(MASK).ok()?;
    u64::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
}
/// A ppfeaturemask set outside GameShift: kernel command line or another modprobe file.
pub fn set_elsewhere() -> Option<String> {
    if fs::read_to_string("/proc/cmdline").is_ok_and(|c| c.contains("amdgpu.ppfeaturemask")) {
        return Some("ligne de démarrage du noyau".into());
    }
    for directory in ["/etc/modprobe.d", "/usr/lib/modprobe.d", "/run/modprobe.d", "/lib/modprobe.d"] {
        let Ok(entries) = fs::read_dir(directory) else { continue };
        for entry in entries.flatten().take(512) {
            let path = entry.path();
            if path == Path::new(CONF) || path.extension().is_none_or(|e| e != "conf") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else { continue };
            if text
                .lines()
                .map(str::trim)
                .any(|l| !l.starts_with('#') && l.contains("amdgpu") && l.contains("ppfeaturemask"))
            {
                return Some(path.display().to_string());
            }
        }
    }
    None
}
pub fn content(mask: u64) -> String {
    format!(
        "# GameShift : OverDrive AMDGPU (ventilation, fréquences, tension).\n\
         # Retiré par GameShift › Réglages › OverDrive ou en supprimant ce fichier.\n\
         options amdgpu ppfeaturemask=0x{:x}\n",
        mask | BIT
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_overdrive_bit_is_added_to_the_current_mask() {
        assert!(content(0xfff7bfff).contains("ppfeaturemask=0xfff7ffff"));
        assert!(content(0xfff7ffff).contains("ppfeaturemask=0xfff7ffff"));
        assert_eq!(content(0).lines().filter(|l| l.starts_with("options")).count(), 1);
    }
}
