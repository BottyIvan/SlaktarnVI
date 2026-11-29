//! Renderer port 1 for the places the title writes after it sent the
//! submission that reads them (`VICTORY_PORT_LATE=1`, with
//! `VICTORY_PORT_CONSTANTS=1`; off by default).
//!
//! What the title does: a few small constant buffers (176 bytes to 2.4 KiB,
//! six places in one frame of the boat, the same addresses run after run)
//! that a pass of its writes through an unordered view and the next
//! submission reads, it writes again on the CPU after that submission was
//! sent, for up to a frame (`card_steps`' learning, run `gw1`). The
//! console's card reads them when the draws run, a frame behind.
//!
//! What the layer did: the learned pages' fills wait for the flights ahead
//! before the submission is prepared, so they read late enough (35-90 ms a
//! frame of the submitting thread, rt7/rt8), and a gate that skipped that wait
//! drew the old bytes (stretched characters, run `gt2`).
//!
//! What is done here instead: their memory is private, committed and
//! read-write (one title allocation, `MEM_WRITE_WATCH`; the card reads and
//! writes such memory in place, test
//! `warp_write_watched_private_memory_is_used_in_place`). The pages learned
//! are kept in a book beside the pipeline book; in later runs a title buffer
//! or window of at most [`MOST`] that holds one is placed in place by
//! renderer port 1 (a region of its own 64 KiB pages), and renderer port 5
//! reads the constant buffers there where they are. The card then reads
//! them at the draw, as the console's does, and nothing is filled, so
//! nothing waits.
//!
//! What it assumes: port 1's assumption (no CPU step of ours reads the
//! memory a submission in the air writes there); its frame-rate line counts
//! the fills that still read ported memory on the CPU.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// The book's page size: what the learning keeps.
const PAGE: u64 = 4096;

/// The book's file in the pipeline book's folder: one page address a line, in hex.
const FILE: &str = "late-pages.txt";

/// The most bytes of a title buffer or window placed for a booked cell: a
/// bigger one stays a copy (its fills wait as before).
pub(crate) const MOST: u64 = 16 << 20;

/// What is placed around a booked page: its cell of the windows' grid (4 MiB,
/// `crate::shadow`'s whole windows), every title buffer and window that touches
/// it. A copy beside a view in place would not see the card's writes there, and
/// fills out of it would not wait for them: within a cell everything is in place
/// or nothing is, as in the 32-bit heap.
pub(crate) const CELL: u64 = 4 << 20;

/// Whether booked pages are placed in place (`VICTORY_PORT_LATE=1`, with renderer port 1).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::port::on() && crate::switch::on("VICTORY_PORT_LATE"))
}

struct Book {
    pages: BTreeSet<u64>,
    file: Option<PathBuf>,
    /// Pages added this run.
    added: u64,
}

fn book() -> &'static Mutex<Book> {
    static BOOK: OnceLock<Mutex<Book>> = OnceLock::new();
    BOOK.get_or_init(|| {
        let file = crate::pipeline::kept_folder().map(|dir| dir.join(FILE));
        let pages = file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .map(|text| parse(&text))
            .unwrap_or_default();
        if !pages.is_empty() {
            tracing::info!(
                pages = pages.len(),
                placed = on(),
                "places the title writes after sending, known from earlier runs (VICTORY_PORT_LATE: in place)"
            );
        }
        Mutex::new(Book { pages, file, added: 0 })
    })
}

/// The pages a book's text names (lines of hex addresses; others are passed over).
fn parse(text: &str) -> BTreeSet<u64> {
    text.lines()
        .filter_map(|l| u64::from_str_radix(l.trim().trim_start_matches("0x"), 16).ok())
        .map(|a| a / PAGE * PAGE)
        .collect()
}

/// The learning found the title writing the page at `at` after sending: kept
/// for later runs.
pub(crate) fn learned(at: u64) {
    let page = at / PAGE * PAGE;
    let mut book = book().lock().unwrap_or_else(|e| e.into_inner());
    if !book.pages.insert(page) {
        return;
    }
    book.added += 1;
    if let Some(file) = &book.file
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file)
    {
        let _ = writeln!(f, "{page:#x}");
    }
}

/// Whether `[at, at + len)` touches a cell that holds a booked page.
pub(crate) fn touches(at: u64, len: u64) -> bool {
    let Some(end) = at.checked_add(len.max(1)) else {
        return false;
    };
    let book = book().lock().unwrap_or_else(|e| e.into_inner());
    book.pages.range(at / CELL * CELL..end.next_multiple_of(CELL)).next().is_some()
}

/// The booked cell that holds all of `[at, end)`, if one does.
pub(crate) fn cell_for(at: u64, end: u64) -> Option<u64> {
    let cell = at / CELL * CELL;
    (on() && end <= cell + CELL && touches(cell, CELL)).then_some(cell)
}

/// Diagnostics: fills on the CPU that read a booked page, by what they fill (a
/// table's constant buffer slot, a buffer, other: a root constant buffer off 256
/// bytes and the like), since the start.
#[cfg(feature = "diagnostics")]
static FILLS: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

/// A fill of `len` bytes at `src` was done on the CPU ([`FILLS`]).
#[cfg(feature = "diagnostics")]
pub(crate) fn filled(src: usize, len: usize, kind: usize) {
    let book = book().lock().unwrap_or_else(|e| e.into_inner());
    if book.pages.is_empty() || book.pages.range(src as u64 / PAGE * PAGE..(src + len.max(1)) as u64).next().is_none() {
        return;
    }
    FILLS[kind.min(2)].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Diagnostics, once, a minute into the frame-rate lines: what title buffers and
/// windows hold each booked page, how big, and whether in place.
#[cfg(feature = "diagnostics")]
pub(crate) fn log_once() {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static CALLS: AtomicU64 = AtomicU64::new(0);
    if CALLS.fetch_add(1, Relaxed) != 60 {
        return;
    }
    let pages: Vec<u64> = book().lock().unwrap_or_else(|e| e.into_inner()).pages.iter().copied().collect();
    for page in pages {
        let held: Vec<String> = crate::shadow::covering(page, PAGE)
            .into_iter()
            .map(|(window, start, bytes, made, placed)| {
                format!(
                    "{} {start:#x}+{bytes:#x}{}",
                    if window { "window" } else { "buffer" },
                    if placed { " in place" } else if made { " a copy" } else { " (no copy yet)" }
                )
            })
            .collect();
        tracing::info!(page = format_args!("{page:#x}"), ?held, "a booked page (VICTORY_PORT_LATE): what holds it");
    }
    let n: Vec<u64> = FILLS.iter().map(|f| f.load(std::sync::atomic::Ordering::Relaxed)).collect();
    tracing::info!(
        slots = n[0],
        buffers = n[1],
        other = n[2],
        "fills on the CPU of booked pages since the start (VICTORY_PORT_LATE): tables' constant buffers, buffers, other"
    );
}

/// Whether renderer port 1 is to place `[at, at + len)` for a booked cell.
pub(crate) fn wanted(at: u64, len: u64) -> bool {
    on() && len > 0 && len <= MOST && touches(at, len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_names_pages_and_passes_over_other_lines() {
        let pages = parse("0xda0eef000\n  0xdf25c6580 \nnot a page\n\ndca54f000\n");
        assert_eq!(pages.into_iter().collect::<Vec<_>>(), [0xd_a0ee_f000, 0xd_ca54_f000, 0xd_f25c_6000]);
    }

    #[test]
    fn a_range_touches_the_cell_of_a_booked_page() {
        let book = Book { pages: parse("0xdf387a000\n0xd9e0bf000\n"), file: None, added: 0 };
        let touches = |at: u64, len: u64| book.pages.range(at / CELL * CELL..(at + len).next_multiple_of(CELL)).next().is_some();
        assert!(touches(0xd_f387_aa00, 0x7e30), "the buffer over the page");
        assert!(touches(0xd_f380_0000, CELL), "its window");
        assert!(touches(0xd_f3be_0000, 0x10), "elsewhere in the cell");
        assert!(!touches(0xd_f3c0_0000, 0x10), "the next cell");
        assert!(!touches(0xd_f37f_fff0, 0x10), "the cell before");
        assert!(touches(0xd_f37f_fff0, 0x20), "a buffer reaching into the cell");
        assert!(touches(0xd_9e00_0000, 0x10));
    }
}
