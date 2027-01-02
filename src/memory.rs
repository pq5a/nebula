//! Measures how much memory Nebula and its browser hold, the way Task Manager counts it.

use std::{
    ptr::null_mut,
    sync::mpsc::{self, Sender},
    thread,
};

use tao::event_loop::EventLoopProxy;
use windows_sys::{
    Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation},
    Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION,
};

use crate::{app::AppEvent, siblings};

/// Measures for the browsers it is sent, on a thread of its own, and answers with
/// `AppEvent::MemoryMeasured`. Windows lists every thread of every program for it.
pub fn start(proxy: EventLoopProxy<AppEvent>) -> Sender<Vec<u32>> {
    let (jobs, inbox) = mpsc::channel::<Vec<u32>>();
    thread::spawn(move || {
        let mut list = Vec::new();
        for browsers in inbox {
            let event = AppEvent::MemoryMeasured {
                used: in_use(&browsers, &mut list),
                windows: siblings::count(),
            };
            if proxy.send_event(event).is_err() {
                return;
            }
        }
    });
    jobs
}

/// The private memory in RAM of `browsers`, every process they started, and this one, in bytes.
/// `list` is only kept to be used again.
fn in_use(browsers: &[u32], list: &mut Vec<u64>) -> u64 {
    // The list is asked for with some room, as programs may start in between.
    const ROOM: u32 = 64 * 1024;

    let mut needed = 0;
    // SAFETY: no list is written, only how long it would be.
    unsafe { NtQuerySystemInformation(SystemProcessInformation, null_mut(), 0, &mut needed) };
    let length = needed + ROOM;
    // Numbers of eight bytes, as the entries have to be aligned to that.
    let size = length as usize / 8 + 1;
    if list.len() < size {
        list.resize(size, 0);
    }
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
    let is_browser = |id: usize| browsers.iter().any(|browser| *browser as usize == id);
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
        if id == me || is_browser(id) || is_browser(parent) {
            total += private;
        }
        if process.NextEntryOffset == 0 {
            return total;
        }
        // SAFETY: as above.
        entry = unsafe { entry.add(process.NextEntryOffset as usize) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_that_is_touched_is_counted() {
        // Other tests may free some meanwhile, so this is far more than they use.
        const BLOCK: usize = 256 * 1024 * 1024;
        let mut list = Vec::new();
        let before = in_use(&[], &mut list);
        assert!(before > 0);
        let block = std::hint::black_box(vec![1u8; BLOCK]);
        assert!(in_use(&[], &mut list) > before + BLOCK as u64 / 2);
        drop(block);
    }
}
