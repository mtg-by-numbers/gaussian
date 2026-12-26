//! `gx-core::control::combat::afford::tapped`: the board an attack's cost is paid on, its attackers
//! tapped (CR 508.1f, 508.1i).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md).

use gx_prog::count::{COUNT_TYPES_NOT_SHIFT, COUNT_UNTAPPED, REL_OPPONENT, REL_YOU};
use gx_prog::filter::{Filter, prop, sig, status as bit};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Ability, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind, facet};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::ce;
use gx_view::ce::part::{Op as PartOp, Part, static_cond as cond};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, View, ViewId};
use gx_view::repl_index;

use super::super::exclude::has_slot;
use super::heeds::{self, Heeds};
use super::unpaid::under_mark;
use super::{Slots, tap_slot};
use crate::control::{Ctx, GameStore, StepError, activate};

/// What the taps of the attackers mean for the board their cost is paid on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::control::combat) enum Taps {
    /// Nothing on it reads what is tapped: the set of the attackers says enough.
    Unread,
    /// Something does: the question is asked with them tapped ([`once`]).
    Read,
    /// A replacement effect watches taps (CR 614.1): they may stay untapped.
    Watched,
}

/// Engine point (wrong): the board is looked at before the attackers tap.
pub(super) fn looks_too_early() -> bool {
    gx_state::mutant::on("attack-cost-judged-before-the-tap")
}

/// [`Taps`] for some untapped attackers of `seat` and its mana abilities, and the permanents whose
/// tap something reads, as long as `taps` of them tap or fewer. The tap of another attacker
/// changes nothing but what that one can pay.
pub(super) fn how<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    taps: u32,
) -> Result<(Taps, Slots), StepError> {
    let mut seen = [0; activate::SLOT_WORDS];
    cx.pull(ViewId::ReplIndex)?;
    let idx = repl_index::read(&*cx.d);
    if idx.is_ok_and(|i| i.kinds() & EventKind::Tap.mask() != 0) {
        return Ok((Taps::Watched, seen));
    }
    if looks_too_early() {
        return Ok((Taps::Unread, seen));
    }
    let mut heeded = Heeds::REST;
    conditions(cx, |field, slot, read| {
        let (whose, f) = match read {
            Cond::Static(code, f) => (asks(code, f), f),
            Cond::Cant(true, f) => (Whose::All, f),
            Cond::Cant(false, f) => (Whose::passing(f), f),
        };
        whose.mark(field, slot, &mut seen);
        heeded.add(f.map_or(Heeds::REST, heeds::of_filter));
        false
    });
    let mut own = [0; activate::SLOT_WORDS];
    let mut sized = own;
    let all = activate::any_mana_ability(cx, seat, |slot, ab| {
        let asked = heeds::of_ability(ab);
        if asked.asks(heeds::OWN_SIZE) {
            tap_slot(&mut sized, slot);
        }
        heeded.add(asked);
        match reads(ab) {
            Whose::All | Whose::Passing(_) | Whose::Counted(_) => true,
            Whose::Own => {
                tap_slot(&mut own, slot);
                false
            }
            Whose::None => false,
        }
    })?;
    layers(cx, heeded, (&sized, taps), &mut seen);
    for (s, o) in seen.iter_mut().zip(own) {
        *s |= if all { u32::MAX } else { o };
    }
    let taps = if seen.iter().any(|&w| w != 0) {
        Taps::Read
    } else {
        Taps::Unread
    };
    Ok((taps, seen))
}

/// The views and the slots of the battlefield.
type Field<'a> = (&'a View<'a>, &'a [u16]);

/// The permanents whose tap something reads.
#[derive(Clone, Copy)]
enum Whose<'a> {
    None,
    /// The permanent that it is on.
    Own,
    /// Those that pass the filter, tapped or not.
    Passing(&'a Filter),
    /// Those that a part's count `arg` with [`COUNT_UNTAPPED`] could include, tapped or not.
    Counted(u64),
    /// Any, as far as is known.
    All,
}

impl<'a> Whose<'a> {
    /// Of a count or a scope over what passes `f`.
    fn passing(f: Option<&'a Filter>) -> Self {
        f.filter(|f| tests(f)).map_or(Self::None, Self::Passing)
    }

    /// Adds them to `seen`; it is on `slot`.
    fn mark(self, (v, field): Field<'_>, slot: u16, seen: &mut Slots) {
        match self {
            Self::None => {}
            Self::Own => tap_slot(seen, slot),
            Self::All => *seen = [u32::MAX; activate::SLOT_WORDS],
            Self::Passing(f) => {
                for &s in field {
                    let e = chars::get(v, usize::from(s));
                    if e.is_none_or(|e| typed(f, u128::from_le_bytes(e.signature))) {
                        tap_slot(seen, s);
                    }
                }
            }
            Self::Counted(arg) => {
                let you = chars::get(v, usize::from(slot)).map(|e| e.controller());
                for &s in field {
                    let e = chars::get(v, usize::from(s));
                    if e.is_none_or(|e| counted(arg, &e, you)) {
                        tap_slot(seen, s);
                    }
                }
            }
        }
    }
}

/// Whether the count `arg` of an effect that `you` control could include `e`, by its controller
/// and card types (CR 107.1a, 109.5); not known who that is, by its types.
pub(in crate::control) fn counted(arg: u64, e: &ChEntry, you: Option<u8>) -> bool {
    const RELATION: u64 = 3 << 16;
    let types = (u128::from_le_bytes(e.signature) >> sig::TYPES) as u16;
    let (any, none) = (arg as u16, (arg >> COUNT_TYPES_NOT_SHIFT) as u16);
    let theirs = you.is_none_or(|you| match arg & RELATION {
        REL_YOU => e.controller() == you,
        REL_OPPONENT => e.controller() != you,
        _ => true,
    });
    theirs && (any == 0 || types & any != 0) && types & none == 0
}

/// Whether an object with the signature `s` has the card types that `f` asks for.
fn typed(f: &Filter, s: u128) -> bool {
    let types = 0xffff << sig::TYPES;
    let mut used = f.clauses.iter().take(usize::from(f.n));
    f.n == 0 || used.any(|c| (s ^ c.want) & c.mask & types == 0)
}

/// Whether some permanent has a static ability or a prohibition that a tap could change, met or
/// not (CR 611.3a): its condition is read anew, or its filter reads a status. Broad, as any such
/// condition counts.
pub(in crate::control) fn turns_off<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    ce::status_scoped(&cx.d.view())
        || conditions(cx, |_, _, read| match read {
            Cond::Static(code, _) => dynamic(code),
            Cond::Cant(cond, _) => cond,
        })
}

/// Whether the condition `code` of a static ability is read anew (CR 611.3a).
const fn dynamic(code: u8) -> bool {
    code >= cond::DYNAMIC && !matches!(code, cond::UNLESS_OTHER_POWER | cond::DURING_YOUR_TURN)
}

/// The permanents whose tap the condition `code` with the filter `f` could read. For a code not
/// known here, any.
fn asks(code: u8, f: Option<&Filter>) -> Whose<'_> {
    match code {
        cond::SOURCE_UNTAPPED => Whose::Own,
        cond::SOURCE_MATCHES if f.is_some_and(tests) => Whose::Own,
        cond::CONTROLS_AT_LEAST | cond::HOST_MATCHES | cond::SOURCE_MATCHES => Whose::passing(f),
        cond::SOURCE_ATTACKING
        | cond::CONTROLS_COMMANDER
        | cond::DEVOTION_AT_LEAST
        | cond::LIFE_AT_LEAST
        | cond::LIFE_OVER_START
        | cond::HOST_CONTROLLER_MONARCH
        | cond::HOST_CONTROLLER_NOT_MONARCH
        | cond::YARD_AT_LEAST
        | cond::YARD_TYPES_AT_LEAST
        | cond::YARD_SUBTYPE_AT_LEAST
        | cond::HAND_AT_LEAST
        | cond::LINKED_CREATURE_CARD
        | cond::TURN_HISTORY
        | cond::MAX_SPEED
        | cond::START_YOUR_ENGINES
        | cond::OPPONENT_SEAT_COUNTERS => Whose::None,
        _ if dynamic(code) => Whose::All,
        _ => Whose::None,
    }
}

/// What a permanent's static ability or prohibition reads.
enum Cond<'a> {
    /// The code of a static ability's condition, and its filter.
    Static(u8, Option<&'a Filter>),
    /// Of a prohibition whether it has a condition, and its filter.
    Cant(bool, Option<&'a Filter>),
}

/// Whether `of` holds for a condition of some static ability of a permanent, met or not, or for a
/// prohibition of one.
fn conditions<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut of: impl FnMut(Field<'_>, u16, Cond<'_>) -> bool,
) -> bool {
    let (v, prog, r) = (cx.d.view(), cx.env.derive.prog, cx.g.regions());
    let copies = chars::copies(v.ce_orders);
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    field.iter().any(|&slot| {
        let at = usize::from(slot);
        let face = r.slots.get(at);
        let face = face.and_then(|s| chars::ability_face(prog, copies, s, v.chars, at));
        face.is_some_and(|(card, face)| {
            let mut statics = 0..prog.statics(card, face).len() as u8;
            let mut defs = prog.repl_defs(card, face).iter();
            statics.any(|i| {
                let f = prog.static_cond_filter(card, face, i);
                of(
                    (&v, field),
                    slot,
                    Cond::Static(prog.static_cond(card, face, i), f),
                )
            }) || defs.any(|d| {
                let f = repl_index::program::row(d.affected);
                let f = f.and_then(|k| prog.repl_filter(card, face, k));
                let cond = repl_index::program::cond_row(d.affected).is_some();
                d.class == repl_index::class::CANT && of((&v, field), slot, Cond::Cant(cond, f))
            })
        })
    })
}

/// Adds to `seen` the permanents that a static ability in effect applies to, or counts, by whether
/// they are tapped, if it changes what a payment could ask for: `heeded`, the size of a source in
/// `sized` that reads its own, or what another such ability asks for. One that is granted, or
/// grants one, is not looked into and could read any. A size that `taps` taps cannot bring to a
/// number that is asked for stays as good as it is.
fn layers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut heeded: Heeds,
    (sized, taps): (&Slots, u32),
    seen: &mut Slots,
) {
    let (v, prog, r) = (cx.d.view(), cx.env.derive.prog, cx.g.regions());
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    if !ce::status_scoped(&v) {
        return;
    }
    let (moves, doubles) = effects(&v, prog, &mut heeded);
    let any = heeded.of_any();
    // What counts for the size of its own source alone, each source once.
    let (mut held, mut counts) = ([0; activate::SLOT_WORDS], [0; activate::SLOT_WORDS]);
    for e in ce::entries(&v) {
        let at = ((&v, field), e.src as u16);
        let part = prog.part(e.routine, e.part);
        let plain = |p: &Part| e.flags & ce::flag::GRANTED == 0 && p.op != PartOp::GrantStatic;
        let Some(p) = part.filter(plain) else {
            Whose::All.mark(at.0, at.1, seen);
            continue;
        };
        let own = heeds::own_size(&e, &p) && !has_slot(sized, at.1);
        if !(if own { heeded } else { any }).asks(heeds::changed(&p)) {
            continue;
        }
        if p.op.is_pt_count() && p.arg & COUNT_UNTAPPED != 0 {
            let whose = match moves || e.record != ce::NO_RECORD {
                true => Whose::All,
                false => Whose::Counted(p.arg),
            };
            let once = own && !doubles && p.ext == 0 && !has_slot(&counts, at.1);
            if once && far(&v, (at.1, &p), heeded, taps) {
                tap_slot(&mut counts, at.1);
                whose.mark(at.0, at.1, &mut held);
            } else {
                whose.mark(at.0, at.1, seen);
            }
        }
        Whose::passing(prog.part_filter(e.routine, e.part)).mark(at.0, at.1, seen);
    }
    // Another effect of the taps could bring the size nearer.
    if seen.iter().any(|&w| w != 0) {
        seen.iter_mut().zip(held).for_each(|(s, h)| *s |= h);
    }
}

/// Adds to `heeded` what the effects of `v` ask for. Whether one on what is tapped could change what
/// a count includes, a type or a controller; and whether one could double a size.
fn effects(v: &View<'_>, prog: &dyn Program, heeded: &mut Heeds) -> (bool, bool) {
    let (mut moves, mut doubles) = (false, false);
    for e in ce::entries(v) {
        let part = prog.part(e.routine, e.part);
        let f = prog.part_filter(e.routine, e.part);
        heeded.add(f.map_or(Heeds::REST, heeds::of_filter));
        heeded.add(match part {
            Some(p) if p.op.is_pt_count() => heeds::of_count(&p),
            Some(_) => Heeds::REST,
            None => Heeds::of(heeds::ALL),
        });
        moves |= f.is_some_and(tests) && part.is_none_or(|p| heeds::changed(&p) == heeds::ALL);
        doubles |= part.is_none_or(|p| p.op == PartOp::Double);
    }
    (moves, doubles)
}

/// Whether `taps` taps cannot bring the size that `p` counts for `slot` to a number that `heeded`
/// compares one with.
fn far(v: &View<'_>, (slot, p): (u16, &Part), heeded: Heeds, taps: u32) -> bool {
    let by = i32::from(p.p).abs().max(i32::from(p.t).abs());
    let by = by.saturating_mul(taps.min(1 << 15) as i32);
    let apart = |c: ChEntry| heeded.apart(c.power, by) && heeded.apart(c.toughness, by);
    chars::get(v, usize::from(slot)).is_some_and(apart)
}

/// Whether `f` tests what is tapped.
fn tests(f: &Filter) -> bool {
    let mask = 1u128 << (sig::STATUS + bit::TAPPED);
    let used = f.clauses.iter().take(usize::from(f.n));
    (f.self_reads | f.ctx_reads) & facet::TAPPED != 0
        || used.into_iter().any(|c| c.mask & mask != 0)
}

/// The permanents whose tap what the mana ability `ab` costs, asks for or adds could depend on,
/// beside its own `{T}` and the permanents a cost taps: those the set of the attackers says.
fn reads<'a>(ab: &Ability<'a>) -> Whose<'a> {
    let host = |l: &gx_prog::spell::Leg| {
        l.kind == leg::REQUIRES_CONTROL && l.n & (leg::HOST_UNTAPPED | leg::SOURCE_MATCHES) != 0
    };
    let any = |l: &gx_prog::spell::Leg| l.kind != leg::TAP_UNTAPPED && tests(&l.filter) || host(l);
    if ab.costs.iter().any(any) || !(ab.effect.ops.iter()).all(|op| blind(*op, ab.effect.consts)) {
        Whose::All
    } else if ab.costs.iter().any(|l| l.kind == spell_legs::UNTAP_SELF) {
        Whose::Own
    } else {
        Whose::None
    }
}

/// Whether `op` of a mana ability surely does the same whatever is tapped: it makes the mana, asks
/// for its type, computes, or counts or measures objects by a filter that does not test that.
fn blind(op: Op, consts: &[u32]) -> bool {
    use Opcode as O;
    let Ok(i) = Instr::decode(op) else {
        return false;
    };
    match i.op {
        O::AddMana | O::ChooseValue | O::DealDamage | O::LoseLife | O::CountCounters => true,
        O::Load | O::Add | O::Sub | O::Mul | O::Div | O::DivUp | O::Min | O::Max => true,
        O::Eq | O::Ne | O::Lt | O::Le => true,
        O::Jump | O::JumpIf | O::JumpIfNot | O::Next | O::Ret => true,
        O::Get => {
            let of = [prop::POWER, prop::TOUGHNESS, prop::MANA_VALUE].map(|p| Arg::Imm(p.into()));
            i.args.get(2).is_some_and(|p| of.contains(p))
        }
        O::Count | O::ForEachObj => {
            let Some(&Arg::Imm(k)) = i.args.get(1) else {
                return false;
            };
            let f = consts.get(usize::from(k)..).and_then(Filter::decode);
            f.is_some_and(|f| !tests(&f))
        }
        _ => false,
    }
}

/// What `ask` answers on the board with `taps` tapped (CR 508.1f, 508.1i), under an undo mark
/// ([`under_mark`]). `None`, not known, when there is no room for it. The views are not brought up
/// to date after it: the next one starts with other taps.
pub(super) fn once<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    taps: &Slots,
    ask: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<Option<R>, StepError>,
) -> Result<Option<R>, StepError> {
    let untapped = |cx: &mut Ctx<'_, '_, J, L, G, C>, slot: usize| {
        let s = cx.g.regions().slots.get(slot)?;
        (s.status & status::TAPPED == 0).then_some(ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        })
    };
    if !super::super::members(taps, 0).any(|slot| untapped(cx, slot).is_some()) {
        return ask(cx);
    }
    let put = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
        super::super::members(taps, 0).try_for_each(|slot| match untapped(cx, slot) {
            Some(v) => cx.emit_with(&Event::tap(0, v.to_u32()), &[]).map(|_| ()),
            None => Ok(()),
        })
    };
    Ok(under_mark(cx, put, ask)?.unwrap_or(None))
}

#[cfg(test)]
mod table_tests {
    use super::*;

    fn class(w: Whose<'_>) -> u8 {
        match w {
            Whose::None => 0,
            Whose::Own => 1,
            Whose::Passing(_) => 2,
            Whose::Counted(_) => 3,
            Whose::All => 4,
        }
    }

    const fn expected(code: u8) -> (bool, u8, u8, u8) {
        match code {
            cond::NONE | cond::MONARCH | cond::TEN_PERMANENTS | cond::CITYS_BLESSING => {
                (false, 0, 0, 0)
            }
            cond::SOURCE_UNTAPPED => (true, 1, 1, 1),
            cond::CONTROLS_AT_LEAST | cond::HOST_MATCHES => (true, 0, 0, 2),
            cond::UNLESS_OTHER_POWER | cond::DURING_YOUR_TURN => (false, 0, 0, 0),
            cond::SOURCE_MATCHES => (true, 0, 0, 1),
            cond::CONTROLS_COMMANDER
            | cond::LIFE_AT_LEAST
            | cond::LIFE_OVER_START
            | cond::SOURCE_ATTACKING
            | cond::HOST_CONTROLLER_MONARCH
            | cond::HOST_CONTROLLER_NOT_MONARCH
            | cond::YARD_AT_LEAST
            | cond::LINKED_CREATURE_CARD
            | cond::TURN_HISTORY
            | cond::MAX_SPEED
            | cond::START_YOUR_ENGINES
            | cond::OPPONENT_SEAT_COUNTERS
            | cond::YARD_TYPES_AT_LEAST
            | cond::HAND_AT_LEAST
            | cond::YARD_SUBTYPE_AT_LEAST
            | cond::DEVOTION_AT_LEAST => (true, 0, 0, 0),
            _ => (true, 4, 4, 4),
        }
    }

    #[test]
    fn every_code_matches_pinned_tapped_table() {
        let plain = Filter::default();
        let tap = Filter {
            self_reads: facet::TAPPED,
            ..Filter::default()
        };
        assert!(!tests(&plain));
        assert!(tests(&tap));
        for code in 0..=u8::MAX {
            let (dyn_want, none_want, plain_want, tap_want) = expected(code);
            assert_eq!(dynamic(code), dyn_want, "dynamic({code})");
            assert_eq!(class(asks(code, None)), none_want, "asks({code}, None)");
            assert_eq!(
                class(asks(code, Some(&plain))),
                plain_want,
                "asks({code}, plain)"
            );
            assert_eq!(class(asks(code, Some(&tap))), tap_want, "asks({code}, tap)");
        }
    }
}
