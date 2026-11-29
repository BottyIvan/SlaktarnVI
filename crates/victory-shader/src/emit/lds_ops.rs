//! LDS operations with a lowering of their own: `ds_append` and `ds_consume` (a counter
//! the wave moves by its running lanes) and the float minimum and maximum (a
//! compare-exchange loop); a child module so it shares the emitter's state.

#[allow(clippy::wildcard_imports)]
use super::*;

impl<'a> Lower<'a> {
    /// Whether `v` is register `reg` as the launch left it: the program's input
    /// value, or joins (through loops and branches) of only that.
    fn launch_value(&self, reg: Reg, v: Value) -> bool {
        let Some(&(_, input)) = self.x.p.inputs.iter().find(|&&(r, _)| r == reg) else {
            return false;
        };
        let phis: HashMap<Value, &[Value]> = self
            .x
            .p
            .blocks
            .iter()
            .flat_map(|b| &b.phis)
            .filter(|p| p.reg == reg)
            .map(|p| (p.value, &p.args[..]))
            .collect();
        let (mut seen, mut todo) = (HashSet::new(), vec![v]);
        while let Some(x) = todo.pop() {
            if x == input || !seen.insert(x) {
                continue;
            }
            match phis.get(&x) {
                Some(args) => todo.extend(args.iter().copied()),
                None => return false,
            }
        }
        true
    }

    /// `ds_append` (`add`) and `ds_consume`: the LDS dword at M0[15:0] plus
    /// `offset` goes up (down) by the number of lanes that run, and every one
    /// of them gets the value from before (AMD's ISA: "return the
    /// pre-operation value"). One host lane, the first that runs, does the
    /// atomic operation, and the wave sums its result to hand it to all; past
    /// the program's LDS the console reads 0 and drops the change.
    pub(super) fn lds_append(
        &mut self,
        inst: &Inst,
        add: bool,
        guard: Option<V>,
        offset: u32,
        dst_reg: Option<u8>,
    ) -> Result<(), Why> {
        use super::super::bitcode::Rmw;
        if self.s.lds_dwords == 0 {
            return Err("LDS the program does not allocate");
        }
        if !self.console_lanes || self.local || self.exchange.is_some() || self.halves.is_some() {
            return Err("an LDS append or consume across host waves");
        }
        self.cross_lane(false)?;
        let m0 = inst
            .read(Reg::S(crate::ir::M0))
            .ok_or("an LDS append's M0")?;
        // M0 as the launch left it (no write reaches the read): its low half is
        // 0 in a compute wave. 28 run-time programs append so, with offsets of
        // 0x0 to 0x7010 inside their LDS, the counter's whole address.
        let launch = self.launch_value(Reg::S(crate::ir::M0), m0);
        let c = self.cur;
        let i32t = self.s.t.i32;
        let base = if launch {
            self.s.m.i32(0)
        } else {
            let m0 = self.i32_of(m0)?;
            let low = self.s.m.i32(0xFFFF);
            self.s.m.bin(c, Bin::And, m0, low)
        };
        let off = self.s.m.i32(offset);
        let at = self.s.m.bin(c, Bin::Add, base, off);
        let two = self.s.m.i32(2);
        let index = self.s.m.bin(c, Bin::LShr, at, two);
        let n = self.s.m.i32(self.s.lds_title_dwords);
        let inb = self.s.m.cmp(c, pred::IULT, index, n);
        let zero = self.s.m.i32(0);
        let index = self.s.m.select(c, inb, index, zero);
        let runs = guard.unwrap_or_else(|| self.s.m.bool(true));
        let count = self
            .s
            .op(c, "waveAllOp", Attr::NoUnwind, i32t, 135, &[runs]);
        let before = self
            .s
            .op(c, "wavePrefixOp", Attr::NoUnwind, i32t, 136, &[runs]);
        let first = self.s.m.cmp(c, pred::EQ, before, zero);
        let lead = self.s.m.bin(c, Bin::And, runs, first);
        let lead = self.s.m.bin(c, Bin::And, lead, inb);
        let lds = self.s.lds();
        let p = self.s.m.element(c, lds, index);
        let at = self.begin_guarded(Some(lead));
        let old = self
            .s
            .m
            .atomic(self.cur, if add { Rmw::Add } else { Rmw::Sub }, p, count);
        let old = self.end_guarded(at, &[(old, zero)])[0];
        let c = self.cur;
        let (sum, unsigned) = (self.s.m.i8(0), self.s.m.i8(1));
        let r = self.s.op(
            c,
            "waveActiveOp.i32",
            Attr::NoUnwind,
            i32t,
            119,
            &[old, sum, unsigned],
        );
        if let Some(reg) = dst_reg {
            self.write(inst, Reg::V(reg), r, guard);
        }
        Ok(())
    }

    /// `ds_max_f32` (`max`) or `ds_min_f32` on the LDS dword at `p` with
    /// the float bits `data`; the old bits return.
    ///
    /// DXIL has no float atomics on group-shared memory, so this is a
    /// compare-exchange loop around [`Lower::lds_float_pick`], which gives
    /// what RDNA2 writes (measured on gfx1036, reported on the pull
    /// request): an sNaN, data first, then memory, is written quieted;
    /// otherwise a NaN loses to a number (two quiet NaNs give the data);
    /// numbers compare as floats with -0 below +0.
    // shortcut: f32 denormals compare as kept; with the console's MODE
    // flushing them they would order as ±0 first (MODE is not modelled).
    pub(super) fn lds_float_min_max(&mut self, p: V, data: V, max: bool) -> V {
        let pre = self.cur;
        let init = self.s.m.load(pre, p);
        let (lp, exit) = (self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(pre, Term::Br(lp));
        let i32t = self.s.t.i32;
        let old = self.s.m.phi(lp, i32t);
        self.cur = lp;
        let new = self.lds_float_pick(old, data, max);
        let prev = self.s.m.cmpxchg(lp, p, old, new);
        let done = self.s.m.cmp(lp, pred::EQ, prev, old);
        self.s.m.set_phi(old, vec![(init, pre), (prev, lp)]);
        self.s.m.terminate(lp, Term::CondBr(done, exit, lp));
        self.cur = exit;
        old
    }

    /// What `ds_max_f32` (`max`) or `ds_min_f32` writes over the dword
    /// `mem` with `data` (float bits; see [`Lower::lds_float_min_max`]).
    fn lds_float_pick(&mut self, mem: V, data: V, max: bool) -> V {
        let c = self.cur;
        let k = |l: &mut Self, v: u32| l.s.m.i32(v);
        let (abs_mask, inf, quiet, zero) = (
            k(self, 0x7FFF_FFFF),
            k(self, 0x7F80_0000),
            k(self, 0x40_0000),
            k(self, 0),
        );
        let nan = |l: &mut Self, x: V| {
            let m = l.s.m.bin(c, Bin::And, x, abs_mask);
            l.s.m.cmp(c, pred::IUGT, m, inf)
        };
        let snan = |l: &mut Self, x: V| {
            let n = nan(l, x);
            let q = l.s.m.bin(c, Bin::And, x, quiet);
            let sig = l.s.m.cmp(c, pred::EQ, q, zero);
            l.s.m.bin(c, Bin::And, n, sig)
        };
        // A total order of the numbers as signed integers, -0 below +0:
        // negative floats' magnitude bits reversed.
        let key = |l: &mut Self, x: V| {
            let k31 = l.s.m.i32(31);
            let sign = l.s.m.bin(c, Bin::AShr, x, k31);
            let flip = l.s.m.bin(c, Bin::And, sign, abs_mask);
            l.s.m.bin(c, Bin::Xor, x, flip)
        };
        let (dk, mk) = (key(self, data), key(self, mem));
        let take = self
            .s
            .m
            .cmp(c, if max { pred::SGT } else { pred::SLT }, dk, mk);
        let r = self.s.m.select(c, take, data, mem);
        let (dn, mn) = (nan(self, data), nan(self, mem));
        // One NaN: the number; two quiet NaNs: the data.
        let r = self.s.m.select(c, mn, data, r);
        let both = self.s.m.bin(c, Bin::And, dn, mn);
        let only_data = {
            let t = self.s.m.bool(true);
            let not_both = self.s.m.bin(c, Bin::Xor, both, t);
            self.s.m.bin(c, Bin::And, dn, not_both)
        };
        let r = self.s.m.select(c, only_data, mem, r);
        // Signalling NaNs win, quieted: the data's first.
        let qm = self.s.m.bin(c, Bin::Or, mem, quiet);
        let sm = snan(self, mem);
        let r = self.s.m.select(c, sm, qm, r);
        let qd = self.s.m.bin(c, Bin::Or, data, quiet);
        let sd = snan(self, data);
        self.s.m.select(c, sd, qd, r)
    }
}
