//! What goes up to copies in the card's memory goes up as it was when its
//! submission was prepared (`VICTORY_SEND_OWN`, on by default; `0`: as
//! before).
//!
//! The sends were copies out of the copies' CPU sides, which the card makes
//! when it comes to the submission. By then later submissions are prepared
//! (two frames of them with `VICTORY_RELAY`), and their refreshes have
//! written the same CPU sides: the earlier submission's shaders then read a
//! later one's bytes. For what the title's CPU writes that is as on the
//! console (it does not write what the card still reads). But the title's
//! own buffer copies are commands in its lists, and those are done by us
//! when a submission is prepared: "a value to a buffer, a draw that reads
//! it" in one submission and the same with another value in the next is
//! ordinary, and both draws read the second value.
//!
//! So each submission's bytes are taken out of the CPU sides into memory of
//! the submission's own when they are taken from the dirty lists, and the
//! card copies them from there. Runs of a few words, which a refresh that
//! sends only what changed makes many of, go as pairs of offset and value,
//! stored by one dispatch per copy; the others as a copy each.

use super::*;
use crate::shadow::Shadow;

pub(super) fn own() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SEND_OWN").is_none_or(|v| v != "0"))
}

/// Whether [`own`] is on and its pass made: without the pass every
/// submission sends from the CPU sides ([`take`] gives nothing).
pub(super) fn ready(host: &Host) -> bool {
    own() && pass(host).is_some()
}

/// Runs up to this many bytes go as pairs.
const SHORT: usize = 256;

/// Whether a run of `len` bytes at offset `at` of a copy goes as pairs.
fn short(at: usize, len: usize) -> bool {
    len <= SHORT && at.is_multiple_of(4) && len.is_multiple_of(4)
}

/// Whether a run of `len` bytes at offset `at` of a copy in the card's memory
/// is no copy command of its own, but pairs of one dispatch.
pub(crate) fn goes_as_words(at: usize, len: usize) -> bool {
    own() && short(at, len)
}

/// Whether the title's bytes that go in under flights' writes
/// (`Shadow::merge_under_writes`) go in by whole words
/// (`VICTORY_UNDER_WORDS=0`: by the bytes that changed, as before).
///
/// By bytes nearly every run (a float's three low bytes) was a copy command
/// of its own, and a submission with more than 4,096 of them stood until the
/// flights had landed: 4 to 14 ms of a steady frame (session play-1125-0203:
/// "more changed runs than a submission sends up"), for some 20 KB. Whole
/// words are pairs of one dispatch, and are not counted.
///
/// A word is taken to be the title's or the shaders', not shared: where the
/// title changed a byte of a word of which a flight's shader writes another
/// byte, that byte is as it was before the flight. The landing rests on the
/// same ([`crate::shadow::exact_back`]).
pub(crate) fn words_under() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| own() && std::env::var_os("VICTORY_UNDER_WORDS").is_none_or(|v| v != "0"))
}

const SCATTER: &str = r#"
#define RS "RootConstants(num32BitConstants=2, b0), SRV(t0), UAV(u0)"
cbuffer Part : register(b0) { uint at; uint count; };
ByteAddressBuffer pairs : register(t0);
RWByteAddressBuffer card : register(u0);
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= count) return;
    uint2 p = pairs.Load2(at + id.x * 8u);
    card.Store(p.x, p.y);
}
"#;

struct Pass {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
}

fn pass(host: &Host) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        let code = compile(SCATTER, windows::core::s!("main"), windows::core::s!("cs_5_1")).ok()?;
        // SAFETY: the code lives through the calls. Not the blob for the
        // root signature: under Wine the host refuses the signature inside
        // it (E_FAIL), while a description read from the source's `RS` and
        // serialized here works, as the title's own signatures do.
        unsafe {
            let root: ID3D12RootSignature = crate::rootstring::make(&host.device, SCATTER).ok()?;
            let pso: ID3D12PipelineState = host
                .device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .ok()?;
            name(&pso, || "victory: changed words sent to the card".into());
            Some(Pass { root, pso })
        }
    })
    .as_ref()
}

/// Memory a submission's sends come from, mapped.
pub(super) struct Memory {
    buffer: ID3D12Resource,
    data: usize,
    size: u64,
}

// SAFETY: a D3D12 object (free-threaded) and its mapping, with one owner.
unsafe impl Send for Memory {}

/// What submissions that have run gave back.
static SPARE: Mutex<Vec<Memory>> = Mutex::new(Vec::new());

/// At most this much is kept (of the card's memory, with [`on_card`]).
fn kept() -> u64 {
    if on_card() { 256 << 20 } else { 768 << 20 }
}

/// Whether the memory lies in the card's memory, written by the CPU through
/// the bus (`VICTORY_SEND_BAR=1`): the copies on the card's drawing queue, which
/// nothing overlaps, then cross no bus. In a captured frame they took 5.4 ms of
/// the card's 30 (342 copies), and take 0.4 this way; but filling it takes the
/// submitting thread 8-9 ms a frame instead of 3 (73-93 MB, run card-3 against
/// card-1), so it is a loss while the card waits for that thread: off by
/// default.
fn on_card() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SEND_BAR").is_some_and(|v| v == "1"))
}

fn memory(host: &Host, size: u64) -> Option<Memory> {
    {
        let mut spare = SPARE.lock().unwrap_or_else(|e| e.into_inner());
        let fit = spare.iter().enumerate().filter(|(_, m)| m.size >= size).min_by_key(|(_, m)| m.size).map(|(i, _)| i);
        if let Some(i) = fit {
            return Some(spare.swap_remove(i));
        }
    }
    // By doubles, so that the next of about this size finds it: what
    // submissions send differs from frame to frame.
    let size = size.max(8 << 20).next_power_of_two();
    let mapped = if on_card() { host.mapped_card_buffer(size, false, crate::cardmem::Kind::Mapped) } else { None };
    let (buffer, data) = match mapped {
        Some(made) => made,
        None => host.upload_buffer(size)?,
    };
    name(&buffer, || "bytes a submission sends up".into());
    Some(Memory {
        buffer,
        data: data as usize,
        size,
    })
}

/// The submission has run.
pub(super) fn give_back(memory: Memory) {
    let mut spare = SPARE.lock().unwrap_or_else(|e| e.into_inner());
    spare.push(memory);
    spare.sort_by_key(|m| std::cmp::Reverse(m.size));
    while spare.iter().map(|m| m.size).sum::<u64>() > kept() {
        spare.remove(0);
    }
}

/// Since the last frame-rate line: bytes copied, runs copied, words stored,
/// microseconds of taking them out of the CPU sides.
pub(super) static STATS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

/// Since the last line (diagnostics): by the title memory a copy is of
/// (start, bytes), the bytes it sent up as copies (not as pairs) and in how
/// many runs.
#[cfg(feature = "diagnostics")]
type ByCopy = std::collections::HashMap<(u64, u64), (u64, u64)>;
#[cfg(feature = "diagnostics")]
static BY_COPY: Mutex<Option<ByCopy>> = Mutex::new(None);

/// The `n` copies of `by` that sent the most bytes, most first, and the
/// bytes of all.
#[cfg(feature = "diagnostics")]
fn most(by: ByCopy, n: usize) -> (u64, usize, Vec<((u64, u64), (u64, u64))>) {
    let all = by.values().map(|v| v.0).sum();
    let copies = by.len();
    let mut top: Vec<_> = by.into_iter().collect();
    // (Ties by address, so that a line is the same for the same sends.)
    top.sort_by_key(|&(span, (bytes, _))| (std::cmp::Reverse(bytes), span));
    top.truncate(n);
    (all, copies, top)
}

/// For the frame-rate line (diagnostics): the five copies that sent the most
/// bytes up as copies since the last line, per frame. Tells a few big title
/// buffers sent whole every frame from many small changes.
#[cfg(feature = "diagnostics")]
pub(super) fn most_line(frames: f64) {
    let Some(by) = BY_COPY.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let (all, copies, top) = most(by, 5);
    if all == 0 {
        return;
    }
    const MB: f64 = (1 << 20) as f64;
    let shown: Vec<String> = top
        .iter()
        .map(|&((start, len), (bytes, runs))| {
            format!("{start:#x}+{:.2} MB: {:.2} MB in {:.1} runs", len as f64 / MB, bytes as f64 / frames / MB, runs as f64 / frames)
        })
        .collect();
    tracing::info!(
        "sent up as copies per frame, the copies that sent the most (of {:.1} MB from {copies} copies since the last line): {}",
        all as f64 / frames / MB,
        shown.join("; ")
    );
}

/// Diagnostics, since the last line: the bytes sent up as copies and as
/// words (pairs) by where the copy's changes came from
/// (`crate::shadow::origin`): a copy whose changes came from one origin
/// counts under it ([`bucket`]), one with several under [`SEVERAL`], one that
/// said none under [`NONE`].
#[cfg(feature = "diagnostics")]
static BY_ORIGIN: [[std::sync::atomic::AtomicU64; 2]; ORIGINS] = [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; ORIGINS];

/// The origins' places in [`BY_ORIGIN`]: one for each bit, then these two.
#[cfg(feature = "diagnostics")]
const SEVERAL: usize = 8;
#[cfg(feature = "diagnostics")]
const NONE: usize = 9;
#[cfg(feature = "diagnostics")]
const ORIGINS: usize = 10;

/// The place in [`BY_ORIGIN`] of a copy whose changes came from the origins
/// `bits`.
#[cfg(feature = "diagnostics")]
fn bucket(bits: u8) -> usize {
    match bits.count_ones() {
        0 => NONE,
        1 => bits.trailing_zeros() as usize,
        _ => SEVERAL,
    }
}

/// A copy whose changes came from `bits` sent `copied` bytes up as copies
/// and `words` bytes as pairs: into `by` ([`BY_ORIGIN`]).
#[cfg(feature = "diagnostics")]
fn sent_by_origin(by: &[[std::sync::atomic::AtomicU64; 2]; ORIGINS], bits: u8, copied: u64, words: u64) {
    let at = &by[bucket(bits)];
    at[0].fetch_add(copied, Ordering::Relaxed);
    at[1].fetch_add(words, Ordering::Relaxed);
}

/// `by` ([`BY_ORIGIN`]) taken, per frame over `frames`, in MB: as copies and
/// as words, by place.
#[cfg(feature = "diagnostics")]
fn origins_taken(by: &[[std::sync::atomic::AtomicU64; 2]; ORIGINS], frames: f64) -> [[f64; 2]; ORIGINS] {
    by.each_ref().map(|at| at.each_ref().map(|n| n.swap(0, Ordering::Relaxed) as f64 / frames / (1 << 20) as f64))
}

/// For the frame-rate line (diagnostics): what went up per frame by where it
/// came from. Tells whether what landed goes back up, and how much of it is
/// the title's memory read again.
#[cfg(feature = "diagnostics")]
pub(super) fn origin_line(frames: f64) {
    let by = origins_taken(&BY_ORIGIN, frames);
    if by.iter().flatten().all(|&mb| mb == 0.0) {
        return;
    }
    let shown: Vec<String> = crate::shadow::origin::NAMES
        .iter()
        .chain(&["several of these", "none said"])
        .zip(by)
        .filter(|(_, [copied, words])| copied + words > 0.0)
        .map(|(name, [copied, words])| format!("{name} {copied:.2} + {words:.2}"))
        .collect();
    tracing::info!(
        "sent up per frame by where the copy's changes came from, MB as copies + as words (a copy under its one origin, \
         else under several; the title's writes and our CPU copies of its buffer copies are both title memory a refresh \
         read, not told apart): {}",
        shown.join(", ")
    );
}

/// One copy's sends: ranges copied (offset in the copy, in the memory,
/// bytes), and its pairs (where in the memory, how many).
struct Copy {
    runs: Vec<(usize, u64, usize)>,
    pairs: (u64, u32),
}

/// Where a submission's bytes are taken to.
pub(super) struct Own {
    memory: Memory,
    copies: Vec<Copy>,
    /// Bytes of memory used.
    used: u64,
}

/// Runs whose pairs are one piece of work.
const RUNS_AT_A_TIME: usize = 4096;

/// Takes what `dirty` sends up out of the CPU sides.
pub(super) fn take(host: &Host, dirty: &[(std::sync::Arc<Shadow>, Vec<(usize, usize)>)]) -> Option<Own> {
    let began = std::time::Instant::now();
    pass(host)?;
    let (copies, at) = layout(dirty.iter().map(|(_, ranges)| &ranges[..]));
    if at == 0 {
        return None;
    }
    #[cfg(feature = "diagnostics")]
    {
        let mut by = BY_COPY.lock().unwrap_or_else(|e| e.into_inner());
        let by = by.get_or_insert_with(Default::default);
        for ((shadow, _), copy) in dirty.iter().zip(&copies).filter(|(_, c)| !c.runs.is_empty()) {
            let sent = by.entry(shadow.span()).or_default();
            sent.0 += copy.runs.iter().map(|r| r.2 as u64).sum::<u64>();
            sent.1 += copy.runs.len() as u64;
        }
        for ((shadow, _), copy) in dirty.iter().zip(&copies) {
            let copied = copy.runs.iter().map(|r| r.2 as u64).sum();
            sent_by_origin(&BY_ORIGIN, shadow.card_origins(), copied, u64::from(copy.pairs.1) * 4);
        }
    }
    let memory = memory(host, at)?;
    let sides: Vec<(usize, &[(usize, usize)])> = dirty.iter().map(|(shadow, ranges)| (shadow.card_data() as usize, &ranges[..])).collect();
    take_out(&sides, &copies, memory.data, wide());
    STATS[2].fetch_add(copies.iter().map(|c| u64::from(c.pairs.1)).sum(), Ordering::Relaxed);
    STATS[3].fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
    Some(Own { memory, copies, used: at })
}

/// Where each copy's sends go in the memory, for copies whose dirty ranges
/// are `dirty`, and the bytes of memory used: runs that are not of whole
/// words each where the one before ends (on 16 bytes), then the copy's
/// pairs.
fn layout<'a>(dirty: impl Iterator<Item = &'a [(usize, usize)]>) -> (Vec<Copy>, u64) {
    // Runs of whole words of the copy: only those are pairs. (A byte beside
    // them in a word may be the card's.)
    let short = |&(a, b): &(usize, usize)| short(a, b - a);
    let mut at = 0u64;
    let mut copies = Vec::with_capacity(dirty.size_hint().0);
    for ranges in dirty {
        let mut runs = Vec::new();
        for &(a, b) in ranges.iter().filter(|r| !short(r)) {
            runs.push((a, at, b - a));
            at += ((b - a) as u64).next_multiple_of(16);
        }
        let words: usize = ranges.iter().filter(|r| short(r)).map(|r| (r.1 - r.0) / 4).sum();
        copies.push(Copy { runs, pairs: (at, words as u32) });
        at += (words as u64 * 8).next_multiple_of(16);
    }
    (copies, at)
}

/// Whether a submission's runs are taken out on the threads that put its
/// pairs, beside them (`VICTORY_SEND_WIDE`, on by default, A/B-able in-run;
/// `0`: as before): a copy's runs a job, cut at [`WIDE_PIECE`] bytes.
///
/// Without, the pairs go to those threads and the runs are copied after
/// them, on this thread alone where a submission's runs are 4 MiB or less
/// (`crate::shadow::copy_all`), which most are: 69 MB in 1,966 runs a frame
/// in some 37 submissions, 4.1 ms "taking them out of the CPU sides" (run
/// t18u). The same bytes go to the same places either way (tested), and no
/// other work uses those threads while a submission is prepared.
fn wide() -> bool {
    crate::toggled!("VICTORY_SEND_WIDE")
}

/// The most bytes of runs one job of [`wide`] copies.
const WIDE_PIECE: usize = 1 << 20;

/// The runs of `moves` (from, to, bytes) as jobs: those of one copy (`ends`:
/// where each copy's moves end) together, cut where a job passes
/// [`WIDE_PIECE`] bytes, a run among them too.
fn move_jobs(moves: &[(usize, usize, usize)], ends: &[usize]) -> Vec<Vec<(usize, usize, usize)>> {
    let mut jobs = Vec::new();
    let mut begin = 0;
    for &end in ends {
        let mut job: Vec<(usize, usize, usize)> = Vec::new();
        let mut bytes = 0;
        for &(from, to, len) in &moves[begin..end] {
            let mut done = 0;
            while done < len {
                let n = (WIDE_PIECE - bytes).min(len - done);
                job.push((from + done, to + done, n));
                (done, bytes) = (done + n, bytes + n);
                if bytes == WIDE_PIECE {
                    jobs.push(std::mem::take(&mut job));
                    bytes = 0;
                }
            }
        }
        if !job.is_empty() {
            jobs.push(job);
        }
        begin = end;
    }
    jobs
}

/// Puts the copies' sends into the memory at `data`, laid out as `copies`
/// say ([`layout`]): for each copy (`sides`: its CPU side's address and its
/// dirty ranges) its runs as they are and its runs of words as pairs. With
/// `wide` the runs are jobs of the pairs' threads too ([`wide`]).
fn take_out(sides: &[(usize, &[(usize, usize)])], copies: &[Copy], data: usize, wide: bool) {
    let short = |&(a, b): &(usize, usize)| short(a, b - a);
    let mut moves: Vec<(usize, usize, usize)> = Vec::new();
    let mut ends: Vec<usize> = Vec::with_capacity(copies.len());
    let mut work: Vec<(usize, &[(usize, usize)], usize)> = Vec::new();
    for (&(from, ranges), copy) in sides.iter().zip(copies) {
        moves.extend(copy.runs.iter().map(|&(a, to, n)| (from + a, data + to as usize, n)));
        ends.push(moves.len());
        // (80,000 runs of some words a frame: in pieces of work.)
        let mut to = data + copy.pairs.0 as usize;
        for ranges in ranges.chunks(RUNS_AT_A_TIME) {
            let words: usize = ranges.iter().filter(|r| short(r)).map(|r| (r.1 - r.0) / 4).sum();
            if words > 0 {
                work.push((from, ranges, to));
                to += words * 8;
            }
        }
    }
    let one = |i: usize| {
        let (from, ranges, to) = work[i];
        let mut to = to as *mut [u32; 2];
        for &(a, b) in ranges.iter().filter(|r| short(r)) {
            for offset in (a..b).step_by(4) {
                // SAFETY: inside the copy's mapping (its CPU side, which
                // the thread that asked, and waits, alone writes in these
                // ranges) and inside the memory, which has room for every
                // pair, a piece of work's behind the last one's.
                unsafe {
                    let word = ((from + offset) as *const u32).read_unaligned();
                    to.write([offset as u32, word]);
                    to = to.add(1);
                }
            }
        }
    };
    STATS[0].fetch_add(moves.iter().map(|m| m.2 as u64).sum(), Ordering::Relaxed);
    STATS[1].fetch_add(moves.len() as u64, Ordering::Relaxed);
    if wide {
        let jobs = move_jobs(&moves, &ends);
        crate::land::each_under(jobs.len() + work.len(), &|i| match jobs.get(i) {
            Some(job) => {
                for &(from, to, len) in job {
                    // SAFETY: as `crate::shadow::copy_all`'s: a copy's CPU
                    // side and the memory, which do not overlap; every job
                    // writes bytes of its own.
                    unsafe { std::ptr::copy_nonoverlapping(from as *const u8, to as *mut u8, len) };
                }
            }
            None => one(i - jobs.len()),
        });
        return;
    }
    crate::land::each_under(work.len(), &one);
    crate::shadow::copy_all(moves);
}

impl Own {
    /// Records the sends into `list`; the copies that `looked` says are in
    /// `COPY_DEST`, the others in the common state. Those with a "before" are
    /// left readable by compute shaders.
    ///
    /// # Safety
    /// An open list of ours, whose compute state is set anew behind this.
    pub(super) unsafe fn record(
        &self,
        host: &Host,
        list: &ID3D12GraphicsCommandList,
        dirty: &[(std::sync::Arc<Shadow>, Vec<(usize, usize)>)],
        looked: impl Fn(&Shadow) -> bool,
        from: Option<&ID3D12Resource>,
    ) {
        // (With `crate::host::upq`: a copy of the memory in the card's.)
        let source = from.unwrap_or(&self.memory.buffer);
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let write = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        let dest = D3D12_RESOURCE_STATE_COPY_DEST;
        let (mut first, mut last) = (Vec::new(), Vec::new());
        for ((shadow, _), copy) in dirty.iter().zip(&self.copies) {
            for &(a, from, n) in &copy.runs {
                // SAFETY: the caller's; live buffers, ranges inside them.
                unsafe { list.CopyBufferRegion(&shadow.buffer, a as u64, source, from, n as u64) };
            }
            let mut state = (looked(shadow) || !copy.runs.is_empty()).then_some(dest);
            if copy.pairs.1 > 0 {
                if let Some(was) = state {
                    first.push(transition(&shadow.buffer, was, write));
                }
                state = Some(write);
            }
            let hashed = shadow.card_sides().is_some_and(|(_, before, _)| before.is_some());
            if let Some(was) = state
                && hashed
                && (!copy.runs.is_empty() || copy.pairs.1 > 0)
            {
                last.push(transition(&shadow.buffer, was, read));
            }
        }
        // SAFETY: the caller's; live objects.
        unsafe {
            if !first.is_empty() {
                list.ResourceBarrier(&first);
            }
            if let Some(pass) = pass(host)
                && self.copies.iter().any(|c| c.pairs.1 > 0)
            {
                list.SetComputeRootSignature(&pass.root);
                list.SetPipelineState(&pass.pso);
                list.SetComputeRootShaderResourceView(1, source.GetGPUVirtualAddress());
                for ((shadow, _), copy) in dirty.iter().zip(&self.copies).filter(|(_, c)| c.pairs.1 > 0) {
                    list.SetComputeRootUnorderedAccessView(2, shadow.buffer.GetGPUVirtualAddress());
                    const MOST: u32 = 64 * D3D12_CS_DISPATCH_MAX_THREAD_GROUPS_PER_DIMENSION;
                    let (at, words) = copy.pairs;
                    let mut done = 0;
                    while done < words {
                        let n = (words - done).min(MOST);
                        let constants = [at as u32 + done * 8, n];
                        list.SetComputeRoot32BitConstants(0, 2, constants.as_ptr().cast(), 0);
                        list.Dispatch(n.div_ceil(64), 1, 1);
                        done += n;
                    }
                }
            }
            if !last.is_empty() {
                list.ResourceBarrier(&last);
            }
        }
    }

    /// The memory and the bytes of it used.
    pub(super) fn source(&self) -> (&ID3D12Resource, u64) {
        (&self.memory.buffer, self.used)
    }

    /// The memory, to be kept until the submission has run.
    pub(super) fn memory(self) -> Memory {
        self.memory
    }
}

#[cfg(all(test, feature = "diagnostics"))]
mod tests {
    use super::*;

    /// The take-out on the pairs' threads, a copy's runs a job
    /// (`VICTORY_SEND_WIDE`), puts the same bytes where the take-out without
    /// it does, for random copies and dirty ranges: runs long and short, of
    /// whole words and not, more than a job's bytes and less, and
    /// submissions over 4 MiB and under (which without it copies its runs on
    /// several threads and on one). Both put each copy's bytes and pairs.
    #[test]
    fn the_wide_take_out_puts_the_same_bytes() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for round in 0..24 {
            let copies = 1 + next(12);
            let sides: Vec<Vec<u8>> = (0..copies)
                .map(|_| {
                    let len = 4096 + next(if round % 3 == 0 { 3 << 20 } else { 256 << 10 });
                    (0..len).map(|_| next(256) as u8).collect()
                })
                .collect();
            let dirty: Vec<Vec<(usize, usize)>> = sides
                .iter()
                .map(|side| {
                    let mut ranges = Vec::new();
                    let mut at = next(64);
                    while at < side.len() {
                        let len = match next(4) {
                            0 => 4 * (1 + next(SHORT / 4)),
                            1 => 1 + next(SHORT),
                            2 => 1 + next(4096),
                            _ => 1 + next(side.len()),
                        };
                        let end = (at + len).min(side.len());
                        ranges.push((at, end));
                        at = end + 1 + next(512);
                    }
                    ranges
                })
                .collect();
            let (copies, used) = layout(dirty.iter().map(|r| &r[..]));
            let sides_at: Vec<(usize, &[(usize, usize)])> =
                sides.iter().zip(&dirty).map(|(side, ranges)| (side.as_ptr() as usize, &ranges[..])).collect();
            let mut put = [false, true].map(|wide| {
                // (On 8 bytes, as the card's memory is: the pairs are stored by words.)
                let mut memory = vec![0u64; (used as usize).div_ceil(8)];
                take_out(&sides_at, &copies, memory.as_mut_ptr() as usize, wide);
                memory.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>()
            });
            assert!(put[0] == put[1], "round {round}: the bytes differ ({} copies, {used} bytes)", copies.len());
            // And they are the sends: each run's bytes, each word's pair.
            let memory = std::mem::take(&mut put[0]);
            for ((side, ranges), copy) in sides.iter().zip(&dirty).zip(&copies) {
                for &(a, to, n) in &copy.runs {
                    assert_eq!(&memory[to as usize..to as usize + n], &side[a..a + n], "round {round}: a run");
                }
                let mut pair = copy.pairs.0 as usize;
                for &(a, b) in ranges.iter().filter(|r| short(r.0, r.1 - r.0)) {
                    for offset in (a..b).step_by(4) {
                        let word = |m: &[u8], at: usize| u32::from_le_bytes(m[at..at + 4].try_into().unwrap());
                        assert_eq!((word(&memory, pair), word(&memory, pair + 4)), (offset as u32, word(side, offset)), "round {round}: a pair");
                        pair += 8;
                    }
                }
            }
        }
    }

    /// A copy's runs are one job, or several where they pass a job's bytes,
    /// and every byte of every run is in one job, in order.
    #[test]
    fn a_copys_runs_are_a_job_cut_at_its_bytes() {
        let moves = [(0x10_0000, 0x900_0000, 100), (0x20_0000, 0x900_1000, WIDE_PIECE + 10), (0x40_0000, 0x910_0000, 8)];
        let jobs = move_jobs(&moves, &[1, 1, 3]);
        assert_eq!(
            jobs,
            [
                vec![(0x10_0000, 0x900_0000, 100)],
                vec![(0x20_0000, 0x900_1000, WIDE_PIECE)],
                vec![(0x20_0000 + WIDE_PIECE, 0x900_1000 + WIDE_PIECE, 10), (0x40_0000, 0x910_0000, 8)],
            ],
            "the empty copy has none"
        );
        assert!(move_jobs(&[], &[0, 0]).is_empty());
    }

    /// The copies that sent the most come first, ties by address, and the
    /// bytes of all count every copy.
    #[test]
    fn the_copies_that_sent_the_most_come_first() {
        let mut by = ByCopy::new();
        by.insert((0x3000, 64), (10, 1));
        by.insert((0x1000, 64), (500, 4));
        by.insert((0x2000, 64), (500, 2));
        by.insert((0x4000, 64), (70, 1));
        let (all, copies, top) = most(by, 3);
        assert_eq!((all, copies), (1080, 4));
        assert_eq!(top, [((0x1000, 64), (500, 4)), ((0x2000, 64), (500, 2)), ((0x4000, 64), (70, 1))]);
        assert_eq!(most(ByCopy::new(), 5), (0, 0, Vec::new()));
    }

    /// A copy's sends count under its one origin, under several where its
    /// changes came from more, and under none where it said none; taking
    /// them leaves 0.
    #[test]
    fn what_goes_up_is_counted_by_where_it_came_from() {
        use crate::shadow::origin;
        assert_eq!(bucket(origin::WHOLE), 0);
        assert_eq!(bucket(origin::MERGED), 4);
        assert_eq!(bucket(origin::AGAIN), 7);
        assert_eq!(bucket(origin::CHANGED | origin::MERGED), SEVERAL);
        assert_eq!(bucket(0), NONE);
        let by = [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; ORIGINS];
        const MB: u64 = 1 << 20;
        sent_by_origin(&by, origin::CHANGED, 2 * MB, MB);
        sent_by_origin(&by, origin::CHANGED, 2 * MB, 0);
        sent_by_origin(&by, origin::MERGED, 6 * MB, 0);
        sent_by_origin(&by, origin::CHANGED | origin::UNDER, 0, 4 * MB);
        sent_by_origin(&by, 0, MB, 0);
        let per = origins_taken(&by, 2.0);
        assert_eq!(per[1], [2.0, 0.5], "the words that changed");
        assert_eq!(per[4], [3.0, 0.0], "merged landings");
        assert_eq!(per[SEVERAL], [0.0, 2.0]);
        assert_eq!(per[NONE], [0.5, 0.0]);
        assert_eq!(per.iter().flatten().sum::<f64>(), 8.0, "nothing elsewhere");
        assert!(origins_taken(&by, 2.0).iter().flatten().all(|&mb| mb == 0.0), "taken");
    }
}
