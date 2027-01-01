use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSnapshot {
    pub os: &'static str,
    pub arch: &'static str,
    pub family: &'static str,
    pub data_dir: String,
    pub db_path: String,
}

/// Safe read-only Windows system boundary.
/// Arbitrary shell execution is intentionally absent in Milestone 1.
pub struct WindowsAgent;

impl WindowsAgent {
    pub fn snapshot(data_dir: &str, db_path: &str) -> SystemSnapshot {
        SystemSnapshot {
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            family: std::env::consts::FAMILY,
            data_dir: data_dir.to_string(),
            db_path: db_path.to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceSnapshot {
    pub total_memory_bytes: Option<u64>,
    pub available_memory_bytes: Option<u64>,
    pub memory_load_percent: Option<u32>,
    pub battery_percent: Option<u8>,
    pub battery_status: Option<String>,
    pub cpu_kernel_100ns: Option<u64>,
    pub cpu_user_100ns: Option<u64>,
    pub sampled_at: String,
}

/// Returns read-only operating-system counters. Unsupported fields remain None rather than
/// being fabricated or inferred from unrelated metrics.
pub fn resource_snapshot() -> ResourceSnapshot {
    #[cfg(windows)]
    {
        windows_resources()
    }
    #[cfg(not(windows))]
    {
        ResourceSnapshot {
            total_memory_bytes: None,
            available_memory_bytes: None,
            memory_load_percent: None,
            battery_percent: None,
            battery_status: None,
            cpu_kernel_100ns: None,
            cpu_user_100ns: None,
            sampled_at: chrono::Utc::now().to_rfc3339(),
        }
    }
}

#[cfg(windows)]
#[repr(C)]
struct MemoryStatusEx {
    length: u32,
    memory_load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page_file: u64,
    avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

#[cfg(windows)]
#[repr(C)]
struct SystemPowerStatus {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}

#[cfg(windows)]
impl FileTime {
    fn as_u64(&self) -> u64 {
        ((self.high as u64) << 32) | self.low as u64
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
    fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
}

#[cfg(windows)]
fn windows_resources() -> ResourceSnapshot {
    let mut memory = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    let memory_ok = unsafe { GlobalMemoryStatusEx(&mut memory) } != 0;

    let mut power = SystemPowerStatus {
        ac_line_status: 255,
        battery_flag: 128,
        battery_life_percent: 255,
        system_status_flag: 0,
        battery_life_time: u32::MAX,
        battery_full_life_time: u32::MAX,
    };
    let power_ok = unsafe { GetSystemPowerStatus(&mut power) } != 0;

    let (mut idle, mut kernel, mut user) = (FileTime::default(), FileTime::default(), FileTime::default());
    let cpu_ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0;

    let battery_status = if !power_ok || power.battery_flag & 128 != 0 {
        None
    } else if power.battery_flag & 8 != 0 {
        Some("charging".to_string())
    } else if power.ac_line_status == 1 {
        Some("plugged_in".to_string())
    } else {
        Some("discharging".to_string())
    };

    ResourceSnapshot {
        total_memory_bytes: memory_ok.then_some(memory.total_phys),
        available_memory_bytes: memory_ok.then_some(memory.avail_phys),
        memory_load_percent: memory_ok.then_some(memory.memory_load),
        battery_percent: (power_ok && power.battery_life_percent <= 100).then_some(power.battery_life_percent),
        battery_status,
        cpu_kernel_100ns: cpu_ok.then(|| kernel.as_u64()),
        cpu_user_100ns: cpu_ok.then(|| user.as_u64()),
        sampled_at: chrono::Utc::now().to_rfc3339(),
    }
}
