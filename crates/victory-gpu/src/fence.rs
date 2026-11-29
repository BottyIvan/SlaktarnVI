//! Fences: a 64-bit value and the events waiting for it. Nothing runs on a
//! GPU yet, so only signals (the title's, later our queues') move one.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::object::{self, E_NOTIMPL, FENCE, HRESULT, Iid, Object, S_OK, Table, This, guid};
use crate::resource::PAGEABLE_IIDS;

pub(crate) const FENCE_IIDS: [Iid; 5] = [
    guid(
        0x0a753dcf,
        0xc4d8,
        0x4b91,
        [0xad, 0xf6, 0xbe, 0x5a, 0x60, 0xd9, 0x5a, 0x76],
    ),
    // ID3D12Fence1.
    guid(
        0x433685fe,
        0xe22b,
        0x4ca0,
        [0xa8, 0xdb, 0xb5, 0xb4, 0xf4, 0xdd, 0x0e, 0x4a],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

#[repr(C)]
struct Fence {
    object: Object,
    /// Titles also read it straight from memory, at the fence's GPU
    /// address.
    value: AtomicU64,
    flags: u32,
    /// Events to set once the value reaches theirs.
    waiters: Mutex<Vec<Waiter>>,
    /// Diagnostics: the value a queue of the title's was last told to
    /// signal ([`asked`]), what its polls of the value are measured against.
    #[cfg(all(windows, feature = "diagnostics"))]
    asked: AtomicU64,
}

/// An event to set once the fence reaches `value` (its handle as an
/// integer), and in diagnostics builds when it was asked for.
struct Waiter {
    value: u64,
    event: usize,
    #[cfg(all(windows, feature = "diagnostics"))]
    since: u64,
}

fn fence<'a>(this: This) -> &'a Fence {
    // SAFETY: called from fence methods only.
    unsafe { &*this.cast::<Fence>() }
}

pub(crate) extern "system" fn create(
    _: This,
    initial: u64,
    flags: u32,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    tracing::debug!(initial, flags, "fence");
    let fence = Box::new(Fence {
        object: Object::new(&FUNCTIONS),
        value: AtomicU64::new(initial),
        flags,
        waiters: Mutex::new(Vec::new()),
        #[cfg(all(windows, feature = "diagnostics"))]
        asked: AtomicU64::new(initial),
    });
    object::hand_out(FENCE, fence, iid, &FENCE_IIDS, out)
}

fn set_event(event: usize) {
    #[cfg(windows)]
    // SAFETY: the title passed an event handle.
    unsafe {
        windows_sys::Win32::System::Threading::SetEvent(event as *mut c_void)
    };
    #[cfg(not(windows))]
    let _ = event;
}

extern "system" fn query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    object::answer(
        FENCE,
        iid,
        object::is(iid, &FENCE_IIDS).then_some(this),
        out,
    )
}
extern "system" fn release(this: This) -> u32 {
    object::release_boxed::<Fence>(this)
}
pub(crate) extern "system" fn completed(this: This) -> u64 {
    fence(this).value.load(Ordering::Acquire)
}
/// The title's `GetCompletedValue`.
extern "system" fn completed_called(this: This) -> u64 {
    let value = completed(this);
    #[cfg(all(windows, feature = "diagnostics"))]
    {
        crate::timeline::polled(this as usize, value);
        waits::poll(this as usize, value < fence(this).asked.load(Ordering::Relaxed));
    }
    value
}
extern "system" fn set_event_on_completion(this: This, value: u64, event: *mut c_void) -> HRESULT {
    let fence = fence(this);
    let mut waiters = fence.waiters.lock().unwrap_or_else(|e| e.into_inner());
    if fence.value.load(Ordering::Acquire) >= value {
        if !event.is_null() {
            set_event(event as usize);
        }
        #[cfg(all(windows, feature = "diagnostics"))]
        crate::copystat::add(crate::copystat::C::FenceReached, 1);
        return S_OK;
    }
    #[cfg(all(windows, feature = "diagnostics"))]
    crate::timeline::told("an event asked for", this as usize, value);
    if event.is_null() {
        // (However it ends, the title's thread was held here.)
        #[cfg(all(windows, feature = "diagnostics"))]
        let _blocked = waits::Blocked::now();
        // With submissions sent to the card and not waited for
        // (`crate::host::late`) the signal may be behind them: they are
        // settled, which sets it.
        #[cfg(windows)]
        if crate::host::late() {
            drop(waiters);
            crate::queue::before_sync();
            crate::host::settle_for_fence();
            if fence.value.load(Ordering::Acquire) >= value {
                return S_OK;
            }
            // A guest thread blocking until the fence reaches a value waits
            // on the fence's own u64 with WaitOnAddress (woken by
            // WakeByAddressAll in `set`), so the wait does not burn a whole
            // core and lets held queues run meanwhile.
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
            loop {
                let current = fence.value.load(Ordering::Acquire);
                if current >= value {
                    return S_OK;
                }
                let now = std::time::Instant::now();
                if now >= deadline {
                    break;
                }
                let ms = (deadline - now).as_millis().min(10) as u32;
                // SAFETY: waits on the fence's own u64 until woken or timeout.
                unsafe {
                    windows_sys::Win32::System::Threading::WaitOnAddress(
                        (&raw const fence.value).cast(),
                        (&raw const current).cast(),
                        size_of::<u64>(),
                        ms.max(1),
                    );
                }
                crate::queue::release_held(false);
            }
            if fence.value.load(Ordering::Acquire) >= value {
                return S_OK;
            }
            tracing::warn!(value, "blocking fence wait timed out");
            return E_NOTIMPL;
        }
        // shortcut: a null event means "block until reached"; nothing can
        // reach it while no GPU work runs, so fail instead of hanging.
        tracing::warn!(value, "blocking fence wait not implemented");
        return E_NOTIMPL;
    }
    #[cfg(all(windows, feature = "diagnostics"))]
    crate::copystat::add(crate::copystat::C::FenceEvents, 1);
    waiters.push(Waiter {
        value,
        event: event as usize,
        #[cfg(all(windows, feature = "diagnostics"))]
        since: crate::copystat::now_us(),
    });
    S_OK
}
/// Moves the fence to `value` and sets the events that waited for it.
pub(crate) fn set(this: This, value: u64) {
    let fence = fence(this);
    #[cfg(all(windows, feature = "diagnostics"))]
    crate::timeline::told("a fence set", this as usize, value);
    let mut waiters = fence.waiters.lock().unwrap_or_else(|e| e.into_inner());
    fence.value.store(value, Ordering::Release);
    #[cfg(all(windows, feature = "diagnostics"))]
    let now = crate::copystat::now_us();
    waiters.retain(|waiter| {
        let reached = waiter.value <= value;
        if reached {
            set_event(waiter.event);
            #[cfg(all(windows, feature = "diagnostics"))]
            waits::reached(now.saturating_sub(waiter.since));
        }
        !reached
    });
    drop(waiters);
    // SAFETY: wake any guest thread polling/blocking via WaitOnAddress on
    // the fence's value.
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Threading::WakeByAddressAll((&raw const fence.value).cast());
    }
}
pub(crate) extern "system" fn signal(this: This, value: u64) -> HRESULT {
    let _called = crate::timeline::span("a fence set");
    set(this, value);
    // A queue may have waited for it: what it held runs now.
    #[cfg(windows)]
    crate::queue::release_held(false);
    S_OK
}

/// Diagnostics: a queue of the title's was told to signal `value` on the
/// fence `this` (`crate::queue`'s `Signal`), whatever runs it.
#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) fn asked(this: This, value: u64) {
    fence(this).asked.store(value, Ordering::Relaxed);
}

/// Diagnostics: whether the title's threads wait for its own fences, which
/// the relay sets only after landing, so that a frame waits for the card
/// itself and not for a drain of ours. Counted with the copy counters
/// (`crate::copystat`, the line of the title's fences):
/// - events asked for a value not reached yet, and the time until the value
///   came (an upper bound of the wait: the title may block on the event
///   later than it asked, or not at all);
/// - events asked for a value reached already;
/// - blocking waits (no event, `crate::host::late`) and their time;
/// - polls of the value (`GetCompletedValue`), those below the value a queue
///   was last told to signal, and per thread the time from its first poll
///   below to the poll that found the value reached.
#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) mod waits {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU64, Ordering};

    use crate::copystat::{C, add, now_us};

    /// The longest event wait since the last line, microseconds.
    static LONGEST: AtomicU64 = AtomicU64::new(0);

    /// The longest event wait since the last call, microseconds, from now on 0.
    pub(crate) fn take_longest() -> u64 {
        LONGEST.swap(0, Ordering::Relaxed)
    }

    /// An event's value came `us` after it was asked for.
    pub(super) fn reached(us: u64) {
        add(C::FenceWaited, 1);
        add(C::FenceWaitUs, us);
        LONGEST.fetch_max(us, Ordering::Relaxed);
    }

    /// A blocking wait, counted when it ends.
    pub(super) struct Blocked(u64);

    impl Blocked {
        pub(super) fn now() -> Blocked {
            Blocked(now_us())
        }
    }

    impl Drop for Blocked {
        fn drop(&mut self) {
            add(C::FenceBlocks, 1);
            add(C::FenceBlockUs, now_us().saturating_sub(self.0));
        }
    }

    /// Of a thread's polls of fence `fence` (`below`: its value is below the
    /// target) at `now`, with `spin` the fence and time of its first poll
    /// below that no poll found reached yet: the time from that poll on, if
    /// this one ends it. A poll of another fence below its target begins
    /// anew there (the title looks at one fence at a time); one of another
    /// fence that is reached leaves `spin` as it is.
    pub(crate) fn spun(spin: &mut Option<(usize, u64)>, fence: usize, below: bool, now: u64) -> Option<u64> {
        match (*spin, below) {
            (Some((f, _)), true) if f == fence => None,
            (_, true) => {
                *spin = Some((fence, now));
                None
            }
            (Some((f, since)), false) if f == fence => {
                *spin = None;
                Some(now.saturating_sub(since))
            }
            (_, false) => None,
        }
    }

    thread_local! {
        /// [`spun`]'s state of this thread.
        static SPIN: Cell<Option<(usize, u64)>> = const { Cell::new(None) };
    }

    /// The title polled fence `fence`; `below`: below its target.
    pub(super) fn poll(fence: usize, below: bool) {
        add(C::FencePolls, 1);
        if below {
            add(C::FencePollsBelow, 1);
        }
        let _ = SPIN.try_with(|cell| {
            let mut spin = cell.get();
            // Nothing begins or ends (the clock is read only where it does).
            if spin.is_some_and(|(f, _)| f == fence) == below {
                return;
            }
            if let Some(us) = spun(&mut spin, fence, below, now_us()) {
                add(C::FenceSpins, 1);
                add(C::FenceSpinUs, us);
            }
            cell.set(spin);
        });
    }
}

extern "system" fn creation_flags(this: This) -> u32 {
    fence(this).flags
}
/// Where the value lives (GPU addresses are CPU addresses).
extern "system" fn gpu_address(this: This) -> u64 {
    (&raw const fence(this).value) as u64
}

/// IUnknown 3, object 4, device child 1, fence 3, fence 1 (2, a console
/// one among them).
static FUNCTIONS: Table<24> = {
    let mut f = object::d3d12_object(object::missing_table::<FENCE, 24>());
    f[0] = query as *const ();
    f[2] = release as *const ();
    f[7] = object::parent_device as *const (); // 0x38
    f[8] = completed_called as *const (); // 0x40
    f[9] = set_event_on_completion as *const (); // 0x48
    f[10] = signal as *const (); // 0x50
    f[11] = creation_flags as *const (); // 0x58
    f[12] = gpu_address as *const (); // 0x60
    Table(f)
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::slot;

    #[cfg(windows)]
    #[test]
    fn signals_set_waiting_events() {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

        let mut f = std::ptr::null();
        assert_eq!(create(std::ptr::null(), 1, 0, &FENCE_IIDS[0], &mut f), S_OK);
        assert_eq!(slot::<extern "system" fn(This) -> u64>(f, 0x40)(f), 1);
        // SAFETY: plain auto-reset event.
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        assert!(!event.is_null());
        let wait = slot::<extern "system" fn(This, u64, *mut c_void) -> HRESULT>(f, 0x48);
        let signal = slot::<extern "system" fn(This, u64) -> HRESULT>(f, 0x50);
        assert_eq!(wait(f, 5, event), S_OK);
        // SAFETY: a valid event.
        assert_ne!(unsafe { WaitForSingleObject(event, 0) }, WAIT_OBJECT_0);
        assert_eq!(signal(f, 5), S_OK);
        // SAFETY: as above.
        assert_eq!(unsafe { WaitForSingleObject(event, 0) }, WAIT_OBJECT_0);
        assert_eq!(wait(f, 5, event), S_OK, "already reached");
        // SAFETY: as above.
        assert_eq!(unsafe { WaitForSingleObject(event, 0) }, WAIT_OBJECT_0);
        assert_eq!(wait(f, 9, std::ptr::null_mut()), E_NOTIMPL);
        // The title reads the value at the fence's address.
        let at = slot::<extern "system" fn(This) -> u64>(f, 0x60)(f);
        // SAFETY: the fence's value.
        assert_eq!(unsafe { *(at as *const u64) }, 5);
        // SAFETY: ours.
        unsafe { CloseHandle(event) };
        assert_eq!(slot::<extern "system" fn(This) -> u32>(f, 0x10)(f), 0);
    }

    /// A thread's polls below the target are timed from the first of them
    /// to the one that finds the value reached; a poll of another fence
    /// below begins anew there, one of another fence reached changes nothing.
    #[cfg(all(windows, feature = "diagnostics"))]
    #[test]
    fn polls_below_are_timed_until_one_finds_the_value() {
        use waits::spun;
        let mut spin = None;
        assert_eq!(spun(&mut spin, 1, false, 5), None, "reached, nothing begun");
        assert_eq!(spun(&mut spin, 1, true, 10), None);
        assert_eq!(spun(&mut spin, 1, true, 30), None, "the first poll below counts");
        assert_eq!(spun(&mut spin, 2, false, 40), None, "another fence, reached");
        assert_eq!(spun(&mut spin, 1, false, 70), Some(60));
        assert_eq!(spun(&mut spin, 1, false, 80), None, "ended once");
        assert_eq!(spun(&mut spin, 1, true, 100), None);
        assert_eq!(spun(&mut spin, 2, true, 150), None, "another fence below");
        assert_eq!(spun(&mut spin, 1, false, 160), None, "the first is no more looked at");
        assert_eq!(spun(&mut spin, 2, false, 200), Some(50));
        assert_eq!(spin, None);
    }

    /// An event asked for a value not reached counts with the time until a
    /// signal reached it, one for a value reached already counts as such,
    /// and polls below the value a queue was told to signal count as below.
    #[cfg(all(windows, feature = "diagnostics"))]
    #[test]
    fn the_titles_fence_waits_and_polls_are_counted() {
        use crate::copystat::{C, peek};
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::CreateEventW;

        let mut f = std::ptr::null();
        assert_eq!(create(std::ptr::null(), 1, 0, &FENCE_IIDS[0], &mut f), S_OK);
        // SAFETY: plain auto-reset event.
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        let wait = slot::<extern "system" fn(This, u64, *mut c_void) -> HRESULT>(f, 0x48);
        let signal = slot::<extern "system" fn(This, u64) -> HRESULT>(f, 0x50);
        let poll = slot::<extern "system" fn(This) -> u64>(f, 0x40);
        let at = |c: C| peek(c);
        let (events, waited, us, reached) = (at(C::FenceEvents), at(C::FenceWaited), at(C::FenceWaitUs), at(C::FenceReached));
        let (polls, below, spins) = (at(C::FencePolls), at(C::FencePollsBelow), at(C::FenceSpins));
        assert_eq!(wait(f, 5, event), S_OK);
        asked(f, 5);
        assert_eq!(poll(f), 1);
        assert_eq!(poll(f), 1);
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(signal(f, 5), S_OK);
        assert_eq!(poll(f), 5);
        assert_eq!(wait(f, 4, event), S_OK, "reached already");
        // (Other tests may count meanwhile: at least ours.)
        assert!(at(C::FenceEvents) > events);
        assert!(at(C::FenceWaited) > waited);
        assert!(at(C::FenceWaitUs) - us >= 25_000, "the time until the signal");
        assert!(at(C::FenceReached) > reached);
        assert!(at(C::FencePolls) - polls >= 3);
        assert!(at(C::FencePollsBelow) - below >= 2);
        assert!(at(C::FenceSpins) > spins, "the poll that found it ended the spin");
        assert!(waits::take_longest() >= 25_000);
        // SAFETY: ours.
        unsafe { CloseHandle(event) };
        assert_eq!(slot::<extern "system" fn(This) -> u32>(f, 0x10)(f), 0);
    }

    #[test]
    fn fence1_interface_is_created_and_queried() {
        const FENCE1_IID: Iid = guid(
            0x433685fe,
            0xe22b,
            0x4ca0,
            [0xa8, 0xdb, 0xb5, 0xb4, 0xf4, 0xdd, 0x0e, 0x4a],
        );
        type Query = extern "system" fn(This, *const Iid, *mut This) -> HRESULT;
        type Flags = extern "system" fn(This) -> u32;
        type Release = extern "system" fn(This) -> u32;

        // Direct creation as ID3D12Fence1, and GetCreationFlags at slot 0x58.
        let mut f1 = std::ptr::null();
        assert_eq!(create(std::ptr::null(), 3, 0x5, &FENCE1_IID, &mut f1), S_OK);
        assert!(!f1.is_null());
        assert_eq!(slot::<Flags>(f1, 0x58)(f1), 0x5);
        assert_eq!(slot::<Release>(f1, 0x10)(f1), 0);

        // QueryInterface from ID3D12Fence to ID3D12Fence1 returns the same object.
        let mut f = std::ptr::null();
        assert_eq!(
            create(std::ptr::null(), 0, 0x2, &FENCE_IIDS[0], &mut f),
            S_OK
        );
        let mut queried = std::ptr::null();
        assert_eq!(slot::<Query>(f, 0x00)(f, &FENCE1_IID, &mut queried), S_OK);
        assert_eq!(queried, f);
        assert_eq!(slot::<Flags>(queried, 0x58)(queried), 0x2);
        assert_eq!(slot::<Release>(queried, 0x10)(queried), 1);
        assert_eq!(slot::<Release>(f, 0x10)(f), 0);
    }
}
