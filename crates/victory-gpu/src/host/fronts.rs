//! One prelude a part instead of one a list (`VICTORY_FEWER_LISTS=1`; off
//! by default; A/B-able with `VICTORY_AB=<s>,VICTORY_FEWER_LISTS`).
//!
//! A list's prelude (`HostList::prelude`) moves the host textures the list
//! names from their real state to the one the list starts with, copies a
//! depth texture's twin side the list finds behind, and uploads the title
//! textures the list samples that changed. Each was a list of its own just
//! before its title list: a timing run (t18ae) had 69 of them a frame for 214
//! title lists in 38 submissions (a third of the lists need one), every one
//! a list on the card (and with timing one sending and wait each).
//!
//! With the switch a list's prelude goes into its part's front prelude, one
//! list in front of the part's first list, when it only widens the read
//! states of textures no list of the part before it names; otherwise it
//! stays just before its list, as without. A part is what goes to the queue
//! in one call (`parts` of `Host::submit`), so no prelude goes into an
//! earlier call than before.
//!
//! What lists say they use is not enough to go by. A list reads textures it
//! does not name, and the title does so: shaders that pick a view from the
//! heap by a computed index read the depth textures of the shadow maps in
//! lists no table of which names them (`HostList::twins_to_depth`), and the
//! textures such shaders pick are uploaded once, by one list, and sampled by
//! others without a word (`State::heap_textures`). Nor is a texture's first
//! use in a list a barrier in the list: its prelude holds the only one
//! (`HostList::transition`). So a list's prelude stays before its list if it
//! holds
//!
//! - an upload or a twin's copy: an earlier list of the part that picks the
//!   texture by index would read the bytes it was to read only later;
//! - a state move out of a state it was written in, or into one it is
//!   written in (that of an upload or a copy too): the move is the wait
//!   between an earlier list's reads or writes of the texture and this one's,
//!   and the earlier list would find the texture laid out for the new state;
//! - a state move that takes a read away from it: the same of the layout;
//! - an aliasing barrier (a texture's first upload out of a block,
//!   `crate::pool`): it is for whatever else lay in that memory, which an
//!   earlier list may still use.
//!
//! What is left are moves from a set of read states to a larger one
//! ([`widens`]), and for those the order does not show:
//!
//! - The preludes are worked out as before, one after the other in the
//!   order of the lists, after the list's steps ran and before the next
//!   list's do: the real states, the twins' sides and the uploads claimed
//!   are what they were. Only where the commands go changes.
//! - The move changes no byte, and whatever an earlier list may do with the
//!   texture before it, it may do after it: in a read state nothing writes
//!   it, named or not, and every read the old state allows the new one does.
//!   So an earlier list that does not name the texture reads the same.
//! - An earlier list that names the texture (in its states, its twins'
//!   sides or its uploads, `HostList::touches`) moves it from and to states
//!   its own prelude and barriers are written for: the prelude then stays.
//!   An earlier list's own prelude names only what its list names. In front
//!   the moves come after the preludes of the part's earlier lists (in list
//!   order).
//!
//! What this does not prove: a barrier between two lists also holds up work
//! that has nothing to do with its texture, which a list after it may have
//! had the good of without asking (a wait the title leaves out, or one we
//! lose). On the card only a run shows that, so the switch stays off.
//! Nor is the gain known: most preludes move a texture into or out of a
//! state it is written in, and those stay (counted: the frame account line).
//!
//! The compares of copies in the card's memory are one list a submission
//! already (`Host::card_before`, behind its lists, only where its shaders may
//! write a copy in the card's memory: 28 a frame of that run's 38
//! submissions), and each flight lands by its own. One for several submissions would compare after a later
//! submission's shaders ran too: other pieces flagged, other hashes kept.
//! The list that brings those copies up to date (`send::Own::record`, in
//! `Host::card_before`) goes to the queue at once while the queue's order
//! is held for the relay; it stays as it is.

use std::collections::HashSet;

/// Whether preludes go into their part's front (`VICTORY_FEWER_LISTS=1`, or
/// its phase of `VICTORY_AB`).
pub(crate) fn on() -> bool {
    #[cfg(test)]
    if let Some(on) = tests::FORCED.get() {
        return on;
    }
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_FEWER_LISTS") {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_FEWER_LISTS"))
}

/// Whether a move from `from` to `to` (host states) only adds reads to
/// those the texture may be read by: both are read states, and all of
/// `from` is in `to`. (The common state is none: it stands for writes too.)
pub(super) fn widens(from: u32, to: u32) -> bool {
    /// Vertex and constant buffer, index buffer, depth read, the shader
    /// reads, indirect argument, copy source, resolve source.
    const READS: u32 = 0x1 | 0x2 | 0x20 | 0x40 | 0x80 | 0x200 | 0x800 | 0x2000;
    from != 0 && (from | to) & !READS == 0 && from & !to == 0
}

/// Where a list's prelude goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Put {
    /// Into the part's front prelude.
    Front,
    /// A list of its own just before its list, as without the switch.
    Before,
}

/// What the lists of the part so far name.
#[derive(Default)]
pub(super) struct Fronts {
    touched: HashSet<usize>,
    /// No list of the part was laid yet.
    first: bool,
}

impl Fronts {
    /// A part begins.
    pub(super) fn part(&mut self) {
        self.touched.clear();
        self.first = true;
    }

    /// Where the prelude of the part's next list goes: it names `named`,
    /// and `stays` if it holds more than moves that widen. Without `merge`
    /// always before its list. The part's first list's prelude goes into
    /// the front, which is the same place.
    pub(super) fn put(&self, merge: bool, named: &[usize], stays: bool) -> Put {
        if merge && (self.first || (!stays && !named.iter().any(|t| self.touched.contains(t)))) {
            Put::Front
        } else {
            Put::Before
        }
    }

    /// The list was laid: from here on what it names is named in the part.
    pub(super) fn laid(&mut self, touches: impl IntoIterator<Item = usize>) {
        self.touched.extend(touches);
        self.first = false;
    }
}

/// A submission's lists as they are laid, run by run, with the preludes
/// put where [`Fronts`] says. `T` is a list as it is sent, `F` the front
/// prelude while it is recorded.
pub(super) struct Layer<T, F> {
    /// What goes to the queue, in order.
    pub(super) lists: Vec<Option<T>>,
    /// Where each run's lists start in `lists`.
    pub(super) firsts: Vec<usize>,
    fronts: Fronts,
    merge: bool,
    /// Where the part's front goes in `lists`, the run that begins the part
    /// (the front is that run's prelude list), and the front once opened.
    at: usize,
    owner: usize,
    front: Option<F>,
}

impl<T, F> Layer<T, F> {
    pub(super) fn new(merge: bool, runs: usize) -> Self {
        Self {
            lists: Vec::with_capacity(2 * runs + 1),
            firsts: Vec::with_capacity(runs),
            fronts: Fronts::default(),
            merge,
            at: 0,
            owner: 0,
            front: None,
        }
    }

    /// Run `run` begins, a part with it if `part`. The front of the part
    /// before goes in first (`close` closes it): where it went, if it did.
    pub(super) fn begin(&mut self, run: usize, part: bool, close: impl FnOnce(F) -> Option<T>) -> Option<usize> {
        let put = if part || run == 0 { self.end(close) } else { None };
        if part || run == 0 {
            self.fronts.part();
            (self.at, self.owner) = (self.lists.len(), run);
        }
        self.firsts.push(self.lists.len());
        put
    }

    /// Where the prelude of the run begun last goes ([`Fronts::put`]).
    pub(super) fn put(&self, named: &[usize], stays: bool) -> Put {
        self.fronts.put(self.merge, named, stays)
    }

    /// Whether the run begun last is its part's first (diagnostics).
    #[cfg(feature = "diagnostics")]
    pub(super) fn first(&self) -> bool {
        self.fronts.first
    }

    /// The part's front to record into, opened by `open` (given the run
    /// that begins the part) the first time.
    pub(super) fn front(&mut self, open: impl FnOnce(usize) -> F) -> &mut F {
        let owner = self.owner;
        self.front.get_or_insert_with(|| open(owner))
    }

    /// A list goes to the queue after those so far.
    pub(super) fn push(&mut self, list: Option<T>) {
        self.lists.push(list);
    }

    /// The run's own list was pushed; it names `touches`.
    pub(super) fn laid(&mut self, touches: impl IntoIterator<Item = usize>) {
        self.fronts.laid(touches);
    }

    /// The last part's front goes in (`close` closes it): where it went,
    /// if it did.
    pub(super) fn end(&mut self, close: impl FnOnce(F) -> Option<T>) -> Option<usize> {
        let front = self.front.take()?;
        put_front(&mut self.lists, &mut self.firsts, self.at, close(front));
        Some(self.at)
    }
}

/// Puts the part's front prelude into `lists` at `at` (where the part's
/// first list's lists began): the part's first list starts with it, the
/// lists after it are one further on.
pub(super) fn put_front<T>(lists: &mut Vec<Option<T>>, firsts: &mut [usize], at: usize, front: Option<T>) {
    lists.insert(at, front);
    for first in firsts.iter_mut().filter(|first| **first > at) {
        *first += 1;
    }
}

/// As [`put_front`], for the marks of what each list is (diagnostics,
/// timing): the front's mark at `at`, the later ones one further on.
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(super) fn mark_front<K>(marks: &mut Vec<(usize, K)>, at: usize, kind: K) {
    let place = marks.iter().position(|m| m.0 >= at).unwrap_or(marks.len());
    for mark in &mut marks[place..] {
        mark.0 += 1;
    }
    marks.insert(place, (at, kind));
}

/// Counts where a prelude went (`first`: of its part's first list; `pinned`:
/// it holds an aliasing barrier; `stays`: more than moves that widen), for
/// the frame account line.
#[cfg(feature = "diagnostics")]
pub(super) fn count(put: Put, first: bool, pinned: bool, stays: bool) {
    use crate::copystat::{C, add};
    match put {
        Put::Front if first => {}
        Put::Front => add(C::PreludesMerged, 1),
        Put::Before if pinned => add(C::PreludesPinned, 1),
        Put::Before if stays => add(C::PreludesStay, 1),
        Put::Before => add(C::PreludesApart, 1),
    }
}

#[cfg(test)]
pub(super) mod tests;
