//! What the effect of a resolving spell or ability does not give (CR 113.11): a keyword that an
//! object can't have or gain as the effect is made is left out for that object, for as long as the
//! effect lasts; the rest of the effect applies to it.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Can't have or gain").

use super::super::{Exec, ExecError, live_existing};
use super::{CeRecord, EmitStore, LOCKED_WORDS_MAX};
use crate::trigger::keyword::{WardRead, ce_reaches_slot, strip_set};
use gx_prog::cant_have;
use gx_state::event::emit::leaving_out;
use gx_state::store::d06_layers::ChEntry;
use gx_view::ce::part::{Op, Program, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, Source, ViewId};

/// The slots a record takes: all of the set it is on, or those of one [`cant_have::code`].
pub(super) type Only<'a> = Option<(&'a [u8], u8)>;

/// The words `set` of a locked set, less the slots `only` does not take.
pub(super) fn keep(set: &mut [u16], only: Only<'_>) {
    let Some((codes, code)) = only else { return };
    for (i, w) in set.iter_mut().enumerate() {
        for b in 0..16 {
            if codes.get(16 * i + b).copied().unwrap_or(0) != code {
                *w &= !(1 << b);
            }
        }
    }
}

/// The code of the keywords that parts `part` on of `routine` give and an effect can bar.
fn gives(prog: &dyn Program, routine: u16, part: u8) -> u8 {
    (0..gx_view::ce::RECORD_PARTS)
        .map_while(|i| prog.part(routine, part.wrapping_add(i)))
        .filter(|p| p.op == Op::AddKeywords)
        .fold(0, |c, p| c | cant_have::code(p.arg))
}

/// The code of the keywords that the permanent in slot `si` (`e` its characteristics) can't have or
/// gain now (CR 113.11).
fn barred(rd: &WardRead<'_>, dead: &[u16], si: usize, e: &ChEntry) -> u8 {
    gx_view::ce::entries(rd.v)
        .filter(|x| x.layer == layer::L6 && x.record == gx_view::ce::NO_RECORD)
        .filter_map(|x| Some((x, gx_view::ce::entry_part(rd.prog, &x)?)))
        .filter(|(x, p)| {
            gx_view::ce::bars(p) && ce_reaches_slot(rd, x, p, si, e, dead, chars::keywords(e))
        })
        .fold(0, |c, (_, p)| c | cant_have::code(p.arg))
}

impl Exec<'_> {
    /// Stages `rec` on its one object or on set register `set`: one record, or one for each choice
    /// of keywords that some of its objects can't have (CR 113.11).
    pub(super) fn stage_less<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (rec, set): (CeRecord, usize),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let gives = gives(self.work.derive.prog, rec.routine, rec.part);
        // Engine point (CR 113.11, wrong): the effect waits for the ban to end.
        if gives == 0 || gx_state::mutant::on("barred-keyword-waits-for-the-end-of-the-ban") {
            return self.stage_record(g, rec, (set, None), pc);
        }
        self.stage_apart(g, d, (rec, set, gives), pc)
    }

    /// [`Self::stage_less`] for an effect that gives keywords, `gives`, an effect can bar.
    #[inline(never)]
    fn stage_apart<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (rec, set, gives): (CeRecord, usize, u8),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(crate::exec::error::derive_err(pc))?;
        let mut codes = [0u8; 32 * LOCKED_WORDS_MAX];
        let mut found = [false; 256];
        let one = (set == 0).then(|| live_existing(g, rec.scope)).flatten();
        if set == 0 && one.is_none() {
            return self.stage_record(g, rec, (0, None), pc);
        }
        self.codes(&*g, &*d, (gives, one), |si, code| {
            if let Some(c) = codes.get_mut(si) {
                *c = code;
            }
        });
        if set == 0 {
            let code = one.and_then(|si| codes.get(si)).copied().unwrap_or(0);
            return self.stage_record(g, leaving_out(rec, code), (0, None), pc);
        }
        for &c in codes.iter() {
            if let Some(f) = found.get_mut(usize::from(c)) {
                *f = true;
            }
        }
        for code in (0..=u8::MAX).filter(|&c| found.get(usize::from(c)) == Some(&true)) {
            self.stage_record(g, leaving_out(rec, code), (set, Some((&codes, code))), pc)?;
        }
        Ok(())
    }

    /// Calls `put` with each permanent (or `one` alone) that can't have one of the keywords of code `gives` now, and
    /// the code of those it can't have.
    fn codes<G: Source + ?Sized, D: Buffer + ?Sized>(
        &self,
        g: &G,
        d: &D,
        (gives, one): (u8, Option<usize>),
        mut put: impl FnMut(usize, u8),
    ) {
        let (prog, v) = (self.work.derive.prog, d.view());
        let some = |x: &gx_state::store::d06_layers::CeEntry| {
            x.layer == layer::L6
                && gx_view::ce::entry_part(prog, x).is_some_and(|p| gx_view::ce::bars(&p))
        };
        if !gx_view::ce::entries(&v).any(|x| some(&x)) {
            return;
        }
        let rd = WardRead::new(g.facts(), &v, prog);
        let (stripped, ns) = strip_set(&rd);
        let dead = stripped.get(..ns).unwrap_or(&[]);
        for si in one.map_or(0..rd.slots.len(), |si| si..si + 1) {
            let Some(e) = chars::get(&v, si) else {
                continue;
            };
            let code = barred(&rd, dead, si, &e) & gives;
            if code != 0 {
                put(si, code);
            }
        }
    }
}
