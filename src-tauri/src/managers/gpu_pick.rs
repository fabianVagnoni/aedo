//! Local Voice: prefer the discrete GPU when the transcription device is
//! automatic. Upstream's Auto lets the library pick, which on a laptop can be
//! the integrated GPU. See docs/benchmarks/stt.md. Also tells the user, once
//! per app session, when dictation runs on the CPU (`DictationOnCpu`).

use crate::engine_supervisor::{DeviceInfo, LoadedInfo};
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::TranscribeAcceleratorSetting;
use log::{info, warn};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::AppHandle;
use transcribe_cpp::DeviceType;

/// The key of the discrete GPU with the most memory, or `None` if the host
/// has none (then upstream's Auto behaviour stands). Integrated GPUs are never
/// preferred.
pub fn preferred_gpu_key(devices: &[DeviceInfo]) -> Option<String> {
    devices
        .iter()
        .filter(|d| d.device_type == DeviceType::Gpu)
        .max_by_key(|d| d.memory_total)
        .map(|d| d.key.clone())
}

/// The label (e.g. "NVIDIA GeForce RTX 5070 Laptop GPU") of the device with
/// `key`, if it is listed.
pub fn device_name(devices: &[DeviceInfo], key: &str) -> Option<String> {
    devices
        .iter()
        .find(|d| d.key == key)
        .map(|d| d.label().to_string())
}

/// Whether to tell the user that dictation runs on the CPU (spec 8.8): the
/// loaded model (`on_gpu`, `None` when none is loaded) is on the CPU and it
/// wasn't said yet this session.
pub fn cpu_notice_due(on_gpu: Option<bool>, reported: bool) -> bool {
    on_gpu == Some(false) && !reported
}

/// Why the dictation model runs on the CPU, the notice's detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuReason {
    SetToCpu,
    HostWithoutGpu,
    NoGpu,
    GpuFailed,
}

impl CpuReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SetToCpu => "speech recognition is set to the CPU",
            Self::HostWithoutGpu => {
                "this computer can't run speech recognition on its graphics card"
            }
            Self::NoGpu => "no graphics card was found",
            Self::GpuFailed => "the graphics card failed or couldn't load the model",
        }
    }
}

/// Why a model loaded on the CPU, from the setting, the host check and the
/// devices the engine listed (called only when needed).
pub fn cpu_reason(
    setting: TranscribeAcceleratorSetting,
    gpu_disabled: bool,
    devices: impl FnOnce() -> Option<Vec<DeviceInfo>>,
) -> CpuReason {
    if setting == TranscribeAcceleratorSetting::Cpu {
        return CpuReason::SetToCpu;
    }
    if gpu_disabled {
        return CpuReason::HostWithoutGpu;
    }
    match devices() {
        Some(devices) if devices.iter().any(DeviceInfo::is_gpu) => CpuReason::GpuFailed,
        _ => CpuReason::NoGpu,
    }
}

/// `DictationOnCpu` was raised this app session.
static CPU_REPORTED: AtomicBool = AtomicBool::new(false);

/// Raises `DictationOnCpu` once per app session if the model in `loaded`
/// runs on the CPU (see [`cpu_notice_due`]), with [`cpu_reason`] as its
/// detail; clears it once a model loads on a GPU. Called after a model loads
/// and after each transcription, which may run on a CPU worker that replaced
/// one the GPU crashed.
pub fn report_cpu(
    app: &AppHandle,
    loaded: Option<&LoadedInfo>,
    gpu_disabled: bool,
    devices: impl FnOnce() -> Option<Vec<DeviceInfo>>,
) {
    let on_gpu = loaded.map(|info| info.on_gpu);
    if on_gpu == Some(true) {
        notices::clear_matching(app, NoticeSource::Model, Some(NoticeCode::DictationOnCpu));
        return;
    }
    if !cpu_notice_due(on_gpu, CPU_REPORTED.load(Ordering::SeqCst))
        || CPU_REPORTED.swap(true, Ordering::SeqCst)
    {
        return;
    }
    let setting = crate::settings::get_settings(app).transcribe_accelerator;
    let reason = cpu_reason(setting, gpu_disabled, devices);
    warn!("dictation runs on the CPU: {}", reason.as_str());
    notices::raise(
        app,
        Notice::new(NoticeCode::DictationOnCpu, NoticeSource::Model)
            .with_detail(reason.as_str().to_string()),
    );
}

/// The device key to load on when the setting is `Auto`, or `None` to leave
/// device selection to upstream. `devices` is only called when it is needed.
pub fn auto_device_key(
    setting: TranscribeAcceleratorSetting,
    gpu_disabled: bool,
    devices: impl FnOnce() -> Option<Vec<DeviceInfo>>,
) -> Option<String> {
    if gpu_disabled || setting != TranscribeAcceleratorSetting::Auto {
        return None;
    }
    let devices = devices()?;
    let key = preferred_gpu_key(&devices)?;
    if let Some(d) = devices.iter().find(|d| d.key == key) {
        info!("preferring discrete GPU {} [{}]", d.label(), key);
    }
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;

    fn dev(name: &str, device_type: DeviceType, memory_gb: u64) -> DeviceInfo {
        let device_id = format!("0000:{name}");
        DeviceInfo {
            name: name.to_string(),
            description: name.to_string(),
            kind: "vulkan".to_string(),
            device_type,
            device_id: Some(device_id.clone()),
            memory_total: memory_gb * GB,
            index: None,
            key: key_of(name),
        }
    }

    fn key_of(name: &str) -> String {
        format!(r#"["vulkan","id","0000:{name}"]"#)
    }

    #[test]
    fn device_name_is_the_label_of_the_keyed_device() {
        let devices = laptop().unwrap();
        assert_eq!(
            device_name(&devices, &key_of("RTX 5070")),
            Some("RTX 5070".to_string())
        );
        assert_eq!(device_name(&devices, &key_of("gone")), None);
    }

    #[test]
    fn discrete_gpu_beats_integrated() {
        let devices = [
            dev("Radeon 860M", DeviceType::Igpu, 2),
            dev("RTX 5070", DeviceType::Gpu, 8),
        ];
        assert_eq!(preferred_gpu_key(&devices), Some(key_of("RTX 5070")));
    }

    #[test]
    fn integrated_only_gives_none() {
        let devices = [dev("Radeon 860M", DeviceType::Igpu, 2)];
        assert_eq!(preferred_gpu_key(&devices), None);
    }

    #[test]
    fn no_devices_gives_none() {
        assert_eq!(preferred_gpu_key(&[]), None);
    }

    #[test]
    fn cpu_and_accel_are_ignored() {
        let devices = [
            dev("CPU", DeviceType::Cpu, 64),
            dev("BLAS", DeviceType::Accel, 64),
        ];
        assert_eq!(preferred_gpu_key(&devices), None);
    }

    #[test]
    fn most_memory_wins_among_discrete_gpus() {
        let devices = [
            dev("Small", DeviceType::Gpu, 8),
            dev("Big", DeviceType::Gpu, 12),
        ];
        assert_eq!(preferred_gpu_key(&devices), Some(key_of("Big")));
        let reversed = [devices[1].clone(), devices[0].clone()];
        assert_eq!(preferred_gpu_key(&reversed), Some(key_of("Big")));
    }

    fn laptop() -> Option<Vec<DeviceInfo>> {
        Some(vec![
            dev("Radeon 860M", DeviceType::Igpu, 2),
            dev("RTX 5070", DeviceType::Gpu, 8),
        ])
    }

    #[test]
    fn auto_setting_uses_the_discrete_gpu() {
        assert_eq!(
            auto_device_key(TranscribeAcceleratorSetting::Auto, false, laptop),
            Some(key_of("RTX 5070"))
        );
    }

    #[test]
    fn explicit_choices_are_left_alone_and_not_even_listed() {
        for setting in [
            TranscribeAcceleratorSetting::Cpu,
            TranscribeAcceleratorSetting::Gpu,
        ] {
            let key = auto_device_key(setting, false, || panic!("devices must not be listed"));
            assert_eq!(key, None);
        }
    }

    #[test]
    fn disabled_gpu_host_is_left_alone() {
        let key = auto_device_key(TranscribeAcceleratorSetting::Auto, true, || {
            panic!("devices must not be listed")
        });
        assert_eq!(key, None);
    }

    /// Review fix (I3, spec 8.8): a dictation model on the CPU is reported
    /// once per app session, whatever the machine has.
    #[test]
    fn the_cpu_is_reported_once_per_session_when_the_model_runs_there() {
        assert!(
            cpu_notice_due(Some(false), false),
            "on the CPU, not yet said"
        );
        assert!(!cpu_notice_due(Some(false), true), "said once already");
        assert!(!cpu_notice_due(Some(true), false), "on a GPU");
        assert!(!cpu_notice_due(None, false), "no model loaded");
    }

    #[test]
    fn the_notice_says_why_the_model_is_on_the_cpu() {
        use TranscribeAcceleratorSetting::{Auto, Cpu};
        let none = || Some(vec![dev("CPU", DeviceType::Cpu, 64)]);
        assert_eq!(cpu_reason(Cpu, false, laptop), CpuReason::SetToCpu);
        assert_eq!(cpu_reason(Auto, true, laptop), CpuReason::HostWithoutGpu);
        assert_eq!(cpu_reason(Auto, false, none), CpuReason::NoGpu);
        assert_eq!(cpu_reason(Auto, false, || None), CpuReason::NoGpu);
        assert_eq!(cpu_reason(Auto, false, laptop), CpuReason::GpuFailed);
        assert!(!CpuReason::GpuFailed.as_str().is_empty());
    }

    #[test]
    fn unlisted_devices_fall_back_to_upstream_auto() {
        assert_eq!(
            auto_device_key(TranscribeAcceleratorSetting::Auto, false, || None),
            None
        );
    }
}
