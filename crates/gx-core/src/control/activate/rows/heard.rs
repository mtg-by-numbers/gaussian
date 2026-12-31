//! `gx-core::control::activate::rows::heard`: the mana that a triggered mana ability adds when a source
//! is tapped for mana, as part of what the source's row adds (CR 106.12a, 605.1b, 605.4a).
//!
//! Such an ability resolves at once, so its mana is there with that of the ability that it hears.
//! Whether one hears a tap is asked where the rules code asks it ([`hears`]). What it adds is told
//! where its routine adds fixed mana, or units of a chosen type. The row stays open beside any other
//! routine, beside one that adds mana to another player's pool, and where a step of this payment
//! could change what the ability asks of the tapped permanent. Where its source can leave, that step is
//! open, and every source has rows: what a tap adds hangs on whether it comes before that.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode};
use gx_prog::spell::{Ability, Spell, this};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self, Forgets};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Buffer, Program};

use super::super::costs::removes_self;
use super::super::mana_trigger::{MAX_FOR_MANA, hears};
use super::super::potential::each;
use super::super::potential::manatrig::{ForMana, in_play_rows, unit_word};
use super::super::{Ctx, GameStore, SLOT_WORDS, StepError};
use super::closed::Can;
use super::one_type;
use crate::mana;
use crate::payment::table::{Yield, how};

/// The triggered mana abilities there are, whoever controls them.
#[derive(Clone, Copy)]
pub(super) struct Triggers {
    rows: [ForMana; MAX_FOR_MANA],
    n: usize,
    /// One of them hears a sacrifice.
    sac: bool,
    /// A step of this payment could change what one of them hears, or there may be more of them.
    loose: bool,
}

impl Triggers {
    /// Reads them; `can` is what the mana abilities of the payer could change.
    pub(super) fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        can: &Can,
    ) -> Result<Self, StepError> {
        let (rows, n) = in_play_rows(cx)?;
        let prog = cx.env.derive.prog;
        let loose = |r: &ForMana| {
            prog.trigger_by_routine(r.entry.ability)
                .is_none_or(|t| t.filter.moved_by(can.does) || counts(t.effect, can))
        };
        let there = rows.get(..n).unwrap_or(&[]);
        Ok(Self {
            sac: there.iter().any(|r| r.sac),
            loose: n == MAX_FOR_MANA || there.iter().any(loose),
            rows,
            n,
        })
    }

    /// Whether there is none.
    pub(super) const fn none(&self) -> bool {
        self.n == 0
    }

    /// Whether the object in `slot` has one of them.
    pub(super) fn hears(&self, slot: u16) -> bool {
        self.any(|s| s == slot)
    }

    /// Whether the source of one of them is in `gone`.
    pub(super) fn leaves(&self, gone: &[u32; SLOT_WORDS]) -> bool {
        self.any(|s| {
            gone.get(usize::from(s) / 32)
                .is_some_and(|w| w >> (s % 32) & 1 != 0)
        })
    }

    /// Whether the slot of the source of one of them passes `is`.
    fn any(&self, is: impl Fn(u16) -> bool) -> bool {
        let mut rows = self.rows.iter().take(self.n);
        rows.any(|r| is(ObjRef::from_u32(r.entry.source).slot))
            && !trial::forgets(Forgets::HearerLeaves)
    }

    /// What the object in `slot` adds for `seat` when it is used for `ab`, which adds `y` itself;
    /// `None` where that is not told.
    pub(super) fn with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: (u8, u16),
        ab: &Ability<'_>,
        y: Yield,
    ) -> Option<Yield> {
        if self.n == 0 || trial::forgets(Forgets::Heard) {
            return Some(y);
        }
        // What is given up is chosen later, and may be heard.
        if self.sac && ab.costs.iter().any(|l| l.part().gives()) {
            return None;
        }
        let made = made(&y);
        if !ab.tap || made.0 | made.1 == 0 {
            return Some(y);
        }
        if self.loose {
            return None;
        }
        self.tapped(cx, at, ab, (y, made))
    }

    /// The same for one with `{T}` in its cost, which makes `fixed` types of mana and one of `chosen`.
    fn tapped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot): (u8, u16),
        ab: &Ability<'_>,
        (y, (fixed, chosen)): (Yield, (u8, u8)),
    ) -> Option<Yield> {
        let prog = cx.env.derive.prog;
        let incarnation = cx.g.regions().slots.get(usize::from(slot))?.incarnation;
        let tapped = (seat, ObjRef { slot, incarnation }, removes_self(ab));
        let mut sum = y;
        for r in self.rows.iter().take(self.n).filter(|r| !r.sac) {
            let any = r.ty == this::MANA_ANY;
            let of = if any { fixed | chosen } else { 1 << r.ty };
            if of & (fixed | chosen) == 0 {
                continue;
            }
            let (g, d) = (&mut *cx.g, &*cx.d);
            let Some((_, whose, _)) = hears(g, d, prog, &r.entry, tapped, of) else {
                continue;
            };
            let t = prog.trigger_by_routine(r.entry.ability)?;
            // CR 106.12a: who tapped it gets the mana, or who has the ability.
            if t.this & this::FOR_MANA_TAPPER == 0 && whose != seat {
                return None;
            }
            // One that hears a single type of a choice adds its mana with that type only.
            if !any && fixed & of == 0 {
                return None;
            }
            sum = more((prog, d), r, (sum, (fixed, chosen)))?;
        }
        Some(sum)
    }
}

/// The types of mana that `y` has in any case, and those of which it has one or some.
fn made(y: &Yield) -> (u8, u8) {
    let of = |w: u32| {
        if unit::count(w) == 0 {
            0
        } else {
            mana::type_mask(unit::key_of(w))
        }
    };
    let words = y.words.iter().fold(0, |a, &w| a | of(w));
    match y.types() {
        _ if y.n == 0 => (words, 0),
        t if t.is_power_of_two() => (words | t, 0),
        t => (words, t & !words),
    }
}

/// `y` and one unit of `key` of a type that the tap made: any of `fixed`, or the one of `chosen` that was picked
/// (CR 106.12a); `None` where that is not told.
fn of_tap(y: Yield, key: u16, (fixed, chosen): (u8, u8)) -> Option<Yield> {
    if chosen == 0 {
        return join(y, (key, fixed, 1));
    }
    let one = y.n == 1 && y.mask & how::BITS == how::EACH || y.mask & how::BITS == how::SAME;
    let alike = one && fixed == 0 && y.key == key && y.types() == chosen;
    let n = y.n.checked_add(1).filter(|_| alike)?;
    Some(Yield {
        mask: chosen | how::SAME,
        n,
        ..y
    })
}

/// `y` and what the routine of `r` adds to a tap that made the types `made` ([`made`]; CR 605.4a); `None` where that
/// is not told or finds no room.
fn more<D: Buffer + ?Sized>(
    (prog, d): (&dyn Program, &D),
    r: &ForMana,
    (y, made): (Yield, (u8, u8)),
) -> Option<Yield> {
    // CR 106.3: the mana of a triggered ability comes from that ability's source.
    let from = mana::spent::answers_of(prog, d, ObjRef::from_u32(r.entry.source).slot);
    let own = |y, (key, mask, n): (u16, u8, u8)| {
        let w = mana::spent::of_source(prog, key.into(), from)?;
        join(y, (unit::key_of(w), mask, n))
    };
    // One that hears a type adds a unit of it: no other routine is compiled for it.
    if r.ty != this::MANA_ANY {
        return own(y, units(mana::with_snow(unit_word(r.ty), r.snow)));
    }
    let t = prog.trigger_by_routine(r.entry.ability)?;
    let (ops, consts) = (t.effect.ops, t.effect.consts);
    if gx_prog::op::adds_of_tap(ops) {
        let w = mana::spent::of_source(prog, mana::with_snow(unit_word(0), r.snow), from)?;
        return of_tap(y, units(w).0, made);
    }
    if ops.iter().any(|o| o.is(Opcode::ChooseValue)) {
        let e = each::shape_of(ops, consts, r.snow)?;
        return own(y, (e.key, e.mask, e.n));
    }
    let told = |o: &Op| {
        let count = [
            Opcode::Count,
            Opcode::Mul,
            Opcode::Max,
            Opcode::Min,
            Opcode::Add,
        ];
        match Instr::decode(*o).map(|i| (i.op, i.args)) {
            Ok((Opcode::Load | Opcode::Ret, _)) => true,
            Ok((Opcode::AddMana, [Arg::Ctx(Slot::Controller), ..])) => true,
            Ok((op, _)) => count.contains(&op),
            Err(_) => false,
        }
    };
    if !ops.iter().all(told) {
        return None;
    }
    r.counted?;
    let mut sum = Some(y);
    r.words(prog, |w| sum = sum.and_then(|y| own(y, units(w))));
    sum
}

/// Whether a step could change an amount that the routine `s` counts: where a cost can make something leave, or
/// could change what is counted (CR 605.4a, 608.2h).
fn counts(s: Spell<'_>, can: &Can) -> bool {
    s.ops.iter().filter(|o| o.is(Opcode::Count)).any(|&o| {
        let at = Instr::decode(o).ok().and_then(|i| match i.args {
            [_, Arg::Imm(k), _] => s.consts.get(usize::from(k)..),
            _ => None,
        });
        let f = at.and_then(Filter::decode);
        can.gone.iter().any(|&w| w != 0) || f.is_none_or(|f| f.moved_by(can.does))
    })
}

/// The key, the type mask and the number of the units of a mana word.
fn units(w: u32) -> (u16, u8, u8) {
    let one = one_type(Yield {
        words: [w, 0],
        ..Yield::default()
    });
    (one.key, one.mask, one.n)
}

/// `y` and `n` units of `key`, each of a type in `mask`; `None` where a yield has no room for both.
fn join(y: Yield, (key, mask, n): (u16, u8, u8)) -> Option<Yield> {
    if n == 0 || mask == 0 || mask & how::BITS != 0 {
        return None;
    }
    if y.n == 0 {
        return Some(Yield { key, mask, n, ..y });
    }
    if (y.key, y.mask) == (key, mask) {
        let n = y.n.checked_add(n)?;
        return Some(Yield { n, ..y });
    }
    // Units of one type are a fixed word, and leave their place to the others.
    if mask.is_power_of_two() {
        return Some(Yield {
            words: word(y.words, (key, mask, n))?,
            ..y
        });
    }
    y.mask.is_power_of_two().then_some(Yield {
        words: word(y.words, (y.key, y.mask, y.n))?,
        key,
        mask,
        n,
    })
}

/// `words` and `n` units of `key` of the one type in `mask`; `None` where there is no room.
fn word(mut words: [u32; 2], (key, mask, n): (u16, u8, u8)) -> Option<[u32; 2]> {
    let key = unit::key(
        unit::class(key),
        mask.trailing_zeros() as u8,
        unit::attr(key),
    );
    let same = |w: &u32| unit::count(*w) != 0 && unit::key_of(*w) == key;
    let at = words.iter().position(same);
    let at = at.or_else(|| words.iter().position(|w| unit::count(*w) == 0))?;
    let to = words.get_mut(at)?;
    let n = u16::from(n) + unit::count(*to);
    *to = unit::word(key, u8::try_from(n).ok()?);
    Some(words)
}
