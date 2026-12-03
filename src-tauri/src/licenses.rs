//! The license notices that travel with the app: `LICENSE` and
//! `THIRD_PARTY_NOTICES.md`, bundled as resources (`bundle.resources` in
//! `tauri.conf.json`) and opened from About with the default app. A local
//! file; nothing is fetched.

use tauri::{path::BaseDirectory, AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

/// The bundled third-party notices, relative to the resource directory.
pub const NOTICES: &str = "resources/THIRD_PARTY_NOTICES.md";

/// Opens the bundled third-party notices. Windows may have no app for
/// `.md`; then they open in Notepad.
#[specta::specta]
#[tauri::command]
pub fn open_license_notices(app: AppHandle) -> Result<(), String> {
    let path = app
        .path()
        .resolve(NOTICES, BaseDirectory::Resource)
        .map_err(|e| format!("Failed to find the license notices: {e}"))?;
    let path = path.to_string_lossy().to_string();
    let opened = app.opener().open_path(path.clone(), None::<String>);
    #[cfg(target_os = "windows")]
    let opened = opened.or_else(|_| app.opener().open_path(path, Some("notepad.exe")));
    opened.map_err(|e| format!("Failed to open the license notices: {e}"))
}

#[cfg(test)]
mod tests {
    use super::NOTICES;

    /// The installer must carry both files where `open_license_notices`
    /// looks for them.
    #[test]
    fn the_notices_and_license_are_bundled() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let resources = &conf["bundle"]["resources"];
        assert_eq!(resources["../THIRD_PARTY_NOTICES.md"], NOTICES);
        assert_eq!(resources["../LICENSE"], "resources/LICENSE");
        // Upstream's resources keep their layout.
        assert_eq!(resources["resources/"], "resources/");
    }
}
