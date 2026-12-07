//! What the title's frame reset does to its buffers, said in the log when `LARP_RESET_LOG=1`
//! (a diagnostic: off otherwise, one atomic load at each call).
//!
//! A graphics change made while playing makes the title reset its frame; from the first reset
//! on, the picture's lighting and textures were wrong until the game restarted, and windows of
//! title memory outside buffers (`crate::shadow`'s loose copies) appeared, which no run without a
//! reset made, some reading buffers the GPU owns (2026-12-07). This says each reset with its
//! frame, the buffers unregistered and taken in the frames after it, and every window made, with
//! the buffers unregistered since the start that its ask meets: whether the windows are views of
//! buffers the reset released, whose memory its new buffers got.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Frames after a reset whose unregistrations and takes are said one by one.
const AFTER: u64 = 600;
/// Each kind said at most this many times after one reset.
const SAID_AFTER_EACH: u64 = 300;
/// Unregistered buffers kept for the windows' answer.
const KEPT: usize = 16384;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_RESET_LOG").is_ok_and(|v| v.trim() == "1"))
}

/// The frame of the last reset (0: none yet), and how many of each kind were said since.
static LAST_RESET: AtomicU64 = AtomicU64::new(0);
static RESETS: AtomicU64 = AtomicU64::new(0);
static SAID: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Buffers unregistered: (start, end, frame), the newest last.
static GONE: Mutex<VecDeque<(u64, u64, u64)>> = Mutex::new(VecDeque::new());

fn after_reset(frame: u64) -> bool {
    let last = LAST_RESET.load(Relaxed);
    last != 0 && frame >= last && frame - last <= AFTER
}

/// The title's frame reset begins (`crate::dlss::resetting`).
pub(crate) fn reset() {
    if !on() {
        return;
    }
    let frame = crate::frame::current().max(1);
    let n = RESETS.fetch_add(1, Relaxed) + 1;
    LAST_RESET.store(frame, Relaxed);
    for s in &SAID {
        s.store(0, Relaxed);
    }
    tracing::info!(nth = n, frame, "resetlog: the title's frame reset begins");
}

/// A title buffer `[start, end)` is unregistered (`crate::shadow::unregister`).
pub(crate) fn unregistered(start: u64, end: u64) {
    if !on() {
        return;
    }
    let frame = crate::frame::current();
    {
        let mut gone = GONE.lock().unwrap_or_else(|e| e.into_inner());
        if gone.len() >= KEPT {
            gone.pop_front();
        }
        gone.push_back((start, end, frame));
    }
    if after_reset(frame) && SAID[0].fetch_add(1, Relaxed) < SAID_AFTER_EACH {
        tracing::info!(
            buffer = format_args!("{start:#x}+{:#x}", end - start),
            frame,
            since_reset = frame - LAST_RESET.load(Relaxed),
            "resetlog: buffer unregistered"
        );
    }
}

/// A buffer `[start, start + len)` is taken by the GPU (`crate::regions::take`).
pub(crate) fn taken(start: usize, len: usize) {
    if !on() {
        return;
    }
    let frame = crate::frame::current();
    if after_reset(frame) && SAID[1].fetch_add(1, Relaxed) < SAID_AFTER_EACH {
        tracing::info!(
            buffer = format_args!("{start:#x}+{len:#x}"),
            frame,
            since_reset = frame - LAST_RESET.load(Relaxed),
            "resetlog: buffer taken by the GPU"
        );
    }
}

/// A window `[start, start + len)` of title memory outside buffers is made for an ask of
/// `[address, end)` at `asker` (`crate::shadow`'s loose copies): said each time, with the
/// unregistered buffers the ask meets (the newest eight) and whether the ask meets a taken one.
pub(crate) fn window(address: u64, end: u64, start: u64, len: u64, asker: &'static std::panic::Location<'static>) {
    if !on() {
        return;
    }
    let frame = crate::frame::current();
    let met: Vec<String> = {
        let gone = GONE.lock().unwrap_or_else(|e| e.into_inner());
        gone.iter()
            .rev()
            .filter(|(s, e, _)| *s < end && *e > address)
            .take(8)
            .map(|(s, e, f)| format!("{s:#x}+{:#x}@{f}", e - s))
            .collect()
    };
    tracing::info!(
        ask = format_args!("{address:#x}+{:#x}", end.saturating_sub(address)),
        window = format_args!("{start:#x}+{len:#x}"),
        frame,
        since_reset = frame.saturating_sub(LAST_RESET.load(Relaxed)),
        resets = RESETS.load(Relaxed),
        asker = %asker,
        meets_taken = crate::regions::touches_taken(address as usize, end.saturating_sub(address) as usize),
        unregistered_met = %met.join(" "),
        "resetlog: window of title memory outside buffers made"
    );
}
