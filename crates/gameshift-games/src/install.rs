//! User-level installation of the implicit layer (no administrator rights): the library
//! goes to `$XDG_DATA_HOME/gameshift/layer/` and the manifest to
//! `$XDG_DATA_HOME/vulkan/implicit_layer.d/`. Files are replaced by rename, so a game
//! that already mapped the previous library keeps running unaffected.
use crate::{data_home, DISABLE_ENV, LAYER_NAME};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const LIBRARY_NAME: &str = "libgameshift_layer.so";
const MANIFEST_NAME: &str = "gameshift_layer.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    Installed,
    /// Installed, but different from the library bundled with this GameShift.
    Outdated,
    /// Manifest present but library missing or manifest pointing elsewhere.
    Broken,
}

pub struct Paths {
    pub library: PathBuf,
    pub manifest: PathBuf,
}
impl Paths {
    pub fn user() -> Option<Self> {
        Some(Self::under(&data_home()?))
    }
    pub fn under(data_home: &Path) -> Self {
        Self {
            library: data_home.join("gameshift/layer").join(LIBRARY_NAME),
            manifest: data_home.join("vulkan/implicit_layer.d").join(MANIFEST_NAME),
        }
    }
    pub fn manifest_json(&self) -> String {
        let manifest = serde_json::json!({
            "file_format_version": "1.1.2",
            "layer": {
                "name": LAYER_NAME,
                "type": "GLOBAL",
                "library_path": self.library,
                "api_version": "1.3.0",
                "implementation_version": "1",
                "description": "GameShift : statistiques des sessions de jeu (FPS, temps d’image)",
                "functions": {
                    "vkNegotiateLoaderLayerInterfaceVersion": "gameshift_layer_NegotiateLoaderLayerInterfaceVersion",
                    "vkGetInstanceProcAddr": "gameshift_layer_GetInstanceProcAddr",
                    "vkGetDeviceProcAddr": "gameshift_layer_GetDeviceProcAddr"
                },
                "disable_environment": { DISABLE_ENV: "1" }
            }
        });
        serde_json::to_string_pretty(&manifest).unwrap_or_default() + "\n"
    }
    pub fn status(&self, bundled: Option<&Path>) -> Status {
        let Ok(manifest) = fs::read_to_string(&self.manifest) else {
            return Status::NotInstalled;
        };
        if manifest != self.manifest_json() || !self.library.is_file() {
            return Status::Broken;
        }
        match bundled.and_then(|b| fs::read(b).ok()) {
            Some(data) if fs::read(&self.library).ok().as_deref() != Some(data.as_slice()) => Status::Outdated,
            _ => Status::Installed,
        }
    }
    pub fn install(&self, bundled: &Path) -> io::Result<()> {
        let data = fs::read(bundled)?;
        if !data.starts_with(b"\x7fELF") {
            return Err(io::Error::other("Bibliothèque du layer invalide"));
        }
        write_atomic(&self.library, &data)?;
        write_atomic(&self.manifest, self.manifest_json().as_bytes())
    }
    /// Removing the manifest disables the layer for every new launch.
    pub fn uninstall(&self) -> io::Result<()> {
        for path in [&self.manifest, &self.library] {
            match fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}
fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("Chemin sans parent"))?;
    fs::create_dir_all(parent)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = parent.join(format!(".{name}.tmp"));
    fs::write(&temporary, data)?;
    fs::rename(temporary, path)
}
/// Layer library shipped next to GameShift: `usr/lib/gameshift/` in the AppImage,
/// or beside the executable in a cargo build.
pub fn bundled_library() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join("../lib/gameshift").join(LIBRARY_NAME), dir.join(LIBRARY_NAME)]
        .into_iter()
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn install_detects_updates_and_uninstall_disables() {
        let base = std::env::temp_dir().join(format!("gameshift-install-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let bundled = base.join("bundled.so");
        fs::write(&bundled, b"\x7fELF-v1").unwrap();
        let paths = Paths::under(&base.join("data"));
        assert_eq!(paths.status(Some(&bundled)), Status::NotInstalled);
        paths.install(&bundled).unwrap();
        assert_eq!(paths.status(Some(&bundled)), Status::Installed);
        let manifest: serde_json::Value = serde_json::from_str(&fs::read_to_string(&paths.manifest).unwrap()).unwrap();
        assert_eq!(manifest["layer"]["library_path"], paths.library.to_string_lossy().as_ref());
        assert_eq!(manifest["layer"]["disable_environment"][DISABLE_ENV], "1");
        fs::write(&bundled, b"\x7fELF-v2").unwrap();
        assert_eq!(paths.status(Some(&bundled)), Status::Outdated);
        fs::remove_file(&paths.library).unwrap();
        assert_eq!(paths.status(Some(&bundled)), Status::Broken);
        paths.uninstall().unwrap();
        assert_eq!(paths.status(Some(&bundled)), Status::NotInstalled);
        fs::write(&bundled, b"not an elf").unwrap();
        assert!(paths.install(&bundled).is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
