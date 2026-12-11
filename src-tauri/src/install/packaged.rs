//! Local Voice installed from the Microsoft Store runs as an MSIX package (see
//! `packaging/msix/`). Inside a package, Windows ignores the `Run` key that
//! tauri-plugin-autostart writes, so *Start at sign-in* turns the manifest's
//! startup task on and off instead.

use std::sync::OnceLock;

/// The `TaskId` of the startup task in `packaging/msix/AppxManifest.xml`.
pub const STARTUP_TASK_ID: &str = "LocalVoiceStartup";

/// Whether this process runs from an MSIX package.
pub fn is_packaged() -> bool {
    static PACKAGED: OnceLock<bool> = OnceLock::new();
    *PACKAGED.get_or_init(platform::is_packaged)
}

/// Turns the package's startup task on or off and returns its state after.
///
/// The person can turn it off in Task Manager's *Startup apps*. After that the app
/// can't turn it back on; only they can, and the state says `DisabledByUser`.
pub fn set_startup_task(enabled: bool) -> Result<String, String> {
    platform::set_startup_task(enabled)
}

#[cfg(windows)]
mod platform {
    use windows::core::HSTRING;
    use windows::ApplicationModel::StartupTask;
    use windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    pub fn is_packaged() -> bool {
        let mut len = 0u32;
        // Too small a buffer when packaged; no package otherwise.
        let rc = unsafe { GetCurrentPackageFullName(&mut len, None) };
        rc != APPMODEL_ERROR_NO_PACKAGE
    }

    pub fn set_startup_task(enabled: bool) -> Result<String, String> {
        // Its own thread in the multithreaded apartment: waiting on a WinRT operation
        // from the UI thread's single-threaded apartment isn't allowed.
        std::thread::spawn(move || -> windows::core::Result<String> {
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            let task = StartupTask::GetAsync(&HSTRING::from(super::STARTUP_TASK_ID))?.get()?;
            let state = if enabled {
                task.RequestEnableAsync()?.get()?
            } else {
                task.Disable()?;
                task.State()?
            };
            Ok(format!("{state:?}"))
        })
        .join()
        .map_err(|_| "the startup task thread panicked".to_string())?
        .map_err(|e| e.to_string())
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn is_packaged() -> bool {
        false
    }

    pub fn set_startup_task(_enabled: bool) -> Result<String, String> {
        Err("packages exist only on Windows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_process_is_not_packaged() {
        assert!(!is_packaged());
    }

    #[test]
    fn the_startup_task_id_is_the_manifests() {
        let manifest = include_str!("../../packaging/msix/AppxManifest.xml");
        assert!(manifest.contains(&format!("TaskId=\"{STARTUP_TASK_ID}\"")));
    }
}
