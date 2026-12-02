//! Process memory probe, shared by the examples that measure memory.
//!
//! On Windows it reports the metrics the Cindra spec names: Private Working Set
//! (the headline number), private bytes (commit) and the plain working set.
//! Working-set trimming on minimize can flatter the working-set numbers, which is
//! why private bytes is logged next to it. Other platforms report nothing yet.

/// One reading of the process's memory use, in bytes.
#[derive(Clone, Copy, Debug)]
pub struct MemSample {
    /// PrivateWorkingSetSize: private pages currently resident.
    pub private_working_set: usize,
    /// PrivateUsage: private committed bytes.
    pub private_bytes: usize,
    /// WorkingSetSize: all resident pages, including shared ones.
    pub working_set: usize,
}

impl MemSample {
    /// The reading as one line, in megabytes.
    pub fn describe(&self) -> String {
        let mb = |bytes: usize| bytes as f64 / (1024.0 * 1024.0);
        format!(
            "private_ws={:.1}MB private_bytes={:.1}MB ws={:.1}MB",
            mb(self.private_working_set),
            mb(self.private_bytes),
            mb(self.working_set)
        )
    }
}

/// The process's memory use now, or `None` where there is no probe.
#[cfg(windows)]
pub fn sample() -> Option<MemSample> {
    use std::mem::{size_of, zeroed};

    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: `counters` is a plain-old-data struct, zero-initialised, with `cb`
    // set to its real size. GetProcessMemoryInfo only writes up to `cb` bytes,
    // and PROCESS_MEMORY_COUNTERS_EX2 starts with the PROCESS_MEMORY_COUNTERS
    // layout, so the pointer cast is the documented way to request the EX2 data.
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS_EX2 = zeroed();
        counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let ok = GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX2).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        );
        if ok == 0 {
            return None;
        }
        Some(MemSample {
            private_working_set: counters.PrivateWorkingSetSize as usize,
            private_bytes: counters.PrivateUsage as usize,
            working_set: counters.WorkingSetSize as usize,
        })
    }
}

/// The process's memory use now, or `None` where there is no probe.
#[cfg(not(windows))]
pub fn sample() -> Option<MemSample> {
    None
}
