//! A host list's D3D12 list, with barrier calls joined
//! (`VICTORY_JOIN_BARRIERS=1`; off by default; A/B-able with
//! `VICTORY_AB=<s>,VICTORY_JOIN_BARRIERS`).
//!
//! The state changes the host asks for (`crate::list::ensure_state`, the
//! aliasing before a texture's first upload) and the title's own barriers
//! wait here instead of going to the list at once; they go, in the order
//! they were asked for, in one call, at the next use of the list for
//! anything else. Every use goes through [`Rec`]'s `Deref`, so nothing is
//! recorded before a barrier asked for earlier. In a replay of capture
//! replay5 joining the calls that had no work between them saved 2.4 ms of
//! 79.5 (2,490 calls joined, 1,619 of them a texture's state change after
//! its upload followed by the next texture's aliasing).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;

/// Whether barriers are held now (`VICTORY_JOIN_BARRIERS=1`, or its phase
/// of `VICTORY_AB`).
pub(crate) fn on() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_JOIN_BARRIERS") {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_JOIN_BARRIERS").is_some_and(|v| v == "1"))
}

/// Barriers held. Their resources are borrowed: the list's states hold the
/// textures (`HostList::transition`), and the title's barriers name what
/// the title keeps alive until the list has run.
struct Held(Vec<D3D12_RESOURCE_BARRIER>);

// SAFETY: borrowed interface pointers of free-threaded objects.
unsafe impl Send for Held {}

/// Since the last frame-rate line: barrier calls asked for while held, and
/// calls made of them.
pub(crate) static STATS: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

pub(crate) struct Rec {
    list: ID3D12GraphicsCommandList,
    any: AtomicBool,
    held: Mutex<Held>,
}

impl Rec {
    pub(crate) fn new(list: ID3D12GraphicsCommandList) -> Self {
        Self { list, any: AtomicBool::new(false), held: Mutex::new(Held(Vec::new())) }
    }

    /// Records `barriers` of ours now, or holds them for the next use of
    /// the list.
    ///
    /// # Safety
    /// As `ResourceBarrier`'s: an open list, live resources.
    pub(crate) unsafe fn barriers(&self, barriers: &[D3D12_RESOURCE_BARRIER]) {
        ours(barriers);
        // SAFETY: the caller's.
        unsafe { self.record(barriers) };
    }

    /// As [`Rec::barriers`], of barriers the title asked for.
    ///
    /// # Safety
    /// As [`Rec::barriers`].
    pub(crate) unsafe fn title_barriers(&self, barriers: &[D3D12_RESOURCE_BARRIER]) {
        #[cfg(feature = "diagnostics")]
        {
            use crate::copystat::{C, add};
            add(C::TitleBarriers, barriers.len() as u64);
            add(C::TitleUavAll, kinds(barriers)[0]);
        }
        // SAFETY: the caller's.
        unsafe { self.record(barriers) };
    }

    /// `ResourceBarrier` on the list, with what is held recorded first:
    /// barriers of ours (it stands before the list's own, so that they are
    /// counted).
    ///
    /// # Safety
    /// As `ResourceBarrier`'s.
    #[allow(non_snake_case)]
    pub(crate) unsafe fn ResourceBarrier(&self, barriers: &[D3D12_RESOURCE_BARRIER]) {
        ours(barriers);
        // SAFETY: the caller's.
        unsafe { (**self).ResourceBarrier(barriers) };
    }

    /// Records `barriers` now, or holds them.
    ///
    /// # Safety
    /// As [`Rec::barriers`].
    unsafe fn record(&self, barriers: &[D3D12_RESOURCE_BARRIER]) {
        if barriers.is_empty() {
            return;
        }
        if !on() {
            // (What was held while it was on goes first.)
            if self.any.load(Relaxed) {
                self.flush();
            }
            // SAFETY: the caller's.
            unsafe { self.list.ResourceBarrier(barriers) };
            return;
        }
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        // A resource whose state changes again: what is held goes first, so
        // that no call holds two changes of one resource.
        if barriers.iter().filter_map(named).any(|r| held.0.iter().filter_map(named).any(|h| h == r)) {
            // SAFETY: as in `flush`.
            unsafe { self.list.ResourceBarrier(&held.0) };
            held.0.clear();
            STATS[1].fetch_add(1, Relaxed);
        }
        // SAFETY: a plain copy of the descriptions; nothing is released
        // through them (their pointers are borrowed, `ManuallyDrop`).
        held.0.extend(barriers.iter().map(|b| unsafe { std::ptr::read(b) }));
        STATS[0].fetch_add(1, Relaxed);
        self.any.store(true, Relaxed);
    }

    /// What is held goes to the list, in one call.
    fn flush(&self) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        self.any.store(false, Relaxed);
        if held.0.is_empty() {
            return;
        }
        // SAFETY: the barriers were asked for on this open list, in order;
        // their resources are alive (`Held`).
        unsafe { self.list.ResourceBarrier(&held.0) };
        held.0.clear();
        STATS[1].fetch_add(1, Relaxed);
    }
}

/// A barrier call of ours in a title's list, or in one of ours at the present
/// (diagnostics, the frame account line): noted by those that record it into the bare list, the others come
/// through [`Rec`].
pub(crate) fn ours(_barriers: &[D3D12_RESOURCE_BARRIER]) {
    #[cfg(feature = "diagnostics")]
    if !_barriers.is_empty() {
        use crate::copystat::{C, add};
        add(C::OurBarrierCalls, 1);
        let counters = [C::OurUavAll, C::OurUav, C::OurMoves, C::OurAliasing];
        for (counter, n) in counters.into_iter().zip(kinds(_barriers)) {
            if n > 0 {
                add(counter, n);
            }
        }
    }
}

/// A wait for everything of ours was recorded into a title's list by an
/// enhanced barrier, which is no barrier of these kinds (diagnostics): counts
/// as a wait for every shader write.
pub(crate) fn waited() {
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::OurBarrierCalls, 1);
        add(C::OurUavAll, 1);
    }
}

/// `_n` calls of one state change of ours each were recorded into a title's
/// list by what is shared with other lists (diagnostics).
pub(crate) fn moved(_n: u64) {
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::OurBarrierCalls, _n);
        add(C::OurMoves, _n);
    }
}

/// `_n` copies of ours were recorded into a title's list (diagnostics).
pub(crate) fn copied(_n: usize) {
    #[cfg(feature = "diagnostics")]
    crate::copystat::add(crate::copystat::C::OurCopies, _n as u64);
}

/// A dispatch of ours was (diagnostics).
pub(crate) fn dispatched() {
    #[cfg(feature = "diagnostics")]
    crate::copystat::add(crate::copystat::C::OurDispatches, 1);
}

/// A draw of ours was (diagnostics).
pub(crate) fn drew() {
    #[cfg(feature = "diagnostics")]
    crate::copystat::add(crate::copystat::C::OurDraws, 1);
}

/// How many of `barriers` wait for every shader write (a UAV barrier that
/// names nothing), are UAV barriers on one resource, state changes, aliasing.
#[cfg(feature = "diagnostics")]
fn kinds(barriers: &[D3D12_RESOURCE_BARRIER]) -> [u64; 4] {
    let mut n = [0; 4];
    for b in barriers {
        // SAFETY: the union's member is the one `Type` says; a pointer read.
        let all = || unsafe { b.Anonymous.UAV.pResource.is_none() };
        match b.Type {
            D3D12_RESOURCE_BARRIER_TYPE_UAV => n[usize::from(!all())] += 1,
            D3D12_RESOURCE_BARRIER_TYPE_TRANSITION => n[2] += 1,
            D3D12_RESOURCE_BARRIER_TYPE_ALIASING => n[3] += 1,
            _ => {}
        }
    }
    n
}

/// The resource a state change or aliasing names (its interface pointer).
fn named(b: &D3D12_RESOURCE_BARRIER) -> Option<usize> {
    // SAFETY: the union's member is the one `Type` says; a pointer read.
    unsafe {
        let p: Option<&ID3D12Resource> = match b.Type {
            D3D12_RESOURCE_BARRIER_TYPE_TRANSITION => b.Anonymous.Transition.pResource.as_ref(),
            D3D12_RESOURCE_BARRIER_TYPE_ALIASING => b.Anonymous.Aliasing.pResourceAfter.as_ref(),
            _ => None,
        };
        p.map(|r| windows::core::Interface::as_raw(r) as usize)
    }
}

impl std::ops::Deref for Rec {
    type Target = ID3D12GraphicsCommandList;

    /// The list, with what is held recorded first.
    fn deref(&self) -> &ID3D12GraphicsCommandList {
        if self.any.load(Relaxed) {
            self.flush();
        }
        &self.list
    }
}

/// What [`kinds`] counts, and that what goes through [`Rec`] is counted as
/// ours or the title's.
#[cfg(all(test, feature = "diagnostics"))]
mod tests {
    use super::*;
    use crate::copystat::{C, peek};

    #[test]
    fn barriers_are_counted_by_kind_and_by_whose_they_are() {
        let of = |kind| D3D12_RESOURCE_BARRIER { Type: kind, ..Default::default() };
        let (all, moved, alias) =
            (of(D3D12_RESOURCE_BARRIER_TYPE_UAV), of(D3D12_RESOURCE_BARRIER_TYPE_TRANSITION), of(D3D12_RESOURCE_BARRIER_TYPE_ALIASING));
        assert_eq!(kinds(&[all.clone(), moved.clone(), alias.clone(), moved, all.clone(), alias.clone(), alias]), [2, 0, 2, 3]);
        let Some(host) = super::super::host() else { return };
        let Some(buffer) = host.uav_buffer(1 << 16) else { return };
        let mut one = all.clone();
        one.Anonymous.UAV = std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
            // SAFETY: a borrowed pointer the barrier never releases.
            pResource: unsafe { std::mem::transmute_copy(&buffer) },
        });
        assert_eq!(kinds(std::slice::from_ref(&one)), [0, 1, 0, 0]);
        // (Other tests' lists only add: many more than one of theirs.)
        const MANY: u64 = 5000;
        let list = host.new_list().unwrap();
        let before = [C::OurUavAll, C::OurUav, C::OurBarrierCalls, C::TitleBarriers, C::TitleUavAll].map(peek);
        for _ in 0..MANY {
            // SAFETY: an open list, a live buffer.
            unsafe {
                list.list.ResourceBarrier(std::slice::from_ref(&all));
                list.list.barriers(std::slice::from_ref(&one));
                list.list.title_barriers(&[all.clone(), one.clone()]);
            }
        }
        list.close();
        let after = [C::OurUavAll, C::OurUav, C::OurBarrierCalls, C::TitleBarriers, C::TitleUavAll].map(peek);
        let rose: Vec<u64> = after.iter().zip(before).map(|(a, b)| (a - b) / MANY).collect();
        assert_eq!(rose, [1, 1, 2, 2, 1]);
        host.execute(&[&list]);
    }
}

/// For the frame-rate line.
pub(crate) fn line(frames: f64) {
    let [asked, made] = [0, 1].map(|i| STATS[i].swap(0, Relaxed) as f64 / frames);
    if asked > 0.0 {
        tracing::info!(
            "barrier calls per frame (VICTORY_JOIN_BARRIERS): {asked:.0} asked for, {made:.0} made of them"
        );
    }
}
