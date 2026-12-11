//! Speech models download into the app's own data folder.
//!
//! hf-hub downloads to `HF_HOME`, which defaults to the shared
//! `%USERPROFILE%\.cache\huggingface`. An uninstaller doesn't know about that folder,
//! so a 705 MB model stayed on the disk after Local Voice was removed. At startup,
//! before anything downloads, `HF_HOME` is set to `<app data>\huggingface`. That
//! is what portable mode already does with its own folder.
//!
//! Some cases are left alone:
//! - portable mode, which already chose its folder;
//! - an `HF_HOME` the user set themselves;
//! - any OS other than Windows.
//!
//! Models already in the shared cache are still found there (see
//! `managers::model::hf_caches`), so nobody downloads a model twice.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The bundle identifier in `tauri.conf.json`: Tauri's app data folder is
/// `%APPDATA%\<identifier>`. A test keeps the two the same.
const IDENTIFIER: &str = "com.localvoice.app";

/// Set once by [`init`]: whether `HF_HOME` now points into the app's data folder.
static MOVED: OnceLock<bool> = OnceLock::new();

/// Call once at startup, after `portable::init` and before any model is looked up.
pub fn init() {
    let home = home_for(
        crate::portable::is_portable(),
        crate::portable::previous_hf_home().map(PathBuf::as_path),
        app_data_root().as_deref(),
    );
    if let Some(home) = &home {
        std::env::set_var("HF_HOME", home);
    }
    let _ = MOVED.set(home.is_some());
}

/// Whether models download into the app's data folder, leaving the shared cache
/// a place where existing models are only found.
pub fn moved() -> bool {
    MOVED.get().copied().unwrap_or(false)
}

/// The `HF_HOME` to set, or `None` to leave it as it is. An `HF_HOME` that is
/// already the app's own folder is ours, not the user's: a process the app
/// started inherits it.
fn home_for(
    portable: bool,
    user_hf_home: Option<&Path>,
    app_data_root: Option<&Path>,
) -> Option<PathBuf> {
    if portable {
        return None;
    }
    let home = app_data_root?.join(IDENTIFIER).join("huggingface");
    match user_hf_home {
        Some(user) if user != home => None,
        _ => Some(home),
    }
}

#[cfg(windows)]
fn app_data_root() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(not(windows))]
fn app_data_root() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_go_to_the_app_data_folder() {
        let root = Path::new(r"C:\Users\a\AppData\Roaming");
        assert_eq!(
            home_for(false, None, Some(root)),
            Some(root.join("com.localvoice.app").join("huggingface"))
        );
    }

    #[test]
    fn portable_mode_and_a_users_own_hf_home_are_left_alone() {
        let root = Path::new(r"C:\Users\a\AppData\Roaming");
        assert_eq!(home_for(true, None, Some(root)), None);
        assert_eq!(home_for(false, Some(Path::new(r"D:\hf")), Some(root)), None);
        assert_eq!(home_for(false, None, None), None);
    }

    #[test]
    fn an_inherited_hf_home_that_is_the_apps_own_stays_the_apps() {
        let root = Path::new(r"C:\Users\a\AppData\Roaming");
        let own = root.join("com.localvoice.app").join("huggingface");
        assert_eq!(home_for(false, Some(&own), Some(root)), Some(own.clone()));
    }

    #[test]
    fn the_identifier_is_the_bundle_identifier() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], IDENTIFIER);
    }
}
