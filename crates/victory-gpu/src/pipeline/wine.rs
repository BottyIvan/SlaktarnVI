//! Under Wine a host driver that crashes while it compiles a pipeline ends
//! the process with code 3 and not a word: the fault happens inside a Unix
//! call, Wine turns it into that call's status, and winevulkan calls
//! `ExitProcess(3)`. vkd3d-proton's DXIL to SPIR-V converter ends it so as
//! well (`std::terminate`, `abort`). No handler of ours runs first, and one
//! shader then ends every run at the same place (issue 32: three starts of
//! three, 35 s in).
//!
//! winevulkan's import of `ExitProcess`, and `abort` of d3d12core and dxgi,
//! are pointed here. A worker that arrives while it makes a pipeline is
//! parked for good and its pipeline counts as lost
//! ([`super::make::worker_lost`]: its draws are dropped, another worker takes
//! its place). Any other thread ends the run as before, but with a line that
//! says what did and which pipelines were being made.
//!
//! shortcut: the parked thread keeps what the driver and vkd3d-proton held;
//! a later compile that needs the same lock would wait for it.
//!
//! `VICTORY_WINE_EXIT=1` leaves Wine's exits alone. After Marvisak/VIctory
//! 2401 (GPL-3.0-or-later, as this).

use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::ExitProcess;

/// The `abort` the two libraries had.
static ABORT: AtomicUsize = AtomicUsize::new(0);

/// Points those exits here, once; nothing where winevulkan is not loaded
/// (Windows).
pub(crate) fn hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if crate::switch::on("VICTORY_WINE_EXIT") {
            return;
        }
        let module = |name: &std::ffi::CStr| {
            // SAFETY: a module's name; null where it is not loaded.
            unsafe { GetModuleHandleA(name.as_ptr().cast()) }
        };
        let proc = |module: HMODULE, name: &std::ffi::CStr| {
            // SAFETY: a loaded module and a name.
            (!module.is_null()).then(|| unsafe { GetProcAddress(module, name.as_ptr().cast()) }).flatten().map(|f| f as usize)
        };
        let vulkan = module(c"winevulkan.dll");
        if vulkan.is_null() {
            return;
        }
        let mut changed = [0; 2];
        if let Some(real) = proc(module(c"kernel32.dll"), c"ExitProcess") {
            // SAFETY: a loaded image.
            changed[0] = unsafe { redirect(vulkan, real, exit as *const () as usize) };
        }
        if let Some(real) = proc(module(c"msvcrt.dll"), c"abort") {
            ABORT.store(real, Ordering::Release);
            for name in [c"d3d12core.dll", c"dxgi.dll"] {
                let image = module(name);
                if !image.is_null() {
                    // SAFETY: a loaded image.
                    changed[1] += unsafe { redirect(image, real, aborted as *const () as usize) };
                }
            }
        }
        tracing::info!(
            exits = changed[0],
            aborts = changed[1],
            "Wine: a crash of the driver's compiler costs its pipeline, not the run (VICTORY_WINE_EXIT=1: the run)"
        );
    });
}

/// Replaces `from` by `to` in the import address tables of the PE32+ image
/// at `image`; how many slots it changed.
///
/// # Safety
/// `image` is a loaded PE32+ image.
unsafe fn redirect(image: HMODULE, from: usize, to: usize) -> usize {
    let base = image.cast::<u8>();
    // SAFETY: the caller's image: its headers and import directory are
    // mapped, and each slot is made writable for the write.
    unsafe {
        let dword = |p: *const u8| p.cast::<u32>().read_unaligned() as usize;
        let nt = base.add(dword(base.add(0x3c)));
        // Data directory 1 (imports) is 0x78 into a PE32+ optional header,
        // which follows the signature and the file header.
        let at = dword(nt.add(0x18 + 0x78));
        if at == 0 {
            return 0;
        }
        let mut descriptor = base.add(at);
        let mut changed = 0;
        // Descriptors of 20 bytes, the last all zeros: the DLL's name at 12,
        // its address table at 16.
        while dword(descriptor.add(12)) != 0 {
            let mut slot = base.add(dword(descriptor.add(16))).cast::<usize>();
            while slot.read_unaligned() != 0 {
                if slot.read_unaligned() == from {
                    let mut old = 0;
                    if VirtualProtect(slot.cast(), size_of::<usize>(), PAGE_READWRITE, &mut old) != 0 {
                        slot.write_unaligned(to);
                        VirtualProtect(slot.cast(), size_of::<usize>(), old, &mut old);
                        changed += 1;
                    }
                }
                slot = slot.add(1);
            }
            descriptor = descriptor.add(20);
        }
        changed
    }
}

/// Parks a worker whose pipeline this cost; else says what ends the run.
fn ends(what: &str) {
    if super::make::worker_lost(what) {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }
    let making = super::library::calls();
    tracing::error!(
        thread = std::thread::current().name().unwrap_or("not ours"),
        %making,
        "{what} ends the program (code 3): a fault in the Vulkan driver or in vkd3d-proton"
    );
}

/// What winevulkan calls in place of `ExitProcess`.
unsafe extern "system" fn exit(code: u32) -> ! {
    ends("the Vulkan driver crashed: Wine");
    // SAFETY: what the caller asked for.
    unsafe { ExitProcess(code) }
}

/// What d3d12core and dxgi call in place of `abort`.
unsafe extern "C" fn aborted() -> ! {
    ends("vkd3d-proton or DXVK gave up (abort): it");
    let real = ABORT.load(Ordering::Acquire);
    // SAFETY: the C runtime's `abort`, stored before any slot was changed.
    let real: unsafe extern "C" fn() -> ! = unsafe { std::mem::transmute(real) };
    // SAFETY: what the caller asked for.
    unsafe { real() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PE32+ image of our own with one import descriptor of three slots.
    #[test]
    fn an_import_slot_is_redirected() {
        let mut image = vec![0u64; 64];
        let base = image.as_mut_ptr().cast::<u8>();
        // SAFETY: every offset is inside the 512 bytes of `image`, which
        // nothing else reads or writes.
        unsafe {
            let put = |at: usize, v: u32| base.add(at).cast::<u32>().write_unaligned(v);
            put(0x3c, 0x40); // the NT headers
            assert_eq!(redirect(base.cast(), 0x1111, 0x3333), 0, "no imports");
            put(0x40 + 0x18 + 0x78, 0x100); // the import directory
            put(0x100 + 12, 0x180); // a descriptor: its name,
            put(0x100 + 16, 0x140); // its address table; the next is zeros
            let slots = base.add(0x140).cast::<usize>();
            for (i, v) in [0x1111usize, 0x2222, 0x1111, 0].into_iter().enumerate() {
                slots.add(i).write_unaligned(v);
            }
            assert_eq!(redirect(base.cast(), 0x1111, 0x3333), 2);
            let now: Vec<usize> = (0..4).map(|i| slots.add(i).read_unaligned()).collect();
            assert_eq!(now, [0x3333, 0x2222, 0x3333, 0]);
            assert_eq!(redirect(base.cast(), 0x1111, 0x3333), 0);
        }
    }

    /// With the host on Wine, its exits are pointed here when the device is
    /// made, and a run goes on from there.
    #[test]
    fn the_hosts_exits_are_found_under_wine() {
        if crate::host::host().is_none() || !crate::shadow::on_wine() {
            return;
        }
        hook();
        // SAFETY: loaded modules.
        unsafe {
            let vulkan = GetModuleHandleA(c"winevulkan.dll".as_ptr().cast());
            if vulkan.is_null() {
                return;
            }
            let kernel = GetModuleHandleA(c"kernel32.dll".as_ptr().cast());
            let real = GetProcAddress(kernel, c"ExitProcess".as_ptr().cast()).expect("there") as usize;
            assert_eq!(redirect(vulkan, real, real), 0, "no slot of it is left");
        }
    }
}
