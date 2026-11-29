//! The console's ray-tracing node test, `image_bvh_intersect_ray` and
//! `image_bvh64_intersect_ray`, as inline DXIL: the host has no instruction
//! that tests one ray against one node of the title's own structures.
//!
//! [`crate::bvh`] says what the instruction computes and is the reference:
//! the code made here does the same float operations in the same order
//! (DXIL float operations carry no fast-math flags, so the host may not
//! reorder or fuse them), and the tests in `intersect_tests.rs` run it on
//! the card against the reference.
//!
//! The title's nodes are in title memory, named by address: they are read
//! through the host's copies of title memory ([`Lower::memory`]), one look
//! in its directory per node (two for a 128-byte box node). The lanes of a
//! wave name copies of their own: in compute a loop takes one copy a turn,
//! with the lanes whose node is in it (most often all), and they read their
//! 64 bytes through one view. (Each load through a view per lane was a loop
//! of its own on the host: seven to ten a node, most of a trace's time.)
//!
//! Shape of the code, under the instruction's lane guard:
//!
//! ```text
//! the node's first 16 dwords, whatever its kind
//! kind = pointer & 7
//! box (4, 5):  4 child pointers; 24 box floats (kind 5: 12 more dwords from the
//!              second half) or 24 halves widened (kind 4); four slab tests; the
//!              sorting network
//! triangle (0-3): the id dword, three vertices at the bytes it names; the watertight test
//! other (6, 7): a triangle miss
//! ```

use super::{Attr, Bin, Fields, Inst, Lower, Operand, Reg, Term, V, Why, flags, pred};
use crate::bvh;
use crate::resource::BvhNodes;

#[cfg(test)]
thread_local! {
    /// The tests' stand-in for title memory ([`Lower::memory_slot`]): a
    /// heap slot holding a raw buffer, the title address of its first
    /// byte, and maybe the slot of a second view and a block size (as a
    /// shift): odd blocks are read through the second view (the lanes of a
    /// wave in two copies, as the title's are in many). (The card tests
    /// have no host to keep copies of title memory and their directory.)
    pub(in crate::emit) static TEST_MEMORY: std::cell::Cell<Option<(u32, u64, Option<(u32, u32)>)>> =
        const { std::cell::Cell::new(None) };

    /// The tests' stand-in for the host's switches ([`Lower::host_switch`]):
    /// the [`crate::emit::shader::MEMORY_SWITCHES`] dword, the same in every
    /// frame. (The tests' programs over [`TEST_MEMORY`] have no faults'
    /// buffer to read it from, and with none a program has no switches.)
    pub(in crate::emit) static TEST_SWITCHES: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// Where the instruction's node is.
#[derive(Clone, Copy)]
enum NodeAt {
    /// At this byte of a raw buffer of the host.
    Buffer { handle: V, byte: V },
    /// In title memory: the heap slot of the host copy holding the node's
    /// first 64 bytes (each lane its own) and the node's byte in it
    /// ([`Lower::bvh_memory`]), the node's address, for the second half of
    /// a 128-byte node, and whether there is a copy.
    Memory { slot: V, byte: V, low: V, high: V, mapped: V },
}

/// The ray operands, as floats.
struct Ray {
    extent: V,
    origin: [V; 3],
    direction: [V; 3],
    inverse: [V; 3],
}

impl<'a> Lower<'a> {
    /// `image_bvh_intersect_ray` and `image_bvh64_intersect_ray`.
    pub(super) fn bvh(&mut self, inst: &Inst, b: usize, i: usize) -> Result<(), Why> {
        let Fields::Image {
            data,
            addr,
            rsrc,
            dmask,
            a16,
            d16,
            tfe,
            lwe,
            ..
        } = &inst.fields
        else {
            unreachable!()
        };
        if *a16 || *d16 || *tfe || *lwe || *dmask != 0xf {
            return Err("a ray-tracing node test with 16-bit operands or a partial result");
        }
        let wide = inst.name() == "image_bvh64_intersect_ray";
        // Operand VGPRs in order: the node pointer (two dwords in the
        // 64-bit form), the ray's extent, origin, direction and inverse
        // direction.
        let mut regs = Vec::new();
        for a in addr {
            if let Operand::Vector { reg, dwords } = *a {
                regs.extend((0..dwords).map(|k| reg + k));
            }
        }
        if regs.len() != if wide { 12 } else { 11 } {
            return Err("a ray-tracing node test's operands");
        }
        let Operand::Vector { reg: dst, .. } = *data else {
            return Err("a ray-tracing node test's result");
        };
        let site = (b, i);
        let nodes = self
            .x
            .res
            .bvh
            .iter()
            .find(|n| n.0 == site)
            .map(|n| n.1)
            .ok_or("an untracked ray-tracing structure")?;
        let (sort, barycentrics) = match nodes {
            BvhNodes::Resource => (true, true),
            BvhNodes::Memory { word1, word3 } => (
                word1 & bvh::BOX_SORT != 0,
                word3 & bvh::RETURN_BARYCENTRICS != 0,
            ),
        };
        if !barycentrics {
            // Mode 0 returns a triangle id and a hit status in the last two
            // dwords; no program of the title asks for it.
            return Err("a ray-tracing structure that returns triangle ids");
        }
        let guard = self.guard(b, i)?;
        let mut x = Vec::with_capacity(regs.len());
        for &r in &regs {
            let v = inst.read(Reg::V(r)).ok_or("an unread operand")?;
            x.push(self.i32_of(v)?);
        }
        let pointer = x[0];
        let pointer_high = wide.then(|| x[1]);
        let f: Vec<V> = x[1 + usize::from(wide)..]
            .iter()
            .map(|&v| self.as_float(v))
            .collect();
        let ray = Ray {
            extent: f[0],
            origin: [f[1], f[2], f[3]],
            direction: [f[4], f[5], f[6]],
            inverse: [f[7], f[8], f[9]],
        };
        let c = self.cur;
        let at = match nodes {
            BvhNodes::Resource => {
                let src = self
                    .descriptors
                    .get(&(site, false))
                    .copied()
                    .ok_or("an untracked ray-tracing structure")?;
                let handle = self.handle(site, src, false, (11, 0))?;
                // (pointer >> 3) << 6 from the buffer's start.
                let (kind_bits, k3) = (self.s.m.i32(!7), self.s.m.i32(3));
                let byte = self.s.m.bin(c, Bin::And, pointer, kind_bits);
                let byte = self.s.m.bin(c, Bin::Shl, byte, k3);
                NodeAt::Buffer { handle, byte }
            }
            BvhNodes::Memory { .. } => {
                let Operand::Scalar { code, .. } = *rsrc else {
                    return Err("a ray-tracing structure descriptor not in SGPRs");
                };
                let mut words = [pointer; 2];
                for (k, w) in words.iter_mut().enumerate() {
                    let v = inst
                        .read(Reg::S(code + k as u8))
                        .ok_or("an unread operand")?;
                    *w = self.i32_of(v)?;
                }
                let (low, high) = self.bvh_address(words[0], words[1], pointer, pointer_high);
                // One look for the node's copy, before the branches: a
                // node is 64 bytes on 64, so its first half lies in one
                // 64 KiB page whatever its kind.
                let (slot, byte, mapped) = self.bvh_memory(low, high, guard);
                NodeAt::Memory {
                    slot,
                    byte,
                    low,
                    high,
                    mapped,
                }
            }
        };
        let zero = self.s.m.i32(0);
        let gate = self.begin_guarded(guard);
        // The 64 bytes every kind reads from: once, before the branches.
        let node = self.bvh_node_words(at, 0, 16, false);
        let head = self.cur;
        let (k4, k6, k7) = (self.s.m.i32(4), self.s.m.i32(6), self.s.m.i32(7));
        let kind = self.s.m.bin(head, Bin::And, pointer, k7);
        let pair = self.s.m.bin(head, Bin::And, pointer, k6);
        let is_box = self.s.m.cmp(head, pred::EQ, pair, k4);
        let is_triangle = self.s.m.cmp(head, pred::IULT, kind, k4);
        let (box_block, leaf_block) = (self.s.m.new_block(), self.s.m.new_block());
        let (triangle_block, join) = (self.s.m.new_block(), self.s.m.new_block());
        self.s
            .m
            .terminate(head, Term::CondBr(is_box, box_block, leaf_block));
        self.s
            .m
            .terminate(leaf_block, Term::CondBr(is_triangle, triangle_block, join));
        self.cur = box_block;
        let boxes = self.bvh_boxes(at, &node, kind, &ray, sort);
        let box_end = self.cur;
        self.s.m.terminate(box_end, Term::Br(join));
        self.cur = triangle_block;
        let triangle = self.bvh_triangle(&node, kind, &ray);
        let triangle_end = self.cur;
        self.s.m.terminate(triangle_end, Term::Br(join));
        self.cur = join;
        // Kinds 6 and 7 (an instance, a procedural primitive): not known
        // what the console returns; the title's programs do not read it.
        let other = bvh::MISS.map(|f| self.s.m.i32(f.to_bits()));
        let i32t = self.s.t.i32;
        let mut results = Vec::with_capacity(4);
        for k in 0..4 {
            let phi = self.s.m.phi(join, i32t);
            self.s.m.set_phi(
                phi,
                vec![
                    (boxes[k], box_end),
                    (triangle[k], triangle_end),
                    (other[k], leaf_block),
                ],
            );
            results.push((phi, zero));
        }
        let results = self.end_guarded(gate, &results);
        for (k, &r) in results.iter().enumerate() {
            self.write(inst, Reg::V(dst + k as u8), r, guard);
        }
        // The walk's state ([`super::super::walk_cycles`]).
        let walk = crate::ir::WALK_REG;
        if inst.write(walk).is_some() {
            let old = inst.read(walk).ok_or("an unread operand")?;
            let old = self.i32_of(old)?;
            let new = self.walk_state(old, pointer);
            self.write(inst, walk, new, guard);
        }
        Ok(())
    }

    /// The walk state ([`crate::ir::WALK_REG`]) after a test of the node at
    /// `pointer`: bits 20-31 the hash of the node before, 8-19 this one's, and
    /// 0-7 the tests in a row whose node was the one of two tests before (at
    /// most 255).
    fn walk_state(&mut self, old: V, pointer: V) -> V {
        let c = self.cur;
        let k = |l: &mut Self, v: u32| l.s.m.i32(v);
        let (k8, k12, k20, k24) = (k(self, 8), k(self, 12), k(self, 20), k(self, 24));
        let (k255, k4095, one, zero) = (k(self, 0xFF), k(self, 0xFFF), k(self, 1), k(self, 0));
        let a = self.s.m.bin(c, Bin::LShr, pointer, k12);
        let b = self.s.m.bin(c, Bin::LShr, pointer, k24);
        let hash = self.s.m.bin(c, Bin::Xor, pointer, a);
        let hash = self.s.m.bin(c, Bin::Xor, hash, b);
        let hash = self.s.m.bin(c, Bin::And, hash, k4095);
        let last = self.s.m.bin(c, Bin::LShr, old, k8);
        let last = self.s.m.bin(c, Bin::And, last, k4095);
        let before = self.s.m.bin(c, Bin::LShr, old, k20);
        let count = self.s.m.bin(c, Bin::And, old, k255);
        let more = self.s.m.bin(c, Bin::Add, count, one);
        let room = self.s.m.cmp(c, pred::IULT, count, k255);
        let more = self.s.m.select(c, room, more, k255);
        let again = self.s.m.cmp(c, pred::EQ, hash, before);
        let count = self.s.m.select(c, again, more, zero);
        let older = self.s.m.bin(c, Bin::Shl, last, k20);
        let this = self.s.m.bin(c, Bin::Shl, hash, k8);
        let state = self.s.m.bin(c, Bin::Or, older, this);
        self.s.m.bin(c, Bin::Or, state, count)
    }

    /// The loops a walking lane is cut out of ([`super::super::walk_cycles`]):
    /// for each block with a node test, the innermost loop around it (a loop
    /// around a walk, one ray after another, keeps its own limit).
    pub(super) fn find_walk_loops(&mut self) {
        let p = self.x.p;
        let reached = |s: &Self, q: usize| s.block[q].is_some() && s.rpo[q] != usize::MAX;
        let mut bodies = Vec::new();
        for &h in self.counters.keys() {
            let mut body = std::collections::HashSet::from([h]);
            let mut stack: Vec<usize> = p.blocks[h]
                .preds
                .iter()
                .copied()
                .filter(|&q| reached(self, q) && self.rpo[h] <= self.rpo[q])
                .collect();
            while let Some(x) = stack.pop() {
                if reached(self, x) && body.insert(x) {
                    stack.extend(p.blocks[x].preds.iter().copied());
                }
            }
            bodies.push((h, body));
        }
        for (b, block) in p.blocks.iter().enumerate() {
            if !block.insts.iter().any(|i| i.write(crate::ir::WALK_REG).is_some()) {
                continue;
            }
            let inner = bodies.iter().filter(|(_, body)| body.contains(&b)).min_by_key(|(_, body)| body.len());
            if let Some(&(h, _)) = inner {
                self.walk_loops.insert(h);
            }
        }
    }

    /// Whether the lane leaves walk loop `header` at block `b`'s branch: its
    /// last [`super::WALK_REPEATS`] tests met the node of two tests before, at
    /// least as many turns into the loop (a state left from an earlier walk
    /// lasts one test).
    pub(super) fn walk_stuck(&mut self, b: usize, header: usize) -> Option<V> {
        if !self.walk_loops.contains(&header) {
            return None;
        }
        let state = self.x.p.blocks[b].insts.last()?.read(crate::ir::WALK_REG)?;
        let state = self.i32_of(state).ok()?;
        let turns = self.counters.get(&header)?.0;
        let c = self.cur;
        let (k255, least) = (self.s.m.i32(0xFF), self.s.m.i32(super::WALK_REPEATS));
        let repeats = self.s.m.bin(c, Bin::And, state, k255);
        let round = self.s.m.cmp(c, pred::IUGE, repeats, least);
        let into = self.s.m.cmp(c, pred::IUGE, turns, least);
        let stuck = self.s.m.bin(c, Bin::And, round, into);
        match self.host_switch(crate::emit::shader::SWITCH_WALKS_RUN_ON) {
            Some(run_on) => {
                let no = self.s.m.bool(false);
                Some(self.s.m.select(c, run_on, no, stuck))
            }
            None => Some(stuck),
        }
    }

    /// Whether the host's switch `bit` is on this frame
    /// ([`crate::emit::shader::MEMORY_SWITCHES`], read once at the start), where
    /// the program has the faults' buffer; made in the current block. A
    /// switch whose code the translations leave out
    /// ([`crate::emit::node_b128`], [`crate::emit::flat_copy`]) is none.
    pub(super) fn host_switch(&mut self, bit: u32) -> Option<V> {
        use crate::emit::shader::{MEMORY_SWITCHES, SLOT_FAULTS, SWITCH_FLAT_COPY, SWITCH_NODE_B128};
        #[cfg(test)]
        if let Some(word) = TEST_SWITCHES.get() {
            return Some(self.s.m.bool(word & bit != 0));
        }
        let left_out = match bit {
            SWITCH_NODE_B128 => !crate::emit::node_b128(),
            SWITCH_FLAT_COPY => !crate::emit::flat_copy(),
            _ => false,
        };
        if left_out {
            return None;
        }
        let &(_, faults) = self.s.root_uavs.iter().find(|r| r.0 == SLOT_FAULTS)?;
        let entry = self.s.entry;
        let (i32t, res) = (self.s.t.i32, self.s.t.res_ret);
        let (at, iu, mask, align) = (
            self.s.m.i32(MEMORY_SWITCHES * 4),
            self.s.m.undef(i32t),
            self.s.m.i8(1),
            self.s.m.i32(4),
        );
        let word = self.s.op(entry, "rawBufferLoad.f32", Attr::ReadOnly, res, 139, &[faults, at, iu, mask, align]);
        let word = self.s.m.extract(entry, word, 0);
        let word = self.s.m.cast(entry, super::Cast::Bitcast, word, i32t);
        let c = self.cur;
        let (bit, zero) = (self.s.m.i32(bit), self.s.m.i32(0));
        let on = self.s.m.bin(c, Bin::And, word, bit);
        Some(self.s.m.cmp(c, pred::NE, on, zero))
    }

    /// Title memory at `low`/`high` for a node's bytes: the heap slot of
    /// the host copy holding the address, the byte in that copy
    /// ([`Lower::memory_slot`]: a page the host has no copy of reads zeros
    /// and is left for the host to fetch from 4 GiB on, for lanes that run)
    /// and whether there is a copy.
    fn bvh_memory(&mut self, low: V, high: V, guard: Option<V>) -> (V, V, V) {
        let (slot, byte) = self.memory_slot(low, high, guard, false);
        let mapped = self.page_there.expect("memory says");
        (slot, byte, mapped)
    }

    /// [`TEST_MEMORY`]'s slot and byte of `low`/`high`, and whether the
    /// address is in its buffer: the buffer at heap slot `slot` holds the
    /// bytes from title address `base` on; any other address reads past
    /// its end, which is zeros.
    #[cfg(test)]
    pub(super) fn test_memory(&mut self, low: V, high: V, slot: u32, base: u64, twin: Option<(u32, u32)>) -> (V, V, V) {
        let c = self.cur;
        let mut slot = self.s.m.i32(slot);
        if let Some((twin, shift)) = twin {
            let (block, zero) = (self.s.m.i32(1 << shift), self.s.m.i32(0));
            let odd = self.s.m.bin(c, Bin::And, low, block);
            let odd = self.s.m.cmp(c, pred::NE, odd, zero);
            let twin = self.s.m.i32(twin);
            slot = self.s.m.select(c, odd, twin, slot);
        }
        let (base_low, base_high) =
            (self.s.m.i32(base as u32), self.s.m.i32((base >> 32) as u32));
        let at = self.s.m.bin(c, Bin::Sub, low, base_low);
        let in_low = self.s.m.cmp(c, pred::IUGE, low, base_low);
        let in_high = self.s.m.cmp(c, pred::EQ, high, base_high);
        let inside = self.s.m.bin(c, Bin::And, in_low, in_high);
        let outside = self.s.m.i32(0xffff_ff00);
        let at = self.s.m.select(c, inside, at, outside);
        (slot, at, inside)
    }

    /// The second 64 bytes of a 128-byte node: in a page, and in a copy, of
    /// their own maybe. Goes on in another block.
    fn bvh_second_half(&mut self, at: NodeAt) -> NodeAt {
        match at {
            NodeAt::Buffer { handle, byte } => {
                let size = self.s.m.i32(64);
                let byte = self.s.m.bin(self.cur, Bin::Add, byte, size);
                NodeAt::Buffer { handle, byte }
            }
            NodeAt::Memory {
                slot,
                byte,
                low,
                high,
                mapped,
            } => {
                let (low, high) = self.address_plus(low, high, 64);
                // A node is 64 bytes on 64: its second half is in its first
                // half's page, at 64 bytes on in the same copy, unless the node
                // begins in the page's last 64 bytes. Only then a look of its
                // own (a read of the directory before the node's, in the walk
                // of every lane).
                // (`low` is the second half's: at the start of a page when the
                // first half began at 0xFFC0.)
                let c = self.cur;
                let (k_page, zero, k64) = (self.s.m.i32(0xFFFF), self.s.m.i32(0), self.s.m.i32(64));
                let within = self.s.m.bin(c, Bin::And, low, k_page);
                let mut crosses = self.s.m.cmp(c, pred::EQ, within, zero);
                // (The host's in-run switch: a look of its own all the same.)
                if let Some(own) = self.host_switch(crate::emit::shader::SWITCH_HALVES_LOOK) {
                    crosses = self.s.m.bin(c, Bin::Or, crosses, own);
                }
                // (The tests' stand-in may change copies every 64 bytes.)
                #[cfg(test)]
                if TEST_MEMORY.get().is_some_and(|m| m.2.is_some_and(|(_, shift)| shift < 16)) {
                    crosses = self.s.m.bool(true);
                }
                let next = self.s.m.bin(c, Bin::Add, byte, k64);
                // Every lane in this block runs the instruction.
                let look = self.begin_guarded(Some(crosses));
                let (own_slot, own_byte, own_mapped) = self.bvh_memory(low, high, None);
                let r = self.end_guarded(look, &[(own_slot, slot), (own_byte, next), (own_mapped, mapped)]);
                NodeAt::Memory {
                    slot: r[0],
                    byte: r[1],
                    low,
                    high,
                    mapped: r[2],
                }
            }
        }
    }

    /// `count` dwords of 64 bytes of a node from its byte `offset`, read
    /// four at a time. Goes on in another block for a node in title memory
    /// ([`Lower::copy_loads`]: one view for the lanes of a copy, and the
    /// loop peeled with `peel`), and with the host's
    /// [`crate::emit::shader::SWITCH_NODE_B128`] in the program.
    fn bvh_node_words(&mut self, at: NodeAt, offset: u32, count: u32, peel: bool) -> Vec<V> {
        let pieces: Vec<(u32, u32)> = (0..count)
            .step_by(4)
            .map(|first| (offset + 4 * first, (count - first).min(4)))
            .collect();
        let byte = match at {
            NodeAt::Buffer { byte, .. } | NodeAt::Memory { byte, .. } => byte,
        };
        // A node is 64 bytes on 64 in title memory, but its copy may begin
        // anywhere on 4 bytes (a whole title buffer's copy begins where the
        // buffer does): 16 bytes a load only where the lane's place is on 16
        // bytes. (The directory says where a page begins in its copy and
        // nothing more.)
        let wide = offset.is_multiple_of(16)
            .then(|| self.host_switch(crate::emit::shader::SWITCH_NODE_B128))
            .flatten()
            .map(|on| {
                let c = self.cur;
                let (k15, zero) = (self.s.m.i32(15), self.s.m.i32(0));
                let low = self.s.m.bin(c, Bin::And, byte, k15);
                let on16 = self.s.m.cmp(c, pred::EQ, low, zero);
                self.s.m.bin(c, Bin::And, on, on16)
            });
        let words = match at {
            NodeAt::Buffer { handle, byte } => {
                let uniform = self.wave_lanes();
                self.view_loads(handle, byte, &pieces, wide, uniform)
            }
            NodeAt::Memory { slot, byte, .. } => self.copy_loads(slot, byte, &pieces, wide, peel),
        };
        words.concat()
    }

    /// Whether every lane that runs is in the host's wave operations: in
    /// compute, but for mesh and geometry programs. (A pixel shader's helper
    /// lanes are not.)
    fn wave_lanes(&self) -> bool {
        self.s.threads.is_some() && self.s.mesh.is_none() && self.s.geometry.is_none()
    }

    /// Dwords of title memory through the host copy at heap slot `slot`
    /// (each lane its own, [`Lower::memory_slot`]) from its byte `byte`: for
    /// each piece (bytes past `byte`, dwords), its dwords. In compute a loop
    /// takes one copy a turn, with the lanes whose bytes are in it (most
    /// often all), and they read every piece through one view: through a
    /// view per lane each load is a loop of the host's own. The reads stay
    /// inside the loop, where the slot is the wave's; past it each lane has
    /// the slot of the turn it left in. `wide`: the lanes that may read 16
    /// bytes a load ([`Lower::view_loads`]). Goes on in another block.
    ///
    /// With `peel` and the host's [`crate::emit::shader::SWITCH_COPY_PEEL`], a
    /// wave whose lanes all name the first lane's copy reads it once without
    /// the loop: the loop's reads write the registers of the turn before, so
    /// the host's code waits there for every load still out, a box node's
    /// first half when it reads the second. (The first half's loop has no
    /// load out before it, and with it peeled too one of the title's walks
    /// took 24 VGPRs more in the shader lab, and two waves fewer.)
    pub(super) fn copy_loads(&mut self, slot: V, byte: V, pieces: &[(u32, u32)], wide: Option<V>, peel: bool) -> Vec<Vec<V>> {
        let props = self.memory_props();
        if !self.wave_lanes() {
            // A pixel shader's helper lanes are not in the host's wave
            // operations (a loop over them would never end for them): a
            // view per lane.
            let handle = self.s.heap_handle(self.cur, slot, false, true, props);
            return self.view_loads(handle, byte, pieces, wide, false);
        }
        let i32t = self.s.t.i32;
        self.s.flags |= flags::WAVE_OPS;
        // The peel: in the block before the loop, so the loop is as before.
        let peel = if peel { self.host_switch(crate::emit::shader::SWITCH_COPY_PEEL) } else { None };
        let peel = peel.map(|on| {
            let c = self.cur;
            let first = self.s.op(c, "waveReadLaneFirst.i32", Attr::NoUnwind, i32t, 118, &[slot]);
            let mine = self.s.m.cmp(c, pred::EQ, slot, first);
            let i1t = self.s.m.type_of(mine);
            let all = self.s.op(c, "waveAllTrue", Attr::NoUnwind, i1t, 114, &[mine]);
            (self.s.m.bin(c, Bin::And, on, all), first)
        });
        let (top, read, latch, back, exit) = (
            self.s.m.new_block(),
            self.s.m.new_block(),
            self.s.m.new_block(),
            self.s.m.new_block(),
            self.s.m.new_block(),
        );
        let peeled = match peel {
            Some((go, first)) => {
                let one = self.s.m.new_block();
                self.s.m.terminate(self.cur, Term::CondBr(go, one, top));
                let handle = self.s.heap_handle(one, first, false, false, props);
                self.cur = one;
                let loaded = self.view_loads(handle, byte, pieces, wide, true);
                let one = self.cur;
                self.s.m.terminate(one, Term::Br(exit));
                Some((loaded, one))
            }
            None => {
                self.s.m.terminate(self.cur, Term::Br(top));
                None
            }
        };
        let first = self
            .s
            .op(top, "waveReadLaneFirst.i32", Attr::NoUnwind, i32t, 118, &[slot]);
        let mine = self.s.m.cmp(top, pred::EQ, slot, first);
        self.s.m.terminate(top, Term::CondBr(mine, read, latch));
        // The same slot in every lane here: one view for the wave.
        let handle = self.s.heap_handle(read, first, false, false, props);
        self.cur = read;
        let loaded = self.view_loads(handle, byte, pieces, wide, true);
        let read = self.cur;
        self.s.m.terminate(read, Term::Br(latch));
        let undef = self.s.m.undef(i32t);
        let mut words: Vec<Vec<V>> = loaded
            .iter()
            .map(|piece| {
                piece
                    .iter()
                    .map(|&w| {
                        let phi = self.s.m.phi(latch, i32t);
                        self.s.m.set_phi(phi, vec![(w, read), (undef, top)]);
                        phi
                    })
                    .collect()
            })
            .collect();
        self.s.m.terminate(latch, Term::CondBr(mine, exit, back));
        self.s.m.terminate(back, Term::Br(top));
        self.cur = exit;
        if let Some((loaded, one)) = peeled {
            for (piece, once) in words.iter_mut().zip(&loaded) {
                for (w, &o) in piece.iter_mut().zip(once) {
                    let phi = self.s.m.phi(exit, i32t);
                    self.s.m.set_phi(phi, vec![(*w, latch), (o, one)]);
                    *w = phi;
                }
            }
        }
        words
    }

    /// [`Lower::raw_loads`], and with `wide` the lanes where it holds read
    /// four dwords a load at 16 bytes, which the host makes one load of
    /// (at 4 bytes, one load a dword); the pieces must then begin on 16
    /// bytes from `byte`. `uniform`: every lane that runs is in wave
    /// operations, and the wave reads 16 bytes a load only if all its lanes
    /// may (a branch the wave takes as one). Goes on in another block with
    /// `wide`.
    fn view_loads(&mut self, handle: V, byte: V, pieces: &[(u32, u32)], wide: Option<V>, uniform: bool) -> Vec<Vec<V>> {
        let Some(mut wide) = wide else {
            return self.raw_loads(handle, byte, pieces, 4);
        };
        debug_assert!(pieces.iter().all(|&(offset, _)| offset.is_multiple_of(16)));
        let c = self.cur;
        if uniform {
            let i1t = self.s.m.type_of(wide);
            self.s.flags |= flags::WAVE_OPS;
            wide = self.s.op(c, "waveAllTrue", Attr::NoUnwind, i1t, 114, &[wide]);
        }
        let (by16, by4, join) = (self.s.m.new_block(), self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(c, Term::CondBr(wide, by16, by4));
        self.cur = by16;
        let a = self.raw_loads(handle, byte, pieces, 16);
        self.s.m.terminate(by16, Term::Br(join));
        self.cur = by4;
        let b = self.raw_loads(handle, byte, pieces, 4);
        self.s.m.terminate(by4, Term::Br(join));
        self.cur = join;
        let i32t = self.s.t.i32;
        a.iter()
            .zip(&b)
            .map(|(pa, pb)| {
                pa.iter()
                    .zip(pb)
                    .map(|(&x, &y)| {
                        let phi = self.s.m.phi(join, i32t);
                        self.s.m.set_phi(phi, vec![(x, by16), (y, by4)]);
                        phi
                    })
                    .collect()
            })
            .collect()
    }

    /// Dwords through the raw view `handle` from its byte `byte`: for each
    /// piece (bytes past `byte`, dwords), its dwords, four a read at
    /// `align` bytes (4, or 16 where every read's place is on 16), in the
    /// current block.
    fn raw_loads(&mut self, handle: V, byte: V, pieces: &[(u32, u32)], align: u32) -> Vec<Vec<V>> {
        let (undef, align) = (self.s.m.undef(self.s.t.i32), self.s.m.i32(align));
        let c = self.cur;
        pieces
            .iter()
            .map(|&(offset, count)| {
                let mut out = Vec::with_capacity(count as usize);
                for first in (0..count).step_by(4) {
                    let n = (count - first).min(4);
                    let k = self.s.m.i32(offset + 4 * first);
                    let at = self.s.m.bin(c, Bin::Add, byte, k);
                    let mask = self.s.m.i8((1u8 << n) - 1);
                    let r = self.s.op(
                        c,
                        "rawBufferLoad.f32",
                        Attr::ReadOnly,
                        self.s.t.res_ret,
                        139,
                        &[handle, at, undef, mask, align],
                    );
                    for k in 0..n {
                        let f = self.s.m.extract(c, r, k);
                        out.push(self.as_int(f));
                    }
                }
                out
            })
            .collect()
    }

    /// The node's title address, [`bvh::node_address`]: the descriptor's
    /// base (dword 0 and the low byte of dword 1, in 256-byte units) plus
    /// `(pointer >> 3) << 6`.
    fn bvh_address(&mut self, word0: V, word1: V, pointer: V, pointer_high: Option<V>) -> (V, V) {
        let c = self.cur;
        let i64t = self.s.m.int(64);
        let (zero, byte) = (self.s.m.i32(0), self.s.m.i32(0xff));
        let base_high = self.s.m.bin(c, Bin::And, word1, byte);
        let base = self.join64(word0, base_high);
        let k8 = self.s.m.int_const(i64t, 8);
        let base = self.s.m.bin(c, Bin::Shl, base, k8);
        let p = self.join64(pointer, pointer_high.unwrap_or(zero));
        let (k3, k6) = (self.s.m.int_const(i64t, 3), self.s.m.int_const(i64t, 6));
        let p = self.s.m.bin(c, Bin::LShr, p, k3);
        let p = self.s.m.bin(c, Bin::Shl, p, k6);
        let a = self.s.m.bin(c, Bin::Add, base, p);
        self.s.flags |= flags::INT64;
        self.split64(a)
    }

    /// The box test ([`bvh::boxes`]): four result dwords. Starts in the
    /// current block and leaves `self.cur` at the block it ends in.
    fn bvh_boxes(&mut self, at: NodeAt, node: &[V], kind: V, ray: &Ray, sort: bool) -> [V; 4] {
        let head = self.cur;
        let children: [V; 4] = std::array::from_fn(|n| node[n]);
        let k5 = self.s.m.i32(5);
        let wide = self.s.m.cmp(head, pred::EQ, kind, k5);
        let (wide_block, half_block) = (self.s.m.new_block(), self.s.m.new_block());
        let join = self.s.m.new_block();
        self.s
            .m
            .terminate(head, Term::CondBr(wide, wide_block, half_block));
        // 32-bit floats: 24 dwords from byte 16.
        self.cur = wide_block;
        let k16 = self.s.m.i32(16);
        let mut words = node[4..16].to_vec();
        let second = self.bvh_second_half(at);
        words.extend(self.bvh_node_words(second, 0, 12, true));
        let floats: Vec<V> = words.iter().map(|&w| self.as_float(w)).collect();
        // (The look for the second half goes on in another block.)
        let wide_block = self.cur;
        self.s.m.terminate(wide_block, Term::Br(join));
        // 16-bit floats: 24 halves in 12 dwords from byte 16, the low half
        // of a dword first.
        self.cur = half_block;
        let words = &node[4..16];
        let f32t = self.s.t.f32;
        let mut halves = Vec::with_capacity(24);
        for n in 0..24 {
            let mut h = words[n / 2];
            if n % 2 == 1 {
                h = self.s.m.bin(half_block, Bin::LShr, h, k16);
            }
            // The conversion reads the low 16 bits.
            halves.push(self.s.op(
                half_block,
                "legacyF16ToF32",
                Attr::ReadNone,
                f32t,
                131,
                &[h],
            ));
        }
        self.s.m.terminate(half_block, Term::Br(join));
        self.cur = join;
        // A page that is not there reads zeros, which are a child and a box:
        // no child of it is hit. (The last two boxes of a 128-byte node are in
        // its second half.)
        let there = match (at, second) {
            (NodeAt::Memory { mapped: first, .. }, NodeAt::Memory { mapped: last, .. }) => {
                let i1t = self.s.m.type_of(first);
                let mapped = self.s.m.phi(join, i1t);
                self.s
                    .m
                    .set_phi(mapped, vec![(last, wide_block), (first, half_block)]);
                let both = self.s.m.bin(join, Bin::And, first, mapped);
                Some([first, first, both, both])
            }
            _ => None,
        };
        let mut coords = Vec::with_capacity(24);
        for n in 0..24 {
            let phi = self.s.m.phi(join, f32t);
            self.s
                .m
                .set_phi(phi, vec![(floats[n], wide_block), (halves[n], half_block)]);
            coords.push(phi);
        }
        // The inverse direction held finite ([`bvh::boxes`]).
        let (most, least) = (
            self.s.m.f32(f32::MAX.to_bits()),
            self.s.m.f32((-f32::MAX).to_bits()),
        );
        let inverse = ray.inverse.map(|x| {
            let x = self.binary(35, x, least);
            self.binary(36, x, most)
        });
        let c = join;
        let (none, infinity, fzero) = (
            self.s.m.i32(bvh::NONE),
            self.s.m.f32(f32::INFINITY.to_bits()),
            self.s.m.f32(0),
        );
        let mut ids = [none; 4];
        let mut distances = [infinity; 4];
        for n in 0..4 {
            let bx = &coords[6 * n..6 * n + 6];
            let (mut near, mut far) = ([fzero; 3], [fzero; 3]);
            for a in 0..3 {
                let low = self.s.m.bin(c, Bin::Sub, bx[a], ray.origin[a]);
                let low = self.s.m.bin(c, Bin::Mul, low, inverse[a]);
                let high = self.s.m.bin(c, Bin::Sub, bx[3 + a], ray.origin[a]);
                let high = self.s.m.bin(c, Bin::Mul, high, inverse[a]);
                near[a] = self.binary(36, low, high);
                far[a] = self.binary(35, low, high);
            }
            let enter = self.binary(35, near[0], near[1]);
            let enter = self.binary(35, enter, near[2]);
            let leave = self.binary(36, far[0], far[1]);
            let leave = self.binary(36, leave, far[2]);
            let from = self.binary(35, enter, fzero);
            // Ordered compares: a NaN anywhere is a miss.
            let through = self.s.m.cmp(c, pred::OGE, leave, from);
            let before = self.s.m.cmp(c, pred::OLT, enter, ray.extent);
            let off = self.is_nan_f32(bx[0]);
            let on = self.s.m.bool(true);
            let on = self.s.m.bin(c, Bin::Xor, off, on);
            let hit = self.s.m.bin(c, Bin::And, through, before);
            let hit = self.s.m.bin(c, Bin::And, hit, on);
            let child = self.s.m.cmp(c, pred::NE, children[n], none);
            let hit = self.s.m.bin(c, Bin::And, hit, child);
            let hit = match there {
                Some(there) => self.s.m.bin(c, Bin::And, hit, there[n]),
                None => hit,
            };
            ids[n] = self.s.m.select(c, hit, children[n], none);
            distances[n] = self.s.m.select(c, hit, enter, infinity);
        }
        if sort {
            for (a, b) in [(0, 1), (2, 3), (0, 2), (1, 3), (1, 2)] {
                let swap = self.s.m.cmp(c, pred::OLT, distances[b], distances[a]);
                let (da, db) = (distances[a], distances[b]);
                distances[a] = self.s.m.select(c, swap, db, da);
                distances[b] = self.s.m.select(c, swap, da, db);
                let (ia, ib) = (ids[a], ids[b]);
                ids[a] = self.s.m.select(c, swap, ib, ia);
                ids[b] = self.s.m.select(c, swap, ia, ib);
            }
        }
        ids
    }

    /// The triangle test ([`bvh::triangle`] of [`bvh::triangle_vertices`]):
    /// four result dwords, made in the current block.
    fn bvh_triangle(&mut self, node: &[V], kind: V, ray: &Ray) -> [V; 4] {
        let c = self.cur;
        let k = |l: &mut Self, v: u32| l.s.m.i32(v);
        // The triangle's byte of the dword at byte 60: which of its
        // vertices barycentric I and J weigh.
        let id = node[15];
        let (k2, k3, k15) = (k(self, 2), k(self, 3), k(self, 15));
        let shift = self.s.m.bin(c, Bin::Shl, kind, k3);
        let id = self.s.m.bin(c, Bin::LShr, id, shift);
        let i = self.s.m.bin(c, Bin::And, id, k3);
        let j = self.s.m.bin(c, Bin::LShr, id, k2);
        let j = self.s.m.bin(c, Bin::And, j, k3);
        let first = self.s.m.bin(c, Bin::Sub, k3, i);
        let first = self.s.m.bin(c, Bin::Sub, first, j);
        let first = self.s.m.bin(c, Bin::And, first, k3);
        // The node's vertices the triangle is made of, four bits each.
        let (k0, k1) = (k(self, 0), k(self, 1));
        let maps: [V; 4] = std::array::from_fn(|n| k(self, bvh::vertex_map(n as u32)));
        let (is0, is1, is2) = (
            self.s.m.cmp(c, pred::EQ, kind, k0),
            self.s.m.cmp(c, pred::EQ, kind, k1),
            self.s.m.cmp(c, pred::EQ, kind, k2),
        );
        let map = self.s.m.select(c, is2, maps[2], maps[3]);
        let map = self.s.m.select(c, is1, maps[1], map);
        let map = self.s.m.select(c, is0, maps[0], map);
        let mut p = Vec::with_capacity(3);
        for n in [first, i, j] {
            let nibble = self.s.m.bin(c, Bin::Shl, n, k2);
            let vertex = self.s.m.bin(c, Bin::LShr, map, nibble);
            let vertex = self.s.m.bin(c, Bin::And, vertex, k15);
            // Vertex 0 to 4 ([`bvh::vertex_map`]): dwords 3 * vertex on.
            let mut words = [node[0], node[1], node[2]];
            for v in 1..5u32 {
                let kv = k(self, v);
                let is = self.s.m.cmp(c, pred::EQ, vertex, kv);
                for (a, w) in words.iter_mut().enumerate() {
                    *w = self.s.m.select(c, is, node[3 * v as usize + a], *w);
                }
            }
            // Relative to the ray's origin.
            let r: Vec<V> = (0..3)
                .map(|a| {
                    let f = self.as_float(words[a]);
                    self.s.m.bin(c, Bin::Sub, f, ray.origin[a])
                })
                .collect();
            p.push([r[0], r[1], r[2]]);
        }
        // The ray's largest axis z, and x and y after it in an order that
        // keeps the winding.
        let fzero = self.s.m.f32(0);
        let size = ray.direction.map(|d| self.unary(6, d));
        let xy = self.s.m.cmp(c, pred::OGE, size[0], size[1]);
        let xz = self.s.m.cmp(c, pred::OGE, size[0], size[2]);
        let yz = self.s.m.cmp(c, pred::OGE, size[1], size[2]);
        let z0 = self.s.m.bin(c, Bin::And, xy, xz);
        let on = self.s.m.bool(true);
        let not_xy = self.s.m.bin(c, Bin::Xor, xy, on);
        let z1 = self.s.m.bin(c, Bin::And, not_xy, yz);
        // Component (kz + n) % 3 of `q`.
        let pick = |l: &mut Self, q: [V; 3], n: usize| {
            let rest = l.s.m.select(c, z1, q[(1 + n) % 3], q[(2 + n) % 3]);
            l.s.m.select(c, z0, q[n % 3], rest)
        };
        let dz = pick(self, ray.direction, 0);
        let backwards = self.s.m.cmp(c, pred::OLT, dz, fzero);
        // (x, y, z) of `q`: the two after the largest axis, swapped for a
        // ray that runs backwards along it.
        let axes = |l: &mut Self, q: [V; 3]| {
            let (x, y) = (pick(l, q, 1), pick(l, q, 2));
            [
                l.s.m.select(c, backwards, y, x),
                l.s.m.select(c, backwards, x, y),
                pick(l, q, 0),
            ]
        };
        let d = axes(self, ray.direction);
        let sz = pick(self, ray.inverse, 0);
        let sx = self.s.m.bin(c, Bin::Mul, d[0], sz);
        let sy = self.s.m.bin(c, Bin::Mul, d[1], sz);
        let mut sheared = Vec::with_capacity(3);
        for r in p {
            let r = axes(self, r);
            let x = self.s.m.bin(c, Bin::Mul, sx, r[2]);
            let x = self.s.m.bin(c, Bin::Sub, r[0], x);
            let y = self.s.m.bin(c, Bin::Mul, sy, r[2]);
            let y = self.s.m.bin(c, Bin::Sub, r[1], y);
            let z = self.s.m.bin(c, Bin::Mul, sz, r[2]);
            sheared.push((x, y, z));
        }
        let [(ax, ay, az), (bx, by, bz), (cx, cy, cz)] = sheared[..] else {
            unreachable!()
        };
        // p * q - r * s.
        let cross = |l: &mut Self, p: V, q: V, r: V, s: V| {
            let a = l.s.m.bin(c, Bin::Mul, p, q);
            let b = l.s.m.bin(c, Bin::Mul, r, s);
            l.s.m.bin(c, Bin::Sub, a, b)
        };
        let u = cross(self, cx, by, cy, bx);
        let v = cross(self, ax, cy, ay, cx);
        let w = cross(self, bx, ay, by, ax);
        let any = |l: &mut Self, p: u8| {
            let a = l.s.m.cmp(c, p, u, fzero);
            let b = l.s.m.cmp(c, p, v, fzero);
            let d = l.s.m.cmp(c, p, w, fzero);
            let a = l.s.m.bin(c, Bin::Or, a, b);
            l.s.m.bin(c, Bin::Or, a, d)
        };
        let behind = any(self, pred::OLT);
        let before = any(self, pred::OGT);
        let outside = self.s.m.bin(c, Bin::And, behind, before);
        let inside = self.s.m.bin(c, Bin::Xor, outside, on);
        let det = self.s.m.bin(c, Bin::Add, v, w);
        let det = self.s.m.bin(c, Bin::Add, u, det);
        let t = self.s.m.bin(c, Bin::Mul, u, az);
        let t2 = self.s.m.bin(c, Bin::Mul, v, bz);
        let t = self.s.m.bin(c, Bin::Add, t, t2);
        let t2 = self.s.m.bin(c, Bin::Mul, w, cz);
        let t = self.s.m.bin(c, Bin::Add, t, t2);
        // The distance is not negative: the numerator has the
        // denominator's sign (or is 0). Ordered compares: a denominator
        // of 0 or a NaN is a miss.
        let front = self.s.m.cmp(c, pred::OGT, det, fzero);
        let front_ahead = self.s.m.cmp(c, pred::OGE, t, fzero);
        let front = self.s.m.bin(c, Bin::And, front, front_ahead);
        let back = self.s.m.cmp(c, pred::OLT, det, fzero);
        let back_ahead = self.s.m.cmp(c, pred::OLE, t, fzero);
        let back = self.s.m.bin(c, Bin::And, back, back_ahead);
        let ahead = self.s.m.bin(c, Bin::Or, front, back);
        let hit = self.s.m.bin(c, Bin::And, inside, ahead);
        let miss = bvh::MISS.map(|f| self.s.m.f32(f.to_bits()));
        let out = [t, det, v, w];
        std::array::from_fn(|n| {
            let f = self.s.m.select(c, hit, out[n], miss[n]);
            self.as_int(f)
        })
    }
}
