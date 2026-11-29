//! Lane masks read as numbers: the console's number of a mask, made where the
//! mask is written (a ballot of its lanes), of constants, or of mask operations
//! on numbers; a child module so it shares the emitter's state.

#[allow(clippy::wildcard_imports)]
use super::*;

impl<'a> Lower<'a> {
    /// A dword of a lane mask made of constants alone (`s_bfm_b64`, `s_bitreplicate_b64_b32`,
    /// `s_brev_b32`, `s_movk_i32`, a move of a constant): what the console holds there.
    fn constant_mask_dword(&self, v: Value) -> Option<u32> {
        let b = *self.def_block.get(&v)?;
        let inst = self.x.p.blocks[b].insts.iter().find(|i| i.writes.iter().any(|w| w.1 == v))?;
        let Fields::Sop {
            dst: Some(Operand::Scalar { code, .. }),
            src,
            imm,
        } = &inst.fields
        else {
            return None;
        };
        let k = inst.writes.iter().find_map(|&(r, w)| match r {
            Reg::S(s) if w == v && s >= *code => Some(u32::from(s - code)),
            _ => None,
        })?;
        let one = |o: Option<&Operand>| match *o? {
            Operand::Const(c) => crate::resource::inline(c),
            Operand::Literal(x) => Some(x),
            _ => None,
        };
        let x = match inst.name() {
            "s_bfm_b32" | "s_bfm_b64" | "s_bitreplicate_b64_b32" => super::super::wave::wide_constant(inst)?,
            // (a literal's high dword: how a 64-bit move extends it is left alone)
            "s_mov_b64" if k == 1 && matches!(src.first(), Some(Operand::Literal(_))) => return None,
            "s_mov_b32" | "s_mov_b64" => super::super::wave::constant(inst)?,
            "s_brev_b32" => u64::from(one(src.first())?.reverse_bits()),
            "s_not_b32" => u64::from(!one(src.first())?),
            "s_movk_i32" => u64::from(imm.map(|i| i as i16 as i32 as u32)?),
            _ => return None,
        };
        (k < 2).then_some((x >> (32 * k)) as u32)
    }

    /// The number a 32-bit scalar bit operation (`s_and_b32`, `s_or_b32`,
    /// ...) that structurisation took for a lane mask computes, where its
    /// operands are numbers: constants, root constants, values lowered as
    /// numbers (a join of a mask and data, `phis`), or such operations
    /// again. Computed in the current block, which their definitions
    /// dominate. Only with console lanes, where a mask joined as data is the
    /// console's number. None where an operand is a lane mask.
    pub(super) fn mask_op_on_numbers(&mut self, v: Value, depth: u32) -> Option<V> {
        // (once a mask and block: masks share their operands, and each path through them
        // would be made again)
        let key = (v, self.cur);
        if let Some(&made) = self.mask_numbers.get(&key) {
            return made;
        }
        let made = self.mask_op_on_numbers_made(v, depth);
        if made.is_some() || depth == 0 {
            self.mask_numbers.insert(key, made);
        }
        made
    }

    fn mask_op_on_numbers_made(&mut self, v: Value, depth: u32) -> Option<V> {
        if let Some(&Val::I32(x)) = self.vals.get(&v) {
            // (A join read so is lowered as the number its paths bring.)
            if self.phi_at.contains_key(&v) {
                self.read_phis.insert(v);
            }
            return Some(x);
        }
        if self.mask_data != MaskData::Console || depth > 16 {
            return None;
        }
        if self.params.contains_key(&v) {
            return match self.get(v) {
                Ok(Val::I32(x)) => Some(x),
                _ => None,
            };
        }
        // A lane mask whose lanes all run where it is made (a compare's, EXEC): its ballot
        // there is the console's number, as the instruction wrote it.
        if self.x.st.active.contains(&v) && self.x.st.masks.contains_key(&v) {
            return self.mask_dword(v).ok();
        }
        let x = self.x;
        let b = *self.def_block.get(&v)?;
        let inst: &Inst = x.p.blocks[b]
            .insts
            .iter()
            .find(|i| i.writes.iter().any(|w| w.1 == v && matches!(w.0, Reg::S(_))))?;
        let Fields::Sop { dst, src, .. } = &inst.fields else {
            return None;
        };
        let name = inst.name().strip_prefix("s_")?;
        // A 64-bit operation works on each dword alone: `v` is dword `k` of its pair
        // (in a 32-lane program, a pair of two masks, or a mask and a number).
        let (op, k) = match (name.strip_suffix("_b32"), name.strip_suffix("_b64")) {
            (Some(op), _) => (op, 0u8),
            (None, Some(op)) => {
                let &Some(Operand::Scalar { code: d, .. }) = dst else {
                    return None;
                };
                let k = inst.writes.iter().find_map(|&(r, w)| match r {
                    Reg::S(s) if w == v => s.checked_sub(d),
                    _ => None,
                })?;
                if k > 1 {
                    return None;
                }
                (op, k)
            }
            _ => return None,
        };
        if !matches!(op, "and" | "or" | "xor" | "andn2" | "orn2" | "nand" | "nor" | "xnor" | "not" | "mov") {
            return None;
        }
        let mut xs = Vec::with_capacity(2);
        for o in src {
            let n = match *o {
                Operand::Scalar { code, .. } if code != NULL => {
                    let r = inst.read(Reg::S(code + k))?;
                    self.mask_op_on_numbers(r, depth + 1)?
                }
                Operand::Scalar { .. } => self.s.m.i32(0),
                Operand::Literal(x) if k == 0 => self.s.m.i32(x),
                // An integer inline constant is a 64-bit integer: its high dword the sign.
                // (Float constants are doubles there, and how a literal extends is left
                // alone: neither is taken for a high dword.)
                Operand::Const(c @ 128..=208) => {
                    let x = crate::resource::inline(c)?;
                    self.s.m.i32(if k == 0 { x } else if (x as i32) < 0 { u32::MAX } else { 0 })
                }
                Operand::Const(c) if k == 0 => self.s.m.i32(crate::resource::inline(c)?),
                _ => return None,
            };
            xs.push(n);
        }
        let c = self.cur;
        let ones = self.s.m.i32(u32::MAX);
        let not = |l: &mut Self, a: V| l.s.m.bin(c, Bin::Xor, a, ones);
        let r = match (op, &xs[..]) {
            ("mov", &[a]) => a,
            ("not", &[a]) => not(self, a),
            ("and", &[a, b]) => self.s.m.bin(c, Bin::And, a, b),
            ("or", &[a, b]) => self.s.m.bin(c, Bin::Or, a, b),
            ("xor", &[a, b]) => self.s.m.bin(c, Bin::Xor, a, b),
            ("andn2", &[a, b]) => {
                let nb = not(self, b);
                self.s.m.bin(c, Bin::And, a, nb)
            }
            ("orn2", &[a, b]) => {
                let nb = not(self, b);
                self.s.m.bin(c, Bin::Or, a, nb)
            }
            ("nand", &[a, b]) => {
                let t = self.s.m.bin(c, Bin::And, a, b);
                not(self, t)
            }
            ("nor", &[a, b]) => {
                let t = self.s.m.bin(c, Bin::Or, a, b);
                not(self, t)
            }
            ("xnor", &[a, b]) => {
                let t = self.s.m.bin(c, Bin::Xor, a, b);
                not(self, t)
            }
            _ => return None,
        };
        Some(r)
    }

    /// A dword of a lane mask as a number: the ballot of the lanes' bits,
    /// taken in the block that writes the mask (see [`MaskData`]).
    pub(super) fn mask_dword(&mut self, v: Value) -> Result<V, Why> {
        // A mask of constants alone: the console's number, whatever lanes run here.
        if let Some(k) = self.constant_mask_dword(v) {
            return Ok(self.s.m.i32(k));
        }
        // A mask operation on numbers (`sop`): its number is known.
        let (lo, high) = match self.x.st.highs.get(&v) {
            Some(&lo) => (lo, true),
            None => (v, false),
        };
        let &m = self.x.st.masks.get(&lo).ok_or(LANE_MASK)?;
        // A mask that holds lanes outside EXEC where it is written (the complement of one,
        // say) is the ballot of the lanes that are there: all of them, where two exchanging
        // host waves know every lane runs that block.
        let made = self.def_block.get(&lo).copied();
        let whole = self.exchange.is_some() && !self.local && made.is_none_or(|b| self.all_lanes(b));
        if !self.x.st.active.contains(&lo) && !whole {
            // Bits taken out of a register that joins a lane mask and data,
            // lowered as the number it is (the ray tracer's SGPRs, reused
            // between saved masks and constant-buffer fields): on numbers
            // the mask operations give the console's number.
            if !high
                && MASK_OPS_ON_NUMBERS.get()
                && let Some(x) = self.mask_op_on_numbers(lo, 0)
            {
                return Ok(x);
            }
            if self.exchange.is_some() && !self.local {
                need(made.unwrap_or(0));
            }
            return Err(MASK_ELSEWHERE);
        }
        let (x, y) = match self.ballots.get(&lo) {
            Some(&xy) => xy,
            None => {
                let at = match self.def_block.get(&lo) {
                    // Program inputs (EXEC on entry).
                    None => self.s.entry,
                    Some(&b) if b == self.cur_ir => self.cur,
                    Some(&b) => self.tail[b].ok_or("a lane mask written after its use")?,
                };
                if !self.balloting.insert(lo) {
                    return Err("a lane mask whose lanes depend on its own value");
                }
                let bit = self.boolean(m, at);
                self.balloting.remove(&lo);
                let bit = self.launched(at, bit?, lo);
                let i32t = self.s.t.i32;
                let four = self.s.m.named_struct("dx.types.fouri32", vec![i32t; 4]);
                let r = self
                    .s
                    .op(at, "waveActiveBallot", Attr::NoUnwind, four, 116, &[bit]);
                self.s.flags |= flags::WAVE_OPS;
                let mut xy = (self.s.m.extract(at, r, 0), self.s.m.extract(at, r, 1));
                if self.exchange.is_some() {
                    // a host wave's ballot is its half's 32 bits: the halves exchange them
                    let b = self.def_block.get(&lo).copied();
                    if self.local {
                        if !self.local_ok && !self.local_any {
                            return Err("a lane mask read as data in a half-wave");
                        }
                    } else if !self.exchange.as_ref().is_some_and(|e| e.1) && !b.is_none_or(|b| self.all_lanes(b)) {
                        // (a group of 32 or fewer has no other half to exchange with)
                        need(b.unwrap_or(0));
                        return Err("a lane mask exchanged where not every lane runs");
                    }
                    xy = self.exchange_halves(at, xy.0);
                }
                self.ballots.insert(lo, xy);
                xy
            }
        };
        Ok(if high { y } else { x })
    }
}
