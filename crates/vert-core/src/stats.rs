//! Process statistics: memory and CPU time.
//!
//! They are read from `/proc` on Linux and from the Win32 API on Windows, and
//! are used by `vert --stats` and by the benchmark scripts; on other systems the
//! functions return `None`.

/// Resident memory of the process, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemInfo {
    /// Current resident set size (`VmRSS`).
    pub rss: u64,
    /// Peak resident set size since the process started (`VmHWM`).
    pub peak_rss: u64,
}

/// Current and peak resident memory of this process.
#[cfg(target_os = "linux")]
pub fn mem_info() -> Option<MemInfo> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let mut rss = None;
    let mut peak = None;
    for line in status.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let kb = || {
            value
                .trim()
                .strip_suffix(" kB")
                .and_then(|v| v.parse::<u64>().ok())
                .map(|v| v * 1024)
        };
        match name {
            "VmRSS" => rss = kb(),
            "VmHWM" => peak = kb(),
            _ => {}
        }
    }
    Some(MemInfo {
        rss: rss?,
        peak_rss: peak?,
    })
}

/// Current and peak resident memory of this process.
#[cfg(target_os = "windows")]
pub fn mem_info() -> Option<MemInfo> {
    let counters = windows::memory_counters()?;
    Some(MemInfo {
        rss: counters.working_set as u64,
        peak_rss: counters.peak_working_set as u64,
    })
}

/// Current and peak resident memory of this process: not known here.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn mem_info() -> Option<MemInfo> {
    None
}

/// CPU time consumed by this process so far (user + system).
///
/// The difference between two calls divided by the wall time between them is
/// the average CPU usage, which is how the idle cost of the app is measured.
#[cfg(target_os = "linux")]
pub fn cpu_time() -> Option<std::time::Duration> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // The second field (the command name) is in parentheses and may contain spaces.
    // After it come `state`, `ppid`, … ; `utime` and `stime` are fields 14 and 15
    // of the whole line, i.e. indexes 11 and 12 once the command name is dropped.
    let fields: Vec<&str> = stat.split_once(')')?.1.split_whitespace().collect();
    let to_ticks = |field: &str| field.parse::<u64>().ok();
    let utime = to_ticks(fields.get(11)?)?;
    let stime = to_ticks(fields.get(12)?)?;
    // The kernel reports times in clock ticks; `_SC_CLK_TCK` is 100 on Linux.
    Some(std::time::Duration::from_millis((utime + stime) * 10))
}

/// CPU time consumed by this process so far (user + system).
#[cfg(target_os = "windows")]
pub fn cpu_time() -> Option<std::time::Duration> {
    let times = windows::process_times()?;
    // Both counts are in units of 100 nanoseconds.
    Some(std::time::Duration::from_nanos(times.ticks() * 100))
}

/// CPU time consumed by this process so far: not known here.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn cpu_time() -> Option<std::time::Duration> {
    None
}

/// The two Win32 calls the statistics need, declared here so that no crate is
/// pulled in for them.
#[cfg(target_os = "windows")]
mod windows {
    #[repr(C)]
    #[derive(Default)]
    pub struct MemoryCounters {
        size: u32,
        page_faults: u32,
        pub peak_working_set: usize,
        pub working_set: usize,
        pools_and_pagefile: [usize; 6],
    }

    /// A Win32 time stamp: the low and the high half of a 64-bit count of
    /// 100-nanosecond units.
    #[repr(C)]
    #[derive(Default)]
    struct Time {
        low: u32,
        high: u32,
    }

    /// CPU time of the process, in kernel mode and in user mode.
    #[derive(Default)]
    pub struct Times {
        creation: Time,
        exit: Time,
        kernel: Time,
        user: Time,
    }

    impl Times {
        /// Kernel and user time together, in units of 100 nanoseconds.
        pub fn ticks(&self) -> u64 {
            let of = |time: &Time| (u64::from(time.high) << 32) | u64::from(time.low);
            of(&self.kernel) + of(&self.user)
        }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessTimes(
            process: *mut std::ffi::c_void,
            creation: *mut Time,
            exit: *mut Time,
            kernel: *mut Time,
            user: *mut Time,
        ) -> i32;
    }

    #[link(name = "psapi")]
    unsafe extern "system" {
        fn GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            counters: *mut MemoryCounters,
            size: u32,
        ) -> i32;
    }

    /// `-1` is the pseudo-handle of the current process.
    const CURRENT: *mut std::ffi::c_void = -1isize as *mut std::ffi::c_void;

    pub fn memory_counters() -> Option<MemoryCounters> {
        let mut counters = MemoryCounters {
            size: std::mem::size_of::<MemoryCounters>() as u32,
            ..MemoryCounters::default()
        };
        // SAFETY: the handle is the process's own, the structure is as long as told.
        let found = unsafe { GetProcessMemoryInfo(CURRENT, &mut counters, counters.size) };
        (found != 0).then_some(counters)
    }

    pub fn process_times() -> Option<Times> {
        let mut times = Times::default();
        // SAFETY: the handle is the process's own; the places to write are valid.
        let found = unsafe {
            GetProcessTimes(
                CURRENT,
                &mut times.creation,
                &mut times.exit,
                &mut times.kernel,
                &mut times.user,
            )
        };
        (found != 0).then_some(times)
    }
}

/// Asks the allocator to return freed heap pages to the operating system.
///
/// A translation model or a voice takes a hundred megabytes; freeing it gives
/// that memory back to the allocator, and glibc only hands it on when asked to.
/// After this call the resident size of an idle application is mostly the
/// memory-mapped libraries, which the system can reclaim by itself.
pub fn release_free_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: `malloc_trim` is a glibc function that only releases free
        // memory; its argument is the number of bytes to keep at the top.
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        unsafe {
            malloc_trim(0);
        }
    }
}

/// Human-readable byte count, e.g. `12.3 MB`.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
