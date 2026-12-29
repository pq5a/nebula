//! Measures how much memory Nebula and its browser hold, the way Task Manager counts it.

/// The private memory in RAM of `browser`, every process it started, and this one, in bytes.
#[cfg(target_os = "windows")]
pub fn in_use(browser: u32) -> u64 {
    use std::ptr::null_mut;

    use windows_sys::{
        Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation},
        Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION,
    };

    // The list is asked for with some room, as programs may start in between.
    const ROOM: u32 = 64 * 1024;

    let mut needed = 0;
    // SAFETY: no list is written, only how long it would be.
    unsafe { NtQuerySystemInformation(SystemProcessInformation, null_mut(), 0, &mut needed) };
    let length = needed + ROOM;
    // Numbers of eight bytes, as the entries have to be aligned to that.
    let mut list = vec![0u64; length as usize / 8 + 1];
    // SAFETY: `list` holds at least `length` bytes.
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessInformation,
            list.as_mut_ptr().cast(),
            length,
            &mut needed,
        )
    };
    if status < 0 {
        return 0;
    }

    let me = std::process::id() as usize;
    let mut entry: *const u8 = list.as_ptr().cast();
    let mut total = 0;
    loop {
        // SAFETY: Windows filled the list with entries that each say where the next one starts.
        let process = unsafe { &*entry.cast::<SYSTEM_PROCESS_INFORMATION>() };
        let id = process.UniqueProcessId as usize;
        // Undocumented names: the process that started this one, and its private working set.
        let parent = process.Reserved2 as usize;
        let private = process
            .Reserved1
            .first_chunk()
            .copied()
            .map_or(0, u64::from_le_bytes);
        if id == me || id == browser as usize || parent == browser as usize {
            total += private;
        }
        if process.NextEntryOffset == 0 {
            return total;
        }
        // SAFETY: as above.
        entry = unsafe { entry.add(process.NextEntryOffset as usize) };
    }
}

#[cfg(not(target_os = "windows"))]
pub fn in_use(_: u32) -> u64 {
    0
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn memory_that_is_touched_is_counted() {
        let me = std::process::id();
        let before = in_use(me);
        assert!(before > 0);
        let block = std::hint::black_box(vec![1u8; 64 * 1024 * 1024]);
        assert!(in_use(me) > before + 50 * 1024 * 1024);
        drop(block);
    }
}
