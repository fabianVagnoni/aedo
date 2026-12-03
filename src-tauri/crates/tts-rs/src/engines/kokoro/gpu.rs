//! Whether Kokoro may run on the GPU through ONNX Runtime's WebGPU provider.
//!
//! WebGPU (Dawn) runs inside the calling process, so two things are checked
//! before a WebGPU session is created:
//!
//! - **The DirectX shader compiler.** Dawn's Direct3D 12 backend loads
//!   `dxcompiler.dll` and `dxil.dll` from beside `onnxruntime.dll`; without
//!   them the process aborts instead of returning an error.
//! - **The adapter.** Dawn takes the first adapter DXGI lists in
//!   high-performance order. That is the discrete GPU on a laptop with two,
//!   but it can be the integrated one (a per-app graphics preference, or no
//!   discrete GPU at all). WebGPU is used only if that adapter is an NVIDIA
//!   GPU, or an AMD or Intel GPU with at least 2 GiB of its own memory; never
//!   one without dedicated memory. Otherwise Kokoro runs on the CPU.

use std::path::Path;

/// The DLLs Dawn needs beside `onnxruntime.dll` on Direct3D 12.
pub const WEBGPU_DLLS: [&str; 2] = ["dxcompiler.dll", "dxil.dll"];

const NVIDIA: u32 = 0x10DE;
const AMD: u32 = 0x1002;
const INTEL: u32 = 0x8086;
/// Dedicated memory an AMD or Intel adapter needs to count as discrete.
const MIN_OTHER_VRAM: u64 = 2 * 1024 * 1024 * 1024;

/// A graphics adapter as DXGI describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    pub name: String,
    pub vendor_id: u32,
    /// `DedicatedVideoMemory`, bytes.
    pub dedicated_vram: u64,
    /// The software rasterizer (Microsoft Basic Render Driver).
    pub software: bool,
}

/// The DLLs of [`WEBGPU_DLLS`] for which `exists` is false.
pub fn missing_dlls(exists: impl Fn(&str) -> bool) -> Vec<&'static str> {
    WEBGPU_DLLS.into_iter().filter(|n| !exists(n)).collect()
}

/// [`missing_dlls`] in the directory of `runtime` (`onnxruntime.dll`).
pub fn missing_beside(runtime: &Path) -> Vec<&'static str> {
    let dir = runtime.parent().unwrap_or(Path::new("."));
    missing_dlls(|name| dir.join(name).is_file())
}

/// The adapter Dawn would use (the first hardware adapter of `adapters`, in
/// high-performance order) if Kokoro may run on it; otherwise why not.
pub fn pick_adapter(adapters: &[Adapter]) -> Result<&Adapter, String> {
    let Some(first) = adapters.iter().find(|a| !a.software) else {
        return Err("no hardware graphics adapter".to_string());
    };
    let mib = first.dedicated_vram / (1024 * 1024);
    let accepted = first.dedicated_vram > 0
        && match first.vendor_id {
            NVIDIA => true,
            AMD | INTEL => first.dedicated_vram >= MIN_OTHER_VRAM,
            _ => false,
        };
    if accepted {
        Ok(first)
    } else {
        Err(format!(
            "the high-performance adapter is {} (vendor {:#06x}, {mib} MiB dedicated), \
             not a discrete GPU",
            first.name, first.vendor_id
        ))
    }
}

/// The adapters in the order Dawn considers them: DXGI's high-performance
/// order (`EnumAdapterByGpuPreference`).
#[cfg(windows)]
pub fn high_performance_adapters() -> Result<Vec<Adapter>, String> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory6, DXGI_ADAPTER_FLAG_SOFTWARE,
        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
    };
    // SAFETY: plain COM calls; every out-value is owned by the returned
    // interfaces or copied into `desc`.
    unsafe {
        let factory: IDXGIFactory6 =
            CreateDXGIFactory1().map_err(|e| format!("DXGI factory: {e}"))?;
        let mut adapters = Vec::new();
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                i,
                DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            ) else {
                break; // DXGI_ERROR_NOT_FOUND after the last one
            };
            let desc = adapter
                .GetDesc1()
                .map_err(|e| format!("DXGI adapter {i}: {e}"))?;
            let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(128);
            adapters.push(Adapter {
                name: String::from_utf16_lossy(&desc.Description[..len]),
                vendor_id: desc.VendorId,
                dedicated_vram: desc.DedicatedVideoMemory as u64,
                software: desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
            });
        }
        Ok(adapters)
    }
}

#[cfg(not(windows))]
pub fn high_performance_adapters() -> Result<Vec<Adapter>, String> {
    Err("WebGPU is only used on Windows (Direct3D 12)".to_string())
}

/// The adapter Kokoro would run on with WebGPU, or why it must use the CPU:
/// [`missing_beside`] and [`pick_adapter`] over [`high_performance_adapters`].
pub fn webgpu_adapter(runtime: &Path) -> Result<Adapter, Refusal> {
    let missing = missing_beside(runtime);
    if !missing.is_empty() {
        return Err(Refusal::MissingDlls(missing.join(", ")));
    }
    let adapters = high_performance_adapters().map_err(Refusal::NoAdapter)?;
    pick_adapter(&adapters)
        .cloned()
        .map_err(Refusal::NoAdapter)
}

/// Why WebGPU is not used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The shader compiler DLLs are not beside `onnxruntime.dll`: a broken
    /// runtime directory (using WebGPU would abort the process).
    MissingDlls(String),
    /// No acceptable adapter (an integrated GPU first, or none).
    NoAdapter(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingDlls(names) => write!(f, "{names} missing beside onnxruntime.dll"),
            Self::NoAdapter(reason) => f.write_str(reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn adapter(name: &str, vendor_id: u32, vram: u64) -> Adapter {
        Adapter {
            name: name.to_string(),
            vendor_id,
            dedicated_vram: vram,
            software: false,
        }
    }

    fn basic_render() -> Adapter {
        Adapter {
            software: true,
            ..adapter("Microsoft Basic Render Driver", 0x1414, 0)
        }
    }

    /// `cargo test --features kokoro lists_this -- --ignored --nocapture`
    #[test]
    #[ignore = "prints this machine's adapters"]
    fn lists_this_machines_adapters() {
        let adapters = high_performance_adapters().unwrap();
        for a in &adapters {
            println!("{a:?}");
        }
        println!("decision: {:?}", pick_adapter(&adapters));
        assert!(!adapters.is_empty());
    }

    #[test]
    fn both_dlls_present_is_nothing_missing() {
        assert!(missing_dlls(|_| true).is_empty());
    }

    #[test]
    fn each_missing_dll_is_named() {
        assert_eq!(missing_dlls(|n| n != "dxil.dll"), ["dxil.dll"]);
        assert_eq!(missing_dlls(|_| false), ["dxcompiler.dll", "dxil.dll"]);
    }

    #[test]
    fn the_laptop_uses_its_nvidia_gpu() {
        let adapters = [
            adapter("NVIDIA GeForce RTX 5070 Laptop GPU", NVIDIA, 8 * GIB),
            adapter("AMD Radeon 860M Graphics", AMD, 512 * 1024 * 1024),
            basic_render(),
        ];
        assert_eq!(pick_adapter(&adapters).unwrap().vendor_id, NVIDIA);
    }

    #[test]
    fn an_integrated_gpu_first_means_the_cpu() {
        // A per-app preference can put the integrated GPU first.
        let adapters = [
            adapter("AMD Radeon 860M Graphics", AMD, 512 * 1024 * 1024),
            adapter("NVIDIA GeForce RTX 5070 Laptop GPU", NVIDIA, 8 * GIB),
        ];
        let reason = pick_adapter(&adapters).unwrap_err();
        assert!(reason.contains("AMD Radeon 860M Graphics"), "{reason}");
    }

    #[test]
    fn discrete_amd_and_intel_gpus_are_accepted() {
        assert!(pick_adapter(&[adapter("AMD Radeon RX 7800 XT", AMD, 16 * GIB)]).is_ok());
        assert!(pick_adapter(&[adapter("Intel Arc A770", INTEL, 16 * GIB)]).is_ok());
        assert!(pick_adapter(&[adapter("AMD 2 GiB", AMD, 2 * GIB)]).is_ok());
    }

    #[test]
    fn small_amd_and_intel_gpus_are_not() {
        assert!(pick_adapter(&[adapter("Intel UHD Graphics", INTEL, 128 * 1024 * 1024)]).is_err());
        assert!(pick_adapter(&[adapter("AMD 1.9 GiB", AMD, 2 * GIB - 1)]).is_err());
    }

    #[test]
    fn no_dedicated_memory_is_never_accepted() {
        assert!(pick_adapter(&[adapter("NVIDIA without VRAM", NVIDIA, 0)]).is_err());
    }

    #[test]
    fn other_vendors_are_not_accepted() {
        assert!(pick_adapter(&[adapter("Qualcomm Adreno", 0x5143, 4 * GIB)]).is_err());
    }

    #[test]
    fn the_software_rasterizer_is_skipped_and_never_chosen() {
        let adapters = [basic_render(), adapter("NVIDIA", NVIDIA, 8 * GIB)];
        assert_eq!(pick_adapter(&adapters).unwrap().vendor_id, NVIDIA);
        assert!(pick_adapter(&[basic_render()]).is_err());
        assert!(pick_adapter(&[]).is_err());
    }
}
