//! Local Voice: prefer the discrete GPU when the transcription device is
//! automatic. Upstream's Auto lets the library pick, which on a laptop can be
//! the integrated GPU. See docs/benchmarks/stt.md.

use crate::engine_supervisor::DeviceInfo;
use crate::settings::TranscribeAcceleratorSetting;
use log::info;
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

    #[test]
    fn unlisted_devices_fall_back_to_upstream_auto() {
        assert_eq!(
            auto_device_key(TranscribeAcceleratorSetting::Auto, false, || None),
            None
        );
    }
}
