//! Unpacks the espeak-ng installer ([`super::ESPEAK`]) into a directory
//! without installing it.
//!
//! espeak-ng ships for Windows only as an MSI. `msiexec /a` (an
//! "administrative install") copies the files out of it without touching the
//! registry or Program Files and needs no elevation. The result is
//! `espeak-ng.exe` beside its `espeak-ng-data` directory, which `tts-rs`
//! runs as a separate program (espeak-ng is GPL-3.0; it is never linked).

use std::fs;
use std::path::{Path, PathBuf};

/// The espeak-ng program and the directory that holds `espeak-ng-data`.
#[derive(Debug, Clone)]
pub struct Unpacked {
    pub exe: PathBuf,
    pub data_root: PathBuf,
}

/// Unpacks the verified installer at `msi` next to itself (`<name>/`, once:
/// a marker holding the installer's SHA-256 records success) and returns
/// where the program is.
pub fn unpack(msi: &Path, sha256: &str) -> Result<Unpacked, String> {
    // msiexec cannot open a path with `..` in it (error 1619).
    let msi = &std::path::absolute(msi).map_err(|e| format!("{}: {e}", msi.display()))?;
    let target = msi.with_extension("");
    let marker = target.join(".unpacked");
    if fs::read_to_string(&marker).is_ok_and(|m| m.trim() == sha256) {
        if let Some(found) = find(&target) {
            return Ok(found);
        }
    }

    let tmp = target.with_extension("unpacking");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| format!("create {}: {e}", tmp.display()))?;
    let result = run_msiexec(msi, &tmp).and_then(|()| {
        find(&tmp).ok_or_else(|| "the espeak-ng installer had no espeak-ng.exe".to_string())
    });
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    // An administrative install leaves a copy of the installer behind.
    if let Some(name) = msi.file_name() {
        let _ = fs::remove_file(tmp.join(name));
    }
    let _ = fs::remove_dir_all(&target);
    fs::rename(&tmp, &target).map_err(|e| format!("move into {}: {e}", target.display()))?;
    fs::write(&marker, sha256).map_err(|e| format!("write {}: {e}", marker.display()))?;
    find(&target).ok_or_else(|| format!("espeak-ng.exe vanished from {}", target.display()))
}

/// `espeak-ng.exe` with `espeak-ng-data` beside it, at most two levels down
/// (the installer puts both in `eSpeak NG\`).
fn find(dir: &Path) -> Option<Unpacked> {
    let here = |d: &Path| {
        (d.join("espeak-ng.exe").is_file() && d.join("espeak-ng-data").is_dir()).then(|| Unpacked {
            exe: d.join("espeak-ng.exe"),
            data_root: d.to_path_buf(),
        })
    };
    if let Some(found) = here(dir) {
        return Some(found);
    }
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = here(&path) {
                return Some(found);
            }
        }
    }
    None
}

#[cfg(windows)]
fn run_msiexec(msi: &Path, target: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let msiexec = PathBuf::from(system).join("System32").join("msiexec.exe");
    // msiexec parses its own command line: the property needs its quotes
    // around the value only, which `arg` would not produce.
    let status = std::process::Command::new(msiexec)
        .creation_flags(CREATE_NO_WINDOW)
        .raw_arg(format!(
            "/a \"{}\" /qn TARGETDIR=\"{}\"",
            msi.display(),
            target.display()
        ))
        .status()
        .map_err(|e| format!("could not run msiexec: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        // 1618: another installation is in progress; worth a later retry.
        Err(format!("msiexec could not unpack espeak-ng ({status})"))
    }
}

#[cfg(not(windows))]
fn run_msiexec(_msi: &Path, _target: &Path) -> Result<(), String> {
    Err("espeak-ng is only packaged for Windows".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_program_one_level_down() {
        let dir = tempfile::TempDir::new().unwrap();
        let home = dir.path().join("eSpeak NG");
        fs::create_dir_all(home.join("espeak-ng-data")).unwrap();
        fs::write(home.join("espeak-ng.exe"), b"").unwrap();

        let found = find(dir.path()).unwrap();

        assert_eq!(found.exe, home.join("espeak-ng.exe"));
        assert_eq!(found.data_root, home);
    }

    #[test]
    fn a_directory_without_data_is_not_espeak() {
        let dir = tempfile::TempDir::new().unwrap();
        fs::write(dir.path().join("espeak-ng.exe"), b"").unwrap();
        assert!(find(dir.path()).is_none());
    }
}
