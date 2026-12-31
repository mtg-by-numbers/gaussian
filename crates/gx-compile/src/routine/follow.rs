//! `gx-compile::routine::follow`: the card the source became (CR 400.7,
//! 603.10a, 704.5m).
//!
//! No routine holds a reference to an object the source became: a moved
//! object is a new one (CR 400.7), and `ctx.self` still names the old. The
//! source's card is found instead by the source-card atom, which compares
//! slots (`act::lki::source_card_for_resolving`: the card the source became,
//! while that exact incarnation is live in a public zone). "Return this card
//! to its owner's hand" after its host left is a loop over the graveyard for
//! that atom, so a card that was exiled instead, or moved again, is not there
//! and nothing happens (CR 400.7).
//!
//! The zone searched is the one the trigger's own event names ([`became_in`]):
//! exile for "when this is put into exile from the battlefield", the
//! graveyard for "when this dies" and for an Aura whose host left (CR 400.7e,
//! 603.6c, 603.10a). Both are public zones; a hand or a library is not, and
//! refuses `engine:source became <zone>`. Once the ability itself has exiled its source, that
//! zone is exile ([`moves_source`]).
//!
//! The object the triggering event's subject became is read into a register by
//! `FOLLOW` on the resolving trigger's subject ([`event_destination`]); the
//! register is dead when the subject is a token, moved again, or went to a
//! hidden zone (CR 400.7). A loop's skip list keeps the refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::{
    ability::TriggerEvent,
    effect::{Body, Destination, Effect},
    filter::{Filter, ObjRef, ObjSet, Zone},
};

/// Whether `f` matches only `ObjRef::Source` (modulo tautological `Filter::Any`).
fn is_self_source(f: &Filter) -> bool {
    match f {
        Filter::SameObject(ObjRef::Source) => true,
        Filter::AllOf(xs) => {
            xs.contains(&Filter::SameObject(ObjRef::Source))
                && xs
                    .iter()
                    .all(|x| matches!(x, Filter::Any | Filter::SameObject(ObjRef::Source)))
        }
        _ => false,
    }
}

/// The zone the card a trigger's source became is in: the destination of the
/// event when that event is the source's own move, else its graveyard (the
/// source died with or after another object, as an Aura whose host left).
pub fn became_in(ev: &TriggerEvent) -> Zone {
    match ev {
        TriggerEvent::ZoneChange { to, objects, .. }
            if is_self_source(objects)
                && !crate::toggle::on("source-became-reads-graveyard-only") =>
        {
            *to
        }
        _ => Zone::Graveyard,
    }
}

/// CR 400.7j: after an instruction that moves the source itself, what the source became is in the
/// zone that instruction names, whatever the trigger's event was. An activated ability that then
/// casts that card ("exile it, then you may cast the exiled card") first asks whether the source
/// is still on the battlefield: one that left in response is another object, which this exiles not
/// (CR 400.7).
pub(super) fn moves_source(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile) = e {
        t.became = Zone::Exile;
        // Test-only wrong compile: the card is offered wherever the source went by.
        if t.activated
            && !crate::toggle::on("left-source-cast-anyway")
            && format!("{:?}", t.effects).contains("PlayCards(PlayCards { set: One(SourceBecame)")
        {
            let there = super::flow::test(&super::flow::may::source_there(), c, t)?;
            let n = there.trim_start_matches('r').parse();
            t.was_there = Some(n.map_err(|_| Refusal::from("compile:source there"))?);
        }
    }
    Ok(())
}

/// The zone the source of an activated ability with the cost `cost` is in once that is paid: exile if
/// the cost exiles it, else (a sacrifice, a discard) the graveyard.
pub(super) fn paid_into(cost: &gx_ir::cost::Cost) -> Zone {
    use gx_ir::cost::CostPart;
    let exiled = |p: &CostPart| {
        matches!(
            p,
            CostPart::Move {
                set: ObjSet::One(ObjRef::Source),
                to: Destination::Exile,
                ..
            }
        )
    };
    if cost.parts.iter().any(exiled) {
        Zone::Exile
    } else {
        Zone::Graveyard
    }
}

/// Whether `d` is about the source in exile where the source is not in exile: refused, for the
/// effect would never end, or never begin (CR 611.2a, 611.2b).
pub(crate) fn check_until_cast(
    d: gx_ir::continuous::Duration,
    t: &Text<'_>,
) -> Result<(), Refusal> {
    use gx_ir::continuous::Duration;
    match d {
        Duration::UntilSourceCast if t.became != Zone::Exile => {
            Err("engine:until cast of a card not in exile".into())
        }
        Duration::WhileSourceInExile if t.became != Zone::Exile => {
            Err("engine:while in exile of a card not in exile".into())
        }
        _ => Ok(()),
    }
}

/// The set `ObjRef::SourceBecame` stands for: the one card in `zone` (a
/// graveyard or exile) that is the source's own.
pub(super) fn source_became(zone: Zone) -> Result<ObjSet, Refusal> {
    match zone {
        Zone::Graveyard | Zone::Exile => Ok(ObjSet::Zone {
            zone,
            players: None,
            filter: Filter::SameObject(ObjRef::SourceCard),
        }),
        z => Err(format!("engine:source became {z:?}")),
    }
}

/// The objects of `set` that are there now, in a set register no earlier line names: what a
/// question or a test reads of a card that may have gone (CR 400.7, 608.2d).
pub(super) fn gathered(
    set: &ObjSet,
    what: &str,
    c: &mut super::Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let s = super::sacrifice::free_set(t, what)?;
    t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
    // Nothing is moved yet, so none of them is a member of the batch a later step makes.
    let ones = core::mem::take(&mut t.batch_ones);
    super::each_obj(set, true, false, t, c, |o| format!("SET_ADD s{s}, {o}, #0"))?;
    t.batch_ones = ones;
    Ok(s)
}

/// CR 400.7, 608.2c: `Cond::Is(SourceBecame, f)`, "if this card is in your
/// graveyard": 1 when the source's own card is in the zone it was left in and
/// `f` holds of it, else 0. The card is found as [`source_became`] finds it,
/// narrowed by `f`, and counted (no routine holds a reference to it).
pub(super) fn became_is(
    f: &Filter,
    c: &mut super::Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = source_became(t.became)?
    else {
        return Err("compile:source became set".into());
    };
    let set = ObjSet::Zone {
        zone,
        players,
        filter: Filter::AllOf(vec![filter, f.clone()]),
    };
    let mark = t.next;
    let s = gathered(&set, "source became test", c, t)?;
    t.release(mark, c);
    let (n, d) = (t.reg()?, t.reg()?);
    t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
    t.lines.push(format!("NE r{d}, r{n}, #0"));
    Ok(format!("r{d}"))
}

/// CR 400.7: an object a move made is read only after that move.
pub(super) fn check_late(plan: &super::asof::Plan) -> Result<(), Refusal> {
    match plan.too_early() {
        0 => Ok(()),
        _ => Err("compile:object after a move before the move".into()),
    }
}

/// Whether a trigger whose routine `c` is may read the source's counters as
/// it last existed (`Expr::SubjectCountersLki`, CR 603.10a): only the
/// source's own leaves-the-battlefield row, alone (`batch` is a batch or
/// "Nth time" row), whose look-back match keeps the count of the moving slot
/// before the move is written (`gx-core::trigger::carry`). Any other row
/// refuses by name.
pub fn counters_lki(ev: &TriggerEvent, batch: bool, c: &super::Compiled) -> Result<(), Refusal> {
    if c.reads_counters_lki && (batch || !own_leave(ev)) {
        return Err("engine:counters as it last existed off its own leave".into());
    }
    Ok(())
}

/// Whether `ev` is the source's own leaving of the battlefield, and nothing else.
fn own_leave(ev: &TriggerEvent) -> bool {
    let me = |f: &Filter| *f == Filter::SameObject(ObjRef::Source);
    match ev {
        TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            objects,
            ..
        } => me(objects),
        TriggerEvent::Leaves(objects) | TriggerEvent::LeavesAlive(objects) => me(objects),
        _ => false,
    }
}

/// Whether a trigger of body `b` may read the X of the spell or cycling ability its event is about
/// (`Expr::CastSpellX`, CR 107.3a, 107.3e), marked in its routine `c`: only a player's cast has one
/// spell with one X, and only the card discarded for a cycling cost one such ability (CR 702.29c; its row
/// always keeps that X, `gx-core::trigger::carry`). The waiting trigger keeps one number, so a body that
/// reads the turn's count of casts beside it (CR 702.40a) refuses. A copy put on the stack is not cast (CR 707.10) and no such row hears it.
pub fn cast_x(ev: &TriggerEvent, b: &Body, c: &mut super::Compiled) -> Result<(), Refusal> {
    let (x, amount) = super::targets::reads_event_x(b);
    c.reads_cast_x |= x;
    let one = matches!(
        ev,
        TriggerEvent::Cast { .. } | TriggerEvent::Discarded { cycled: true, .. }
    );
    match c.reads_cast_x {
        true if !one => Err("engine:x of a spell outside a trigger of its cast".into()),
        true if c.reads_event_amount || amount => {
            Err("engine:x of a spell beside the event's amount".into())
        }
        _ => Ok(()),
    }
}

/// Refuses by name a trigger on `ev` whose routine `c` picks among a group that left.
pub fn group_pick(ev: &TriggerEvent, c: &super::Compiled) -> Result<(), Refusal> {
    // CR 400.7: a member of a group that left the battlefield is held as it was, and a pick is
    // among what the members became, which no op reads for a group yet.
    if c.picks_group && left_battlefield(ev) {
        return Err("engine:pick among a group that left the battlefield".into());
    }
    Ok(())
}

fn left_battlefield(ev: &TriggerEvent) -> bool {
    match ev {
        TriggerEvent::ZoneChange { from, to, .. } => {
            from.is_none_or(|z| z == Zone::Battlefield) && *to != Zone::Battlefield
        }
        TriggerEvent::Leaves(_) | TriggerEvent::LeavesAlive(_) => true,
        TriggerEvent::NthEachTurn(inner, _)
        | TriggerEvent::FromNthEachTurn(inner, _)
        | TriggerEvent::NthOfTurn(inner, _)
        | TriggerEvent::OnceEachTurn(inner)
        | TriggerEvent::OnceEver(inner) => left_battlefield(inner),
        _ => false,
    }
}

std::thread_local! {
    static SOURCE_LIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static NAMES_PLAYER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DECLARED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static STATE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with [`source_live`] set from `ev` (CR 608.2h, 122.2): any event but the source's own
/// leaving, whose match carries the +1/+1 counters ([`counters_lki`]); [`names_player`];
/// [`declared`]; and [`state`].
pub fn with_source_live<R>(ev: &TriggerEvent, f: impl FnOnce() -> R) -> R {
    struct Restore(bool, bool, bool, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            SOURCE_LIVE.with(|c| c.set(self.0));
            NAMES_PLAYER.with(|c| c.set(self.1));
            DECLARED.with(|c| c.set(self.2));
            STATE.with(|c| c.set(self.3));
        }
    }
    let _r = Restore(
        SOURCE_LIVE.with(|c| c.replace(!own_leave(ev))),
        NAMES_PLAYER.with(|c| c.replace(names(ev))),
        DECLARED.with(|c| c.replace(is_declaration(ev))),
        STATE.with(|c| c.replace(matches!(ev, TriggerEvent::State(_)))),
    );
    f()
}

/// Whether event `ev` names the player attacked (CR 508.3a), or whose step of any player's it is (CR 603.2b).
fn names(ev: &TriggerEvent) -> bool {
    ev.names_attacked()
        || matches!(
            ev,
            TriggerEvent::Step {
                players: gx_ir::filter::PlayerSet::All,
                ..
            }
        )
}

/// Whether the event of the trigger whose body is compiled names a player its condition may be about ([`names`]).
pub(super) fn names_player() -> bool {
    NAMES_PLAYER.with(std::cell::Cell::get)
}

/// Whether the event is a player's declaration of attackers (CR 508.3d), whose group they are.
fn is_declaration(ev: &TriggerEvent) -> bool {
    match ev {
        TriggerEvent::AttacksWith { .. } | TriggerEvent::AttacksWhole { .. } => true,
        TriggerEvent::OnceEachTurn(inner) | TriggerEvent::OnceEver(inner) => is_declaration(inner),
        _ => false,
    }
}

/// Whether the trigger whose body is compiled hears a declaration of attackers.
pub(super) fn declared() -> bool {
    DECLARED.with(std::cell::Cell::get)
}

/// Whether the trigger whose body is compiled waits for a state of the game (CR 603.8).
pub(super) fn state() -> bool {
    STATE.with(std::cell::Cell::get)
}

pub(super) fn source_live() -> bool {
    SOURCE_LIVE.with(std::cell::Cell::get)
}

/// The `FOLLOW` subject operand for what the source became in `zone` (CR 400.7e, 713.8c).
pub(super) fn source_subject(zone: Zone) -> Result<gx_prog::op::Arg, Refusal> {
    match zone {
        Zone::Graveyard => Ok(gx_prog::op::FOLLOW_SOURCE_GRAVE),
        Zone::Exile => Ok(gx_prog::op::FOLLOW_SOURCE_EXILE),
        z => Err(format!("engine:source became {z:?}")),
    }
}

/// `ObjRef::SourceBecame` as an operand: `FOLLOW` on the resolving ability's
/// source in `t.became` into a fresh register (CR 400.7, 400.7e, 713.8c).
pub(crate) fn source_destination(t: &mut Text<'_>) -> Result<String, Refusal> {
    let subject = source_subject(t.became)?;
    let r = t.reg()?;
    let r = format!("r{r}");
    t.lines.push(follow(&r, subject, "r0"));
    Ok(r)
}

/// The two cards of `ObjSet::One(ObjRef::EventDestination | ObjRef::SourceBecame)` in the copy of a
/// routine for a melded permanent that left as two ([`for_both`]; CR 713.8c), each in its register,
/// which is dead when that card has moved on. `None` in the routine itself, for every other set,
/// and inside a batch.
pub(super) fn both_cards(s: &ObjSet, t: &mut Text<'_>) -> Result<Option<[String; 2]>, Refusal> {
    if !t.both || t.batched {
        return Ok(None);
    }
    let (first, subject) = match *s {
        ObjSet::One(ObjRef::EventDestination) => {
            (event_destination(t)?, gx_prog::op::FOLLOW_SUBJECT)
        }
        ObjSet::One(ObjRef::SourceBecame) => (source_destination(t)?, source_subject(t.became)?),
        _ => return Ok(None),
    };
    let other_reg = t.reg()?;
    debug_assert!(other_reg != 0, "second register of FOLLOW cannot be r0");
    let other = format!("r{other_reg}");
    if let Some(l) = t.lines.last_mut() {
        *l = follow(&first, subject, &other);
    }
    Ok(Some([first, other]))
}

/// Emits `emit` for each of the two `cards` of [`both_cards`], then for every further card of a merged
/// permanent, which left as one object a component (CR 731.3c): the second card's register takes them in turn.
pub(super) fn each_card(
    cards: &[String; 2],
    t: &mut Text<'_>,
    emit: impl Fn(&str, &mut Vec<String>),
) {
    let [first, other] = cards;
    emit(first, &mut t.lines);
    let head = t.pc();
    emit(other, &mut t.lines);
    t.lines.push(format!("FOLLOW {other}, {other}, #{head}"));
}

/// Whether `one.ops[..at]` and `copy.ops[..at]` execute the same prefix before reaching `at`:
/// identical ops and operands, except forward `Slot::Pc` jumps pointing strictly past `at` (which
/// skip over `at` and therefore were not taken on any path reaching `at`).
fn prefix_matches(
    one: &[gx_prog::op::d02_ir_program_filters::Op],
    copy: &[gx_prog::op::d02_ir_program_filters::Op],
    at: usize,
) -> bool {
    use gx_prog::op::{Arg, Instr, Slot};
    let Ok(at_u16) = u16::try_from(at) else {
        return false;
    };
    for (o1, o2) in one
        .get(..at)
        .into_iter()
        .flatten()
        .zip(copy.get(..at).into_iter().flatten())
    {
        if o1 == o2 {
            continue;
        }
        let (Ok(i1), Ok(i2)) = (Instr::decode(*o1), Instr::decode(*o2)) else {
            return false;
        };
        if i1.op != i2.op {
            return false;
        }
        for ((a1, a2), s) in i1.args.iter().zip(i2.args.iter()).zip(i1.op.info().slots) {
            let skip_past = matches!(
                (a1, a2, s),
                (Arg::Imm(v1), Arg::Imm(v2), Slot::Pc) if *v1 > at_u16 && *v2 > at_u16
            );
            if a1 != a2 && !skip_past {
                return false;
            }
        }
    }
    true
}

/// Whether an immediate in slot `s` of `op` is where the routine goes on: a jump's, and the third of `FOLLOW`.
fn is_pc(op: gx_prog::op::Opcode, s: gx_prog::op::Slot) -> bool {
    use gx_prog::op::{Opcode, Slot};
    s == Slot::Pc || op == Opcode::Follow && s == Slot::Other
}

/// Appends the two-card `copy` behind `one` and patches `one`'s first `FOLLOW` to jump into it.
fn join_both(
    one: &super::Compiled,
    copy: &super::Compiled,
) -> Option<(Vec<gx_prog::op::d02_ir_program_filters::Op>, u8)> {
    use gx_prog::op::{Arg, Instr, Opcode};
    let by = u16::try_from(one.ops.len()).ok()?;
    let at = one.ops.iter().position(|o| o.is(Opcode::Follow))?;
    let at_u16 = u16::try_from(at).ok()?;
    // The registers hold the same where the copy goes on.
    if !copy.ops.get(at)?.is(Opcode::Follow) || !prefix_matches(&one.ops, &copy.ops, at) {
        return None;
    }
    // Only append `copy.ops[at..]` when nothing in it jumps before `at`; otherwise append all.
    let jumps_before = copy.ops.get(at..)?.iter().any(|op| {
        Instr::decode(*op).is_ok_and(|i| {
            i.args
                .iter()
                .zip(i.op.info().slots)
                .any(|(a, s)| matches!((a, s), (Arg::Imm(v), s) if is_pc(i.op, s) && *v < at_u16))
        })
    });
    let (start, entry_pc) = if jumps_before {
        (0usize, by.checked_add(at_u16)?)
    } else {
        (at, by)
    };
    let mut ops = one.ops.clone();
    for op in copy.ops.get(start..)? {
        let mut i = Instr::decode(*op).ok()?;
        for (a, s) in i.args.iter_mut().zip(i.op.info().slots) {
            if let Arg::Imm(v) = *a
                && is_pc(i.op, s)
            {
                let shifted = if jumps_before {
                    v.checked_add(by)?
                } else {
                    v.checked_sub(at_u16)?.checked_add(by)?
                };
                *a = Arg::Imm(shifted);
            }
        }
        ops.push(i.encode().ok()?);
    }
    let first = ops.get_mut(at)?;
    let mut i = Instr::decode(*first).ok()?;
    i.args[2] = Arg::Imm(entry_pc);
    *first = i.encode().ok()?;
    let (a, b) = (one.regs, copy.regs);
    Some((ops, (a & 15).max(b & 15) | (a & 0xF0).max(b & 0xF0)))
}

/// The routine `one` with its copy for a melded permanent that left as two cards behind its end
/// (CR 713.8c), when `copy` acts on both: the first `FOLLOW` of the routine names where the copy
/// goes on from it, so a permanent of one card runs the routine as it was. The two are one compile
/// of one body, alike up to that `FOLLOW`; a copy that needs other parts, or more than a routine
/// holds, is left out, and the routine then acts on the first card alone.
pub(super) fn for_both(
    one: super::Compiled,
    copy: impl FnOnce() -> Result<super::Compiled, Refusal>,
) -> super::Compiled {
    use gx_prog::op::Opcode;
    if !one.ops.iter().any(|o| o.is(Opcode::Follow))
        || crate::toggle::on("event-object-is-one-card")
    {
        return one;
    }
    // What a routine is made of beside its ops, registers, and appended constant words.
    let parts = |c: &super::Compiled| {
        let mut c = c.clone();
        (c.ops, c.regs) = (Vec::new(), 0);
        c.closed.clear();
        c.words.clear();
        format!("{c:?}")
    };
    let Some(copy) = copy()
        .ok()
        .filter(|b| b.ops != one.ops && b.words.starts_with(&one.words) && parts(b) == parts(&one))
    else {
        return one;
    };
    match join_both(&one, &copy) {
        Some((ops, regs)) => super::Compiled {
            ops,
            regs,
            words: copy.words,
            ..one
        },
        None => one,
    }
}

/// `ObjRef::EventDestination` as an operand: `FOLLOW` on the resolving
/// trigger's subject into a fresh register (CR 400.7, 400.7e, 603.6c). Only a
/// trigger body has a subject, and a union batch has no one register for it.
pub(crate) fn event_destination(t: &mut Text<'_>) -> Result<String, Refusal> {
    if !t.trigger || t.batched {
        return Err("engine:object after a move not built: operand event".into());
    }
    let r = t.reg()?;
    let r = format!("r{r}");
    t.lines.push(follow(&r, gx_prog::op::FOLLOW_SUBJECT, "r0"));
    Ok(r)
}

/// The op that reads the event subject's or source's new card into `card`, and its second card into
/// `other` (`r0`: not asked for).
fn follow(card: &str, subject: gx_prog::op::Arg, other: &str) -> String {
    format!("FOLLOW {card}, {subject}, {other}")
}
