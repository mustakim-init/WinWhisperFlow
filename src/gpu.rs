use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct GpuInfo {
    /// Human-readable adapter name, e.g. "Radeon RX 580 Series".
    pub name: String,
    /// Acceleration backend: "Vulkan", "CUDA", "Metal" or "ROCm".
    pub backend: String,
    /// Device memory in bytes (0 when not reported).
    pub memory: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct HardwareInfo {
    pub cpu_name: String,
    pub cpu_cores: u32,
    pub cpu_threads: u32,
    pub total_ram: u64,
    /// GPU devices the speech engine can run on. Empty when the build has no
    /// GPU backend or the machine has no compatible GPU.
    pub gpus: Vec<GpuInfo>,
    /// True when this build includes a GPU backend (Vulkan, CUDA, Metal or ROCm).
    pub gpu_build: bool,
}

#[cfg(target_os = "windows")]
pub fn get_total_ram() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            mem.ullTotalPhys
        } else {
            0
        }
    }
}

#[cfg(target_os = "linux")]
pub fn get_total_ram() -> u64 {
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
        return 0;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest
                .split_whitespace()
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            return kb.saturating_mul(1024);
        }
    }
    0
}

#[cfg(target_os = "macos")]
pub fn get_total_ram() -> u64 {
    sysctl_u64("hw.memsize").unwrap_or(0)
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub fn get_total_ram() -> u64 {
    0
}

#[cfg(target_os = "windows")]
pub fn get_cpu_name() -> String {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    unsafe {
        let sub = wide("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
        let val = wide("ProcessorNameString");
        let mut buf = [0u16; 512];
        let mut size = (buf.len() * 2) as u32;
        let st = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sub.as_ptr()),
            PCWSTR(val.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            Some(&mut size),
        );
        if st.is_ok() && size > 2 {
            let len = (size as usize / 2).min(buf.len());
            let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
            return String::from_utf16_lossy(&buf[..end]).trim().to_string();
        }
    }
    String::new()
}

#[cfg(target_os = "linux")]
pub fn get_cpu_name() -> String {
    let Ok(text) = std::fs::read_to_string("/proc/cpuinfo") else {
        return String::new();
    };
    for line in text.lines() {
        if let Some((key, value)) = line.split_once(':') {
            if key.trim() == "model name" {
                return value.trim().to_string();
            }
        }
    }
    String::new()
}

#[cfg(target_os = "macos")]
pub fn get_cpu_name() -> String {
    sysctl_string("machdep.cpu.brand_string").unwrap_or_default()
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub fn get_cpu_name() -> String {
    String::new()
}

#[cfg(target_os = "windows")]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(target_os = "macos")]
fn sysctl_string(key: &str) -> Option<String> {
    let out = std::process::Command::new("sysctl").args(["-n", key]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(target_os = "macos")]
fn sysctl_u64(key: &str) -> Option<u64> {
    sysctl_string(key)?.parse().ok()
}

pub fn logical_threads() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1)
}

/// Physical core count (not hyper-threads) when the OS can report it.
pub fn physical_cores() -> u32 {
    let threads = logical_threads();
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::System::SystemInformation::{
            GetLogicalProcessorInformationEx, RelationProcessorCore,
            SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
        };
        unsafe {
            let mut len = 0u32;
            let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut len);
            if len > 0 {
                let mut buf = vec![0u8; len as usize];
                let ptr = buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX;
                if GetLogicalProcessorInformationEx(RelationProcessorCore, Some(ptr), &mut len)
                    .is_ok()
                {
                    let mut offset = 0usize;
                    let mut cores = 0u32;
                    while offset + 8 <= buf.len() {
                        let size =
                            std::ptr::read_unaligned(buf.as_ptr().add(offset + 4) as *const u32)
                                as usize;
                        if size == 0 || offset + size > buf.len() {
                            break;
                        }
                        cores += 1;
                        offset += size;
                    }
                    if cores > 0 {
                        return cores;
                    }
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/cpuinfo") {
            let mut pairs = std::collections::HashSet::new();
            let mut phys = String::new();
            for line in text.lines() {
                let Some((key, value)) = line.split_once(':') else {
                    continue;
                };
                let key = key.trim();
                let value = value.trim().to_string();
                if key == "physical id" {
                    phys = value;
                } else if key == "core id" {
                    pairs.insert((phys.clone(), value));
                }
            }
            if !pairs.is_empty() {
                return pairs.len() as u32;
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(n) = sysctl_u64("hw.physicalcpu") {
            if n > 0 {
                return n as u32;
            }
        }
    }
    (threads / 2).max(1)
}

/// Ask the speech engine which GPU devices are usable right now.
pub fn detect_gpus() -> Vec<GpuInfo> {
    let mut out = Vec::new();
    for dev in transcribe_cpp::devices() {
        let kind = dev.kind.to_lowercase();
        let backend = match kind.as_str() {
            "cuda" => "CUDA",
            "vulkan" => "Vulkan",
            "metal" => "Metal",
            "rocm" => "ROCm",
            "sycl" => "SYCL",
            _ => continue,
        };
        let name = if dev.description.trim().is_empty() {
            dev.name.clone()
        } else {
            dev.description.trim().to_string()
        };
        out.push(GpuInfo {
            name,
            backend: backend.to_string(),
            memory: dev.memory_total,
        });
    }
    // Prefer CUDA (NVIDIA) then Metal/Vulkan, matching the engine's backend order.
    out.sort_by_key(|g| match g.backend.as_str() {
        "CUDA" => 0,
        "Metal" | "Vulkan" => 1,
        _ => 2,
    });
    out
}

/// True when this build was compiled with any GPU backend (even if the
/// machine currently has no compatible GPU).
pub fn gpu_build_available() -> bool {
    use transcribe_cpp::BackendMask;
    let gpu_bits = BackendMask::VULKAN.bits()
        | BackendMask::CUDA.bits()
        | BackendMask::ROCM.bits()
        | BackendMask::METAL.bits();
    transcribe_cpp::allowed_backends().bits() & gpu_bits != 0
}

pub fn collect_hardware() -> HardwareInfo {
    let threads = logical_threads();
    let gpus = detect_gpus();
    HardwareInfo {
        cpu_name: get_cpu_name(),
        cpu_cores: physical_cores().max(1),
        cpu_threads: threads,
        total_ram: get_total_ram(),
        gpu_build: gpu_build_available(),
        gpus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_snapshot_is_sane() {
        let hw = collect_hardware();
        assert!(hw.cpu_threads >= 1);
        assert!(hw.cpu_cores >= 1);
        assert!(hw.cpu_cores <= hw.cpu_threads.max(hw.cpu_cores));
    }
}
