//! What of ours holds the card's memory, by kind, beside what the system
//! says this process has of it: a census line every 10 s (diagnostics), to
//! tell what the gigabytes the card's figure has beyond ours are.
//!
//! Buffers of ours count from when the host makes them until their last
//! reference goes: a small object of ours rides on each as private data and
//! counts it down when the buffer lets it go (as `crate::pool` gives a
//! texture's piece back). Textures, their blocks and the tile heaps have
//! counters of their own. What is left of the card's figure is what nothing
//! here counts: the swap chain, frame generation and the upscaler, the
//! descriptor and query heaps, pipelines, and the driver's own.

/// What a buffer of ours is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The card sides of copies of title buffers (`crate::shadow`).
    Copies,
    /// Their hashes of 64 KiB pieces from before a submission.
    Hashes,
    /// The card sides of windows of title memory outside buffers.
    Windows,
    /// The card sides of arenas, title memory by address (`crate::memory`).
    Arenas,
    /// Buffers in the card's memory the CPU maps (windows, sends).
    Mapped,
    /// Every other buffer of ours in the card's memory.
    Other,
    /// Upload buffers (the PC's memory): lists' scratch, staging, sends.
    /// (Counted in diagnostics builds only, as the two makers say.)
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    Upload,
    /// Buffers in the PC's memory that shaders write: copies of title
    /// memory in the PC's memory.
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    Shared,
}

/// Kinds there are.
#[cfg(feature = "diagnostics")]
const KINDS: usize = 8;

/// Kinds in the card's own memory (the first ones).
#[cfg(feature = "diagnostics")]
const ON_CARD: usize = 6;

/// What each kind is, for the line.
#[cfg(feature = "diagnostics")]
const NAMES: [&str; KINDS] = [
    "title buffer copies' card sides",
    "their hashes",
    "windows' card sides",
    "arenas",
    "buffers the CPU maps",
    "our other buffers",
    "upload buffers",
    "shared buffers",
];

/// Buffers of each kind alive, and their bytes.
#[cfg(feature = "diagnostics")]
static ALIVE: [[std::sync::atomic::AtomicU64; 2]; KINDS] =
    [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; KINDS];

/// `buffer`, made for `bytes`, is `kind`'s until it goes: counted till
/// then (diagnostics builds; else nothing), as the 64 KiB pieces a buffer
/// of its own takes.
#[cfg_attr(not(feature = "diagnostics"), allow(unused_variables))]
#[inline]
pub(crate) fn hold(buffer: &windows::Win32::Graphics::Direct3D12::ID3D12Resource, kind: Kind, bytes: u64) {
    #[cfg(feature = "diagnostics")]
    notice::ride(buffer, kind, bytes.max(1).next_multiple_of(1 << 16));
}

/// The object that rides on a buffer and counts it down.
#[cfg(feature = "diagnostics")]
mod notice {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

    use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
    use windows::core::{GUID, HRESULT, IUnknown, Interface};

    use super::{ALIVE, KINDS, Kind};

    #[repr(C)]
    struct Notice {
        methods: &'static [*const (); 3],
        references: AtomicU32,
        kind: Kind,
        bytes: u64,
    }

    struct Methods([*const (); 3]);
    // SAFETY: function addresses only.
    unsafe impl Sync for Methods {}

    static METHODS: Methods = Methods([query as *const (), add_ref as *const (), release as *const ()]);

    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        // SAFETY: COM's arguments.
        unsafe {
            if out.is_null() {
                return HRESULT(0x8000_4003_u32 as i32);
            }
            if iid.as_ref().is_some_and(|iid| *iid == IUnknown::IID) {
                add_ref(this);
                *out = this;
                return HRESULT(0);
            }
            *out = std::ptr::null_mut();
        }
        HRESULT(0x8000_4002_u32 as i32)
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: one of ours, alive while a reference to it is.
        unsafe { (*this.cast::<Notice>()).references.fetch_add(1, Ordering::Relaxed) + 1 }
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: as above; the last reference frees the box it was made as.
        unsafe {
            let left = (*this.cast::<Notice>()).references.fetch_sub(1, Ordering::AcqRel) - 1;
            if left == 0 {
                let gone = Box::from_raw(this.cast::<Notice>());
                gone_from(&ALIVE, gone.kind, gone.bytes);
            }
            left
        }
    }

    /// `bytes` of `kind` came, into `alive` ([`ALIVE`]).
    pub(super) fn came_to(alive: &[[AtomicU64; 2]; KINDS], kind: Kind, bytes: u64) {
        alive[kind as usize][0].fetch_add(1, Ordering::Relaxed);
        alive[kind as usize][1].fetch_add(bytes, Ordering::Relaxed);
    }

    /// `bytes` of `kind` went, from `alive`.
    pub(super) fn gone_from(alive: &[[AtomicU64; 2]; KINDS], kind: Kind, bytes: u64) {
        alive[kind as usize][0].fetch_sub(1, Ordering::Relaxed);
        alive[kind as usize][1].fetch_sub(bytes, Ordering::Relaxed);
    }

    /// A counted object of ours with one reference, its kind and bytes
    /// counted: dropping the last reference counts them down.
    pub(super) fn made(kind: Kind, bytes: u64) -> IUnknown {
        came_to(&ALIVE, kind, bytes);
        let notice = Box::into_raw(Box::new(Notice { methods: &METHODS.0, references: AtomicU32::new(1), kind, bytes }));
        // SAFETY: a COM object of ours with one reference, which this hands on.
        unsafe { IUnknown::from_raw(notice.cast()) }
    }

    /// Has `buffer` count itself as `kind` until it goes.
    pub(super) fn ride(buffer: &ID3D12Resource, kind: Kind, bytes: u64) {
        const KEY: GUID = GUID::from_u128(0x9b3e6c2a_41d7_4f08_a5c6_0d2e71f4b859);
        let notice = made(kind, bytes);
        // SAFETY: a live buffer; it takes its own reference, and drops it
        // when it goes. If it refuses, dropping ours counts it down now.
        let _ = unsafe { buffer.SetPrivateDataInterface(&KEY, &notice) };
    }
}

/// The parts of a census (what, bytes) against `used`, the bytes the
/// system counts: the parts together, and what of `used` they leave (less
/// than 0 where they are more).
#[cfg(feature = "diagnostics")]
fn tally(parts: &[(&str, u64)], used: u64) -> (u64, i64) {
    let all: u64 = parts.iter().map(|p| p.1).sum();
    (all, used as i64 - all as i64)
}

/// The parts as the line shows them, in MB, those of nothing left out.
#[cfg(feature = "diagnostics")]
fn shown(parts: &[(&str, u64)]) -> String {
    let mb = |b: u64| b as f64 / (1 << 20) as f64;
    parts.iter().filter(|p| p.1 > 0).map(|(what, bytes)| format!("{what} {:.0}", mb(*bytes))).collect::<Vec<_>>().join(", ")
}

/// The census line, every 10 s: of the meter's lines of every 5 s, every
/// other one.
#[cfg(feature = "diagnostics")]
pub(crate) fn line() {
    use std::sync::atomic::Ordering::Relaxed;
    static LINES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if !LINES.fetch_add(1, Relaxed).is_multiple_of(2) {
        return;
    }
    let alive: Vec<u64> = ALIVE.iter().map(|a| a[1].load(Relaxed)).collect();
    let textures = crate::resource::HOST_TEXTURES[1].load(Relaxed);
    let pooled = crate::resource::pooled_bytes();
    let mut card: Vec<(&str, u64)> = NAMES[..ON_CARD].iter().copied().zip(alive[..ON_CARD].iter().copied()).collect();
    card.extend([
        ("textures of their own (the title's, their twins, what the host renders to)", textures.saturating_sub(pooled)),
        ("blocks of textures", crate::pool::memory()[0] << 20),
        ("tile heaps", crate::tiles::STATS[3].load(Relaxed)),
    ]);
    let pc: Vec<(&str, u64)> = NAMES[ON_CARD..].iter().copied().zip(alive[ON_CARD..].iter().copied()).collect();
    let [budget, used, _, shared] = crate::host::host().and_then(|h| h.video_memory()).unwrap_or_default();
    let (ours, left) = tally(&card, used);
    let (ours_pc, left_pc) = tally(&pc, shared);
    let mb = |b: u64| b as f64 / (1 << 20) as f64;
    let [empty, empty_bytes, ahead] = crate::pool::empty_blocks();
    let [plain, plain_bytes] = crate::shadow::plain_side_bytes();
    tracing::info!(
        "the card's memory by what of ours holds it, MB (every 10 s): {}; together {:.0}; the card: {:.0} in use of a budget of \
         {:.0}, {:.0} of it held by what nothing here counts (the swap chain, frame generation and the upscaler, descriptor and \
         query heaps, pipelines, the driver's own); of the blocks, live textures {:.0} as the host sizes them, {} empty {:.0} \
         ({} made ahead now, VICTORY_RIPE_FEW); the PC's memory shared with the card: {}; together {:.0} of {:.0} in use, {:.0} \
         not counted here; CPU sides of copies in plain memory instead (VICTORY_PLAIN_SIDES, VICTORY_WINDOW_PLAIN): {} {:.0}",
        shown(&card),
        mb(ours),
        mb(used),
        mb(budget),
        left as f64 / (1 << 20) as f64,
        mb(pooled),
        empty,
        mb(empty_bytes),
        ahead,
        shown(&pc),
        mb(ours_pc),
        mb(shared),
        left_pc as f64 / (1 << 20) as f64,
        plain,
        mb(plain_bytes),
    );
}

#[cfg(all(test, feature = "diagnostics"))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// A buffer counts under its kind until its last reference goes, and
    /// only then.
    #[test]
    fn a_buffer_counts_until_its_last_reference_goes() {
        let alive = [const { [const { AtomicU64::new(0) }; 2] }; KINDS];
        notice::came_to(&alive, Kind::Arenas, 4096);
        notice::came_to(&alive, Kind::Arenas, 100);
        notice::came_to(&alive, Kind::Upload, 7);
        notice::gone_from(&alive, Kind::Arenas, 4096);
        let at = |k: Kind| [0, 1].map(|i| alive[k as usize][i].load(Ordering::Relaxed));
        assert_eq!(at(Kind::Arenas), [1, 100]);
        assert_eq!(at(Kind::Upload), [1, 7]);
        assert_eq!(at(Kind::Copies), [0, 0]);
        // The object itself: counted while a reference to it is, its kind
        // only (other tests count other kinds meanwhile).
        let before = ALIVE[Kind::Hashes as usize][1].load(Ordering::Relaxed);
        let notice = notice::made(Kind::Hashes, 1 << 20);
        let second = notice.clone();
        assert_eq!(ALIVE[Kind::Hashes as usize][1].load(Ordering::Relaxed), before + (1 << 20));
        drop(notice);
        assert_eq!(ALIVE[Kind::Hashes as usize][1].load(Ordering::Relaxed), before + (1 << 20), "a reference is left");
        drop(second);
        assert_eq!(ALIVE[Kind::Hashes as usize][1].load(Ordering::Relaxed), before);
    }

    /// The parts sum, and what they leave of the card's figure may be less
    /// than 0.
    #[test]
    fn the_census_parts_sum_and_leave_the_rest() {
        const MB: u64 = 1 << 20;
        let parts = [("a", 300 * MB), ("b", 0), ("c", 1200 * MB)];
        assert_eq!(tally(&parts, 4000 * MB), (1500 * MB, 2500 * MB as i64));
        assert_eq!(tally(&parts, 1000 * MB), (1500 * MB, -(500 * MB as i64)));
        assert_eq!(tally(&[], 0), (0, 0));
        assert_eq!(shown(&parts), "a 300, c 1200", "parts of nothing left out");
    }
}
