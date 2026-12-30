//! `ADD_EFFECT` when every locked set is held (CR 611.2c; 06 "Records").
//!
//! The pool holds 16 sets, one for each record that fixed its members. One
//! turn can resolve a "+P/+T until end of turn" ability more often than that,
//! each time over another set (a creature entered in between): a finite,
//! legal turn that would run out. Two fallbacks free a set:
//!
//! - a set that has emptied affects nothing any more: its record ends;
//! - records that only add to P/T and end together are a sum. A member of `n`
//!   of them gets `n` times the amount, and `n` is written in binary: one set
//!   for each digit `j`, holding the members whose count has that digit, with
//!   `2^j` times the amount in its record's `regs`
//!   ([`BUILTIN_MOD_PT_ROUTINE`]). 16 records become at most 5.
//!
//! Additions in layer 7c commute (CR 613.4c), so every P/T is as it was. A
//! third fallback serves every other effect: a set of one member is that
//! object, so its record is written again scoped to the object (a set no
//! longer), with its timestamp kept ([`CE_ADD_KEEP_TS`]); an object scope
//! ends with the object as a set does (CR 400.7, 611.2c), so what the record
//! does is unchanged. All run only where the op would otherwise stall: a game
//! that never fills the pool plays the same.

use gx_state::event::emit::{CE_ADD_KEEP_TS, RECORD_WORDS, ce_flag, ce_scope, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_view::ce::BUILTIN_MOD_PT_ROUTINE;
use gx_view::ce::part::{Op, Program, layer};

use super::super::{Exec, ExecError};
use super::{LOCKED_WORDS_MAX as WORDS, free};

/// Most records one fold sums: one for each locked set.
const SETS: usize = ce_scope::SETS as usize;

/// Binary digits of a member's count: up to 255 times the amount.
const DIGITS: usize = 8;

/// The P/T a record adds to each member of its locked set, when that is all
/// it does: one layer-7c part with fixed amounts (CR 611.2d, 613.4c). The set
/// alone says whom it affects, so the part's filter is not read.
pub(super) fn addition(prog: &dyn Program, r: &CeRecord) -> Option<(i16, i16)> {
    let p = gx_view::ce::part_of(prog, r.routine, r.part)?;
    let alone = gx_view::ce::part_of(prog, r.routine, r.part.checked_add(1)?).is_none();
    let plain = p.op == Op::ModPt
        && p.layer == layer::L7C
        && (p.arg, p.ext, p.cda) == (0, 0, false)
        && r.flags() == ce_flag::LOCKED;
    let by = if p.from_regs {
        (r.regs[0], r.regs[1])
    } else {
        (p.p, p.t)
    };
    (alone && plain && by != (0, 0)).then_some(by)
}

/// How many times `unit` the amount `by` is: 1 to 255.
fn times(by: (i16, i16), unit: (i16, i16)) -> Option<u8> {
    let (b, u) = if unit.0 != 0 {
        (by.0, unit.0)
    } else {
        (by.1, unit.1)
    };
    let n = u8::try_from(b.checked_div(u)?).ok().filter(|&n| n != 0)?;
    (scaled(unit, n) == Some(by)).then_some(n)
}

/// `unit` times `n`, when it fits a record's registers.
fn scaled(unit: (i16, i16), n: u8) -> Option<(i16, i16)> {
    let n = i16::from(n);
    Some((unit.0.checked_mul(n)?, unit.1.checked_mul(n)?))
}

/// The records of one sum and what they add up to.
struct Sum {
    /// The records: their index and their locked set.
    from: [(u16, u8); SETS],
    n: usize,
    /// The amount the counts multiply.
    unit: (i16, i16),
    /// Digit `j` of each slot's count.
    digits: [[u32; WORDS]; DIGITS],
}

impl Sum {
    /// Adds `2^j` to the count of each member of `set`; `false` past 255.
    fn add(&mut self, set: &[u32], j: usize) -> bool {
        (set.iter().enumerate()).all(|(w, &m)| {
            let mut carry = m;
            for d in self.digits.iter_mut().skip(j) {
                let Some(x) = d.get_mut(w) else {
                    return carry == 0;
                };
                (*x, carry) = (*x ^ carry, *x & carry);
            }
            carry == 0
        })
    }

    /// The digits some member has.
    fn used(&self) -> impl Iterator<Item = (usize, &[u32; WORDS])> {
        (self.digits.iter().enumerate()).filter(|(_, d)| d.iter().any(|&w| w != 0))
    }
}

impl Exec<'_> {
    /// Frees a locked set while every one is held, or stalls. `sets` are the
    /// ones the open batch's staged rows claim.
    #[cold]
    #[inline(never)]
    pub(super) fn free_a_set<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        sets: u32,
        pc: u16,
    ) -> Result<usize, ExecError> {
        if let Some(s) = self.reclaim_empty_set(g, sets, pc)? {
            return Ok(s);
        }
        let before = self.staged;
        match self.sum_sets(g, pc) {
            // Nothing staged: no sum to write, the next fallback is free to try.
            Err(e @ ExecError::Staging(_)) if self.staged == before => {
                self.single_to_object(g, pc).map_err(|_| e)
            }
            r => r,
        }
    }

    /// Writes the lowest record whose locked set holds one live member again,
    /// scoped to that object and with its timestamp kept: a `CeEnd` and a
    /// `CeAdd` into the same record. Returns the set the end freed. Stalls
    /// when there is none, and inside an open batch that has staged rows.
    fn single_to_object<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        pc: u16,
    ) -> Result<usize, ExecError> {
        let stall = ExecError::Staging(pc);
        if self.staged != 0 {
            return Err(stall);
        }
        let (k, set, rec) = {
            let r = g.regions();
            let words = r.locked.len() / SETS;
            (0..r.ce.len())
                .filter(|&k| !free(r.ce_free, k))
                .find_map(|k| {
                    let rec = r.ce.get(k)?;
                    let s = ce_scope::set(rec.scope)?;
                    (rec.flags() == ce_flag::LOCKED).then_some(())?;
                    let held = r.locked.get(s * words..(s + 1) * words)?;
                    let mut ones = held.iter().enumerate().flat_map(|(w, &m)| {
                        (0..32)
                            .filter(move |b| m >> b & 1 != 0)
                            .map(move |b| w * 32 + b)
                    });
                    let (slot, rest) = (ones.next()?, ones.next());
                    let live = r
                        .slots
                        .get(slot)
                        .filter(|x| x.zone != gx_state::zone::NONE)?;
                    let obj = ObjRef {
                        slot: u16::try_from(slot).ok()?,
                        incarnation: live.incarnation,
                    }
                    .to_u32();
                    // A value a set scope names is no object (incarnation 0).
                    (rest.is_none() && obj >= ce_scope::SET + ce_scope::SETS).then_some((
                        k,
                        s,
                        CeRecord { scope: obj, ..*rec },
                    ))
                })
                .ok_or(stall)?
        };
        // Mutant: the record forgets its member, and the effect is lost.
        if gx_state::mutant::on("locked-single-member-forgotten") {
            self.stage(Event::new(K::CeEnd, 0).with_c(k as u32), pc)?;
            return Ok(set);
        }
        let at = self.payload;
        let dst = self
            .work
            .payload
            .get_mut(at..at + RECORD_WORDS)
            .ok_or(stall)?;
        if !record_to_words(&rec, dst) {
            return Err(stall);
        }
        self.stage(Event::new(K::CeEnd, 0).with_c(k as u32), pc)?;
        let add = Event::new(K::CeAdd, 0)
            .with_a(at as u32)
            .with_c(k as u32)
            .with_flags(CE_ADD_KEEP_TS);
        self.stage(add, pc)?;
        self.payload += RECORD_WORDS;
        Ok(set)
    }

    /// Ends the lowest record whose locked set is empty now (its members only
    /// ever leave, CR 611.2c, so it affects nothing for the rest of its
    /// duration): a staged `CeEnd` frees the record and its set before the
    /// `CeAdd` that reuses it. Returns that set.
    fn reclaim_empty_set<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        sets: u32,
        pc: u16,
    ) -> Result<Option<usize>, ExecError> {
        let prog = self.work.derive.prog;
        let r = g.regions();
        let words = r.locked.len() / SETS;
        let ending = |k: usize| {
            self.work
                .staged
                .iter()
                .take(self.staged)
                .any(|ev| ev.event_kind() == Some(K::CeEnd) && ev.c() as usize == k)
        };
        let empty = (0..r.ce.len())
            .filter(|&k| !free(r.ce_free, k) && !ending(k))
            .find_map(|k| {
                let rec = r.ce.get(k)?;
                let s = ce_scope::set(rec.scope)?;
                // CR 508.1c: "only these can attack" of none says something still.
                if crate::control::combat::only_these(prog, rec) {
                    return None;
                }
                let held = r.locked.get(s * words..(s + 1) * words)?;
                (sets & 1 << s == 0 && held.iter().all(|&w| w == 0)).then_some((k, s))
            });
        let Some((k, s)) = empty else {
            return Ok(None);
        };
        self.stage(Event::new(K::CeEnd, 0).with_c(k as u32), pc)?;
        Ok(Some(s))
    }

    /// Writes one group of records that only add to P/T as its sum: a `CeEnd`
    /// for each, then a `CeAdd` for each binary digit, into records and sets
    /// the ends freed. Returns a freed set. Stalls when no group gets
    /// smaller, and inside an open batch that has staged rows (a staged move
    /// may still take a member out of a set).
    fn sum_sets<G: EmitStore + ?Sized>(&mut self, g: &mut G, pc: u16) -> Result<usize, ExecError> {
        let stall = ExecError::Staging(pc);
        if self.staged != 0 {
            return Err(stall);
        }
        let prog = self.work.derive.prog;
        let (first, sum) = {
            let r = g.regions();
            (0..r.ce.len())
                .filter(|&k| !free(r.ce_free, k))
                .filter_map(|k| r.ce.get(k))
                .find_map(|f| Some((*f, sum_of(prog, f, r.ce, r.ce_free, r.locked)?)))
                .ok_or(stall)?
        };
        let words = g.regions().locked.len() / SETS;
        for &(k, _) in sum.from.iter().take(sum.n) {
            self.stage(Event::new(K::CeEnd, 0).with_c(u32::from(k)), pc)?;
        }
        let mut left = sum.from.iter().take(sum.n);
        for (j, members) in sum.used() {
            let &(k, s) = left.next().ok_or(stall)?;
            // Mutant: every digit of a count weighs one.
            let one = gx_state::mutant::on("locked-set-sum-unweighted");
            let (p, t) = scaled(sum.unit, if one { 1 } else { 1 << j }).ok_or(stall)?;
            let rec = CeRecord {
                scope: ce_scope::SET + u32::from(s),
                routine: BUILTIN_MOD_PT_ROUTINE,
                part: 0,
                regs: [p, t, 0],
                ..first
            };
            let (at, n) = (self.payload, RECORD_WORDS + 2 * words);
            let dst = self.work.payload.get_mut(at..at + n).ok_or(stall)?;
            let (head, set) = dst.split_at_mut(RECORD_WORDS);
            if !record_to_words(&rec, head) {
                return Err(stall);
            }
            for (pair, &w) in set.as_chunks_mut::<2>().0.iter_mut().zip(members) {
                *pair = [w as u16, (w >> 16) as u16];
            }
            let ev = Event::new(K::CeAdd, 0)
                .with_a(at as u32)
                .with_c(u32::from(k));
            self.stage(ev, pc)?;
            self.payload += n;
        }
        left.next().map(|&(_, s)| usize::from(s)).ok_or(stall)
    }
}

/// The sum of every live record that adds a multiple of what `first` adds and
/// ends when it does, under the same controller; `None` when it would not
/// take fewer sets than they hold.
fn sum_of(
    prog: &dyn Program,
    first: &CeRecord,
    ce: &[CeRecord],
    ce_free: &[u32],
    locked: &[u32],
) -> Option<Sum> {
    let unit = addition(prog, first)?;
    let words = locked.len() / SETS;
    let mut sum = Sum {
        from: [(0, 0); SETS],
        n: 0,
        unit,
        digits: [[0; WORDS]; DIGITS],
    };
    for (k, r) in ce.iter().enumerate().filter(|&(k, _)| !free(ce_free, k)) {
        let (Some(s), Some(by)) = (ce_scope::set(r.scope), addition(prog, r)) else {
            continue;
        };
        let ends = |r: &CeRecord| (r.dur_kind, r.until, r.controller());
        let (Some(n), true) = (times(by, unit), ends(r) == ends(first)) else {
            continue;
        };
        let set = locked.get(s * words..(s + 1) * words)?;
        let fits = (0..DIGITS).all(|j| n >> j & 1 == 0 || sum.add(set, j));
        if !fits {
            return None;
        }
        *sum.from.get_mut(sum.n)? = (k as u16, s as u8);
        sum.n += 1;
    }
    let digits = sum.used().count();
    let amounts = sum.used().all(|(j, _)| scaled(unit, 1 << j).is_some());
    (digits < sum.n && amounts).then_some(sum)
}
