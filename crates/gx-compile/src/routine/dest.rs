//! `gx-compile::routine::dest`: the op text of a `Move` to a destination (CR
//! 400.3, 401.7).
//!
//! A `MOVE` operand names a zone kind in its low byte and a position in its
//! high byte (02's `zone` operand: 0 top, 1 bottom, 2 shuffled in; exec
//! resolves the kind to the owner's zone, CR 400.3). "`n`th from the top" is
//! position `0x80 | (n - 1)`, the number of cards above it, for `n` from 2 to
//! 128; the state's move puts a card past the bottom on the bottom (CR
//! 401.7). Any other `n` refuses `engine:library position <n>`. "Beneath the top X cards" is `0x40 | r`, with
//! the counted number in register `r`.
//!
//! "Shuffle it into its owner's library" ([`shuffled`]) puts each object on
//! top of its owner's library and then shuffles each of those libraries once
//! with `SHUFFLE` (CR 701.24a, 701.24c), even when the set is empty (CR
//! 701.24d); a set of several owners refuses.
//! When a later `Moved(i)` read names the move, a zone set takes the set form
//! instead: `MOVE_SET` of the collected cards onto the library, then `SHUFFLE` of
//! each owner, so the count reads the set (CR 608.2c, 400.7j).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Compiled;

mod top_or_bottom;
use crate::filter::Refusal;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;

/// The first "`n`th from the top" position code (gx-core
/// `exec::codes::position::FROM_TOP`); the low seven bits hold `n - 1`.
const FROM_TOP: u16 = 0x80;
/// The position code "as many cards above it as this register holds" (`position::BENEATH`).
pub(super) const BENEATH: u16 = 0x40;

/// Compiles `Move(s, d)`: an exile a later return reads is
/// [`super::until::exile`]'s; any other is `d`'s op on each object.
pub(super) fn line(
    s: &ObjSet,
    d: Destination,
    alone: bool,
    c: &mut Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    // CR 608.2h: a read after the target returns to the battlefield must
    // follow it, so the copy cannot serve; no destination does that today.
    if let ObjSet::One(ObjRef::Target(i)) = s
        && returns_to_battlefield(d)
        && t.copy(*i) != *i
    {
        return Err("compile:target read after return".into());
    }
    match d {
        Destination::LibraryTopOrBottom => return top_or_bottom::line(s, (alone, false), c, t),
        Destination::LibraryTopOrBottomYours => return top_or_bottom::line(s, (alone, true), c, t),
        Destination::LibraryBeneath(id) => return beneath(s, id, alone, c, t),
        Destination::ExileFaceDown | Destination::ExilePileShuffled => {
            return face_down(s, d, alone, c, t);
        }
        _ => {}
    }
    if d == Destination::LibraryShuffled {
        return shuffled_in(s, alone, t, c);
    }
    if t.this_way.returns() {
        return super::until::exile(s, d, c, t);
    }
    if let ObjSet::ChosenUpTo(x) = s {
        return super::chosen::move_to(x, d, c, t);
    }
    if t.this_way.read() && super::results::read(s).is_some() {
        return super::sacrifice::move_this_way(s, d, c, t);
    }
    // A result that is one card in a register is tested and moved below ([`super::each_obj`]).
    let card = |k: u8| {
        super::results::read(s).and_then(|r| r.card(t)).is_some()
            && !super::results::has_set(usize::from(k), t)
    };
    if let Some((k, f)) = super::results::as_set(s, t).filter(|x| !card(x.0)) {
        // CR 607.2a: a set exiled on a face that reads "the exiled cards" is linked as it moves.
        if d == Destination::Exile && !t.batched && super::linked::face_link().is_some() {
            return super::sacrifice::move_this_way(s, d, c, t);
        }
        return super::mill_this_way::move_matching(k, f, d, c, t);
    }
    if let Some(done) = super::linked::line(s, d, alone, c, t) {
        return done;
    }
    if t.this_way.read() {
        if let Some(i) = held_exile(s, d, t) {
            // Emptied here: the return may stand in a branch this body does not take.
            let set = super::sacrifice::free_set_past_library(t, "exile")?;
            t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
            t.this_way.back.push((i, set));
        }
        super::sacrifice::move_this_way(s, d, c, t)?;
        return super::put_from_hand::order_moved(s, d, c, t);
    }
    if let Some(done) = super::word_library::together(s, d, c, t) {
        return done;
    }
    if let Some(i) = held_exile(s, d, t) {
        let set = super::until::collect(t)?;
        t.this_way.note_became(i, set);
    }
    if d == Destination::LibraryBottomRandom && !t.batched {
        return at_random(s, c, t);
    }
    let op = move_op(d, c)?;
    super::each_obj(s, alone, true, t, c, |o| op.replace("{o}", o))
}

/// The objects of `s` on the bottom in a random order, which is one of the whole set (CR 401.4).
fn at_random(s: &ObjSet, c: &mut Compiled, t: &mut super::Text<'_>) -> Result<(), Refusal> {
    c.library = true;
    // Scoped wrong compile (CR 401.4): on top.
    let d = if crate::toggle::on("random-bottom-is-top") {
        Destination::LibraryTop
    } else {
        Destination::LibraryBottomRandom
    };
    super::sacrifice::move_this_way(s, d, c, t)
}

/// The objects of `s` shuffled into their owners' libraries (CR 701.24a).
fn shuffled_in(
    s: &ObjSet,
    alone: bool,
    t: &mut super::Text<'_>,
    c: &mut Compiled,
) -> Result<(), Refusal> {
    // CR 608.2c, 701.24a: a count of the cards shuffled in reads the set
    // one `MOVE_SET` put on top, then each owner's library is shuffled.
    if t.this_way.read()
        && !alone
        && let ObjSet::Zone {
            players: Some(owners),
            ..
        } = s
    {
        super::sacrifice::move_this_way(s, Destination::LibraryTop, c, t)?;
        if crate::toggle::on("shuffle-in-set-not-shuffled") {
            return Ok(());
        }
        return super::each_seat(owners, true, t, |p| format!("SHUFFLE {p}"));
    }
    shuffled(s, alone, t, c)
}

/// "Put it into its owner's library just beneath the top X cards" (CR 401.7): the bound number `id` counted
/// into a register, which the position names.
fn beneath(
    s: &ObjSet,
    id: u8,
    alone: bool,
    c: &mut Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    let n = super::amount(&Value::Bound(id), c, t)?;
    let r = n.strip_prefix('r').and_then(|r| r.parse::<u16>().ok());
    let mut at = (BENEATH | r.ok_or("compile:library position")?) << 8;
    if crate::toggle::on("library-from-top-is-top") {
        at = 0;
    }
    c.library = true;
    super::each_obj(s, alone, true, t, c, |o| format!("MOVE {o}, #{at}, #0"))
}

/// "Exile all cards from your hand face down" (CR 406.3): the cards of one player's hand or graveyard, or
/// a pile of single objects and top cards, or the source, as one set. Any other set refuses, as a whole library, more rows than one batch holds, and so does one that a
/// later instruction returns.
fn face_down(
    s: &ObjSet,
    d: Destination,
    alone: bool,
    c: &mut Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    let one = |s: &ObjSet| matches!(s, ObjSet::One(_) | ObjSet::Top(_));
    let whole = match s {
        ObjSet::Zone { zone, players, .. } => {
            matches!(zone, Zone::Hand | Zone::Graveyard)
                && matches!(players, Some(PlayerSet::One(_)))
        }
        ObjSet::Union(pile) => pile.iter().all(one),
        // The objects an earlier instruction chose, as one pile that is then shuffled.
        ObjSet::Moved(_) => d == Destination::ExilePileShuffled,
        // CR 702.143d: a permanent that becomes a foretold card.
        ObjSet::One(ObjRef::Source) => true,
        _ => false,
    };
    if !whole || alone || t.this_way.returns() {
        return Err("compile:face-down exile move".into());
    }
    super::sacrifice::move_this_way(s, d, c, t)
}

/// The target whose exile this is, when a delayed trigger of the body holds what it becomes.
fn held_exile(s: &ObjSet, d: Destination, t: &super::Text<'_>) -> Option<u8> {
    match s {
        ObjSet::One(ObjRef::Target(i)) if d == Destination::Exile && !t.batched => {
            Some(*i).filter(|i| t.this_way.holds(*i))
        }
        _ => None,
    }
}

/// Dispatches `Effect::Counter` and `Effect::CounterWhen` to [`counter`] / [`counter_when`].
pub(super) fn counter_any(
    e: &Effect,
    alone: bool,
    c: &mut Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    match e {
        Effect::Counter(s, d) => counter(s, *d, alone, c, t),
        Effect::CounterWhen { on, to, when } => counter_when(on, *to, when, alone, c, t),
        _ => Ok(()),
    }
}

/// Compiles `Counter(s, d)`: each spell countered goes to `d` (CR 701.6a, 614.6); the graveyard,
/// where the rules put it, is not written.
pub(super) fn counter(
    s: &ObjSet,
    d: Destination,
    alone: bool,
    c: &mut Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    if t.this_way.read()
        && !alone
        && d != Destination::Graveyard
        && let ObjSet::One(o) = s
    {
        return counter_tracked(*o, d, None, c, t);
    }
    let Some(to) = counter_to(d, c)? else {
        return super::each_obj(s, alone, true, t, c, |o| format!("COUNTER {o}"));
    };
    super::each_obj(s, alone, true, t, c, |o| format!("COUNTER {o}, #{to}"))
}

/// The destination operand of `COUNTER` for `d` (`None` for the default graveyard).
fn counter_to(d: Destination, c: &mut Compiled) -> Result<Option<u16>, Refusal> {
    match d {
        Destination::Graveyard => Ok(None),
        Destination::Exile | Destination::Hand => Ok(Some(set_zone(d)?.0)),
        Destination::LibraryTop | Destination::LibraryBottom => {
            c.library = true;
            Ok(Some(set_zone(d)?.0))
        }
        _ => Err("compile:counter destination".into()),
    }
}

/// Emits `COUNTER` on `obj` to `to`, optionally gated by `when` (CR 701.6a, 614.6).
fn emit_counter_to(
    obj: &str,
    to: u16,
    when: Option<&Filter>,
    c: &mut Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    let Some(when) = when.filter(|_| !crate::toggle::on("counter-dest-when-ignored")) else {
        t.lines.push(format!("COUNTER {obj}, #{to}"));
        return Ok(());
    };
    let fid = super::filter_ref(c, when, t)?;
    let mark = t.next;
    let cond = t.reg()?;
    t.lines.push(format!("TEST r{cond}, {fid}, {obj}"));
    let jump = t.lines.len();
    t.lines.push(String::new());
    t.lines.push(format!("COUNTER {obj}"));
    let skip = t.lines.len();
    t.lines.push(String::new());
    let then = t.pc();
    t.lines.push(format!("COUNTER {obj}, #{to}"));
    let end = t.pc();
    t.lines[jump] = format!("JUMP_IF r{cond}, #{then}");
    t.lines[skip] = format!("JUMP #{end}");
    t.release(mark, c);
    Ok(())
}

/// Compiles a single-spell `COUNTER` whose result is read by a later instruction (e.g.
/// `PlayGrant` over `InZone(Exile, Moved(at))`, CR 400.7, 614.6, 701.6a): records the new object
/// in a set only when the spell was actually countered AND `when` (if any) matched so this effect
/// itself redirected it (never when another replacement effect exiled a non-matching spell).
fn counter_tracked(
    o: ObjRef,
    d: Destination,
    when: Option<&Filter>,
    c: &mut Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    let Some(to) = counter_to(d, c)? else {
        return Err("compile:counter destination".into());
    };
    let obj = super::resolve_obj(o, t)?;
    let s = super::sacrifice::free_set_past_library(t, "kept counter")?;
    let mark = t.next;
    let n = t.reg()?;
    t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
    if let Some(when) = when.filter(|_| !crate::toggle::on("counter-dest-when-ignored")) {
        let fid = super::filter_ref(c, when, t)?;
        let cond = t.reg()?;
        t.lines.push(format!("TEST r{cond}, {fid}, {obj}"));
        let jump = t.lines.len();
        t.lines.push(String::new());
        t.lines.push(format!("COUNTER {obj}"));
        let done = t.lines.len();
        t.lines.push(String::new());
        let then = t.pc();
        t.lines.push(format!("SET_ADD s{s}, {obj}, #0"));
        t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
        t.lines.push(format!("COUNTER {obj}, #{to}"));
        let left = t.reg()?;
        t.lines.push(format!("COUNT_SET r{left}, s{s}, #0"));
        t.lines.push(format!("SUB r{n}, r{n}, r{left}"));
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        let skip = t.lines.len();
        t.lines.push(String::new());
        t.lines.push(format!("SET_ADD s{s}, {obj}, #0"));
        let end = t.pc();
        t.lines[jump] = format!("JUMP_IF r{cond}, #{then}");
        t.lines[done] = format!("JUMP #{end}");
        t.lines[skip] = format!("JUMP_IF_NOT r{n}, #{end}");
    } else {
        t.lines.push(format!("SET_ADD s{s}, {obj}, #0"));
        t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
        t.lines.push(format!("COUNTER {obj}, #{to}"));
        let left = t.reg()?;
        t.lines.push(format!("COUNT_SET r{left}, s{s}, #0"));
        t.lines.push(format!("SUB r{n}, r{n}, r{left}"));
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        let skip = t.lines.len();
        t.lines.push(String::new());
        t.lines.push(format!("SET_ADD s{s}, {obj}, #0"));
        let end = t.pc();
        t.lines[skip] = format!("JUMP_IF_NOT r{n}, #{end}");
    }
    t.release(mark, c);
    super::results::leave(t, t.this_way.at, super::results::Place::Set(s));
    Ok(())
}

/// Compiles `CounterWhen { on, to, when }`: counters a single spell, redirecting to `to` only
/// when it matches `when` (CR 701.6a, 614.6).
pub(super) fn counter_when(
    s: &ObjSet,
    d: Destination,
    when: &Filter,
    alone: bool,
    c: &mut Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    if alone {
        return Err("compile:counter destination".into());
    }
    let ObjSet::One(o) = s else {
        return Err("compile:counter destination".into());
    };
    if t.this_way.read() && d != Destination::Graveyard {
        return counter_tracked(*o, d, Some(when), c, t);
    }
    let Some(to) = counter_to(d, c)? else {
        return counter(s, d, alone, c, t);
    };
    let obj = super::resolve_obj(*o, t)?;
    emit_counter_to(&obj, to, Some(when), c, t)
}

/// The routine text of a move to `d`, `{o}` standing for the moved object.
pub(super) fn move_op(d: Destination, c: &mut Compiled) -> Result<String, Refusal> {
    Ok(match d {
        Destination::Exile => "EXILE {o}".into(),
        Destination::Hand => "MOVE {o}, #1, #0".into(),
        Destination::Graveyard => "MOVE {o}, #3, #0".into(),
        // Scoped wrong compile (CR 408.1): to its owner's hand.
        Destination::CommandZone if crate::toggle::on("command-zone-is-hand") => {
            "MOVE {o}, #1, #0".into()
        }
        Destination::CommandZone => "MOVE {o}, #6, #0".into(),
        // One object alone has no order to pick.
        Destination::LibraryTop | Destination::LibraryTopYourOrder => {
            c.library = true;
            "MOVE {o}, #0, #0".into()
        }
        Destination::LibraryBottom => {
            c.library = true;
            "MOVE {o}, #256, #0".into()
        }
        Destination::LibraryFromTop(n) => {
            c.library = true;
            format!("MOVE {{o}}, #{}, #0", from_top(n)?)
        }
        // A move into the shuffled library is [`shuffled`]'s: one move and a
        // shuffle of the library, never a lone op.
        Destination::LibraryShuffled => return Err("compile:shuffled library move".into()),
        // One object's own routine ([`super::top_or_bottom`]), never a lone op.
        Destination::LibraryTopOrBottom | Destination::LibraryTopOrBottomYours => {
            return Err("compile:top or bottom move".into());
        }
        // [`line`] writes it, with the register of the number.
        Destination::LibraryBeneath(_) => return Err("compile:beneath a number of cards".into()),
        // Random-order bottom placement requires `MOVE_SET` (`mill_this_way::move_matching`).
        Destination::LibraryBottomRandom => return Err("compile:random bottom move".into()),
        // Only `ChooseCards` names it ([`super::put_from_hand`]), never a lone move.
        Destination::BattlefieldAttached(_) | Destination::BattlefieldYours => {
            return Err("compile:attached battlefield move".into());
        }
        // A whole hand ([`face_down`]) and the take of a look (`m1p_look`) name it.
        Destination::ExileFaceDown | Destination::ExilePileShuffled => {
            return Err("compile:face-down exile move".into());
        }
    })
}

/// The `MOVE_SET` operands of a move to `d`: the zone operand and the cause
/// (exile has its own, CR 701.13). `MOVE_SET` places only on top or at the
/// bottom, so any other destination refuses.
pub(super) fn set_zone(d: Destination) -> Result<(u16, u8), Refusal> {
    Ok(match d {
        Destination::Exile => (5, 3),
        Destination::ExileFaceDown | Destination::ExilePileShuffled => {
            (5 | super::library::EXILE_FACE_DOWN, 3)
        }
        Destination::Hand => (1, 0),
        Destination::Graveyard => (3, 0),
        Destination::CommandZone => (6, 0),
        Destination::LibraryTop | Destination::LibraryTopYourOrder => (0, 0),
        Destination::LibraryBottom => (256, 0),
        Destination::LibraryBottomRandom => (1024, 0),
        Destination::LibraryFromTop(_)
        | Destination::LibraryShuffled
        | Destination::LibraryTopOrBottom
        | Destination::LibraryTopOrBottomYours
        | Destination::LibraryBeneath(_)
        | Destination::BattlefieldAttached(_)
        | Destination::BattlefieldYours => {
            return Err(super::sacrifice::THIS_WAY.into());
        }
    })
}

/// The position code of "shuffled in" (gx-core `exec::codes::position`).
const SHUFFLED_IN: u16 = 2;

/// Sentinel entries in [`super::Text::after_batch`] for multi-seat deferred
/// shuffles (`PlayerSet::All` and `PlayerSet::Opponents(You)`).
const SHUFFLE_ALL: &str = "@ALL";
const SHUFFLE_OPP: &str = "@OPP";

/// Whether `f` conjunctively requires `Owner(Relation::You)` (CR 108.3:
/// an object's owner never changes, so any legal target satisfying `f` is
/// owned by `ctx.controller`).
fn filter_owner_is_you(f: &Filter) -> bool {
    match f {
        Filter::Owner(Relation::You) => true,
        Filter::AllOf(parts) => parts.iter().any(filter_owner_is_you),
        _ => false,
    }
}

/// The target `k` whose player `f` conjunctively requires as the owner
/// (`Owner(Relation::TargetPlayer(k))`, CR 108.3, 115.1): every legal target of
/// `f` is owned by the player chosen as target `k`, so that target's seat register
/// is the owner.
pub(super) fn filter_owner_target(f: &Filter) -> Option<u8> {
    match f {
        Filter::Owner(Relation::TargetPlayer(k)) => Some(*k),
        Filter::AllOf(parts) => parts.iter().find_map(filter_owner_target),
        _ => None,
    }
}

/// Whether target `i` is a card of the controller's own cards (see
/// [`filter_owner_is_you`]).
pub(super) fn owner_is_you(i: u8, t: &super::Text<'_>) -> bool {
    t.targets
        .get(usize::from(i))
        .is_some_and(|spec| filter_owner_is_you(&spec.filter))
}

/// Whether `p` refers to a seat register bound by an enclosing `FOR_EACH_SEAT`
/// loop (dead once `NEXT` exits).
fn is_loop_bound(p: &PlayerRef, t: &super::Text<'_>) -> bool {
    match p {
        PlayerRef::Bound(_) => true,
        PlayerRef::Target(r) => t.bound.iter().any(|&(_, reg)| reg == *r),
        _ => false,
    }
}

/// Whether `s` reads cards from a library.
pub(super) fn set_reads_library(s: &ObjSet) -> bool {
    match s {
        ObjSet::Zone {
            zone: Zone::Library,
            ..
        } => true,
        ObjSet::Union(v) => v.iter().any(set_reads_library),
        _ => false,
    }
}

/// Whether `e` reads or moves cards of a library in a way whose result
/// depends on library order (CR 701.24a, 701.24g).
pub(super) fn reads_or_moves_library(e: &Effect) -> bool {
    match e {
        Effect::Draw(..) | Effect::Mill(..) | Effect::Library(_) | Effect::Explore(_) => true,
        Effect::KeywordAct(a) => matches!(**a, gx_ir::effect::KeywordAct::Connive(..)),
        Effect::Move(s, d) => {
            matches!(
                d,
                Destination::LibraryTop
                    | Destination::LibraryBottom
                    | Destination::LibraryBottomRandom
                    | Destination::LibraryFromTop(_)
            ) || set_reads_library(s)
        }
        _ => false,
    }
}

/// Records `seat` for a deferred `SHUFFLE` after the enclosing `BATCH_CLOSE`,
/// deduplicating identical seat operands statically (CR 701.24c).
fn defer_shuffle(seat: String, t: &mut super::Text<'_>) {
    if !t.after_batch.contains(&seat) {
        t.after_batch.push(seat);
    }
}

/// Records a deferred `SHUFFLE` of every seat (`all`) or of every opponent of
/// the controller, after the enclosing `BATCH_CLOSE`.
pub(super) fn defer_all_seats(all: bool, t: &mut super::Text<'_>) {
    defer_shuffle(if all { SHUFFLE_ALL } else { SHUFFLE_OPP }.into(), t);
}

/// Defers a library instruction's `SHUFFLE` of `p` inside a simultaneous
/// batch to after its `BATCH_CLOSE` (exec `NeedsFlush`); a loop-bound seat
/// is dead by then and refuses by name.
pub(super) fn defer_player_shuffle(p: &PlayerSet, t: &mut super::Text<'_>) -> Result<(), Refusal> {
    let loop_bound = |r: &PlayerRef| is_loop_bound(r, t);
    let seat = match p {
        PlayerSet::One(r) if !loop_bound(r) => super::player(r, t)?,
        PlayerSet::All => SHUFFLE_ALL.into(),
        PlayerSet::Opponents(PlayerRef::You) => SHUFFLE_OPP.into(),
        _ => return Err("engine:shuffle of a loop-bound library inside a batch".into()),
    };
    defer_shuffle(seat, t);
    Ok(())
}

/// Emits every deferred `SHUFFLE` queued during a simultaneous batch right
/// after its `BATCH_CLOSE` (CR 701.24a, 701.24c), deduplicating distinct seat
/// operands that resolve to the same seat at runtime.
pub(super) fn flush_after_batch(t: &mut super::Text<'_>) -> Result<(), Refusal> {
    if t.after_batch.is_empty() {
        return Ok(());
    }
    if crate::toggle::on("batched-shuffle-dropped") {
        t.after_batch.clear();
        return Ok(());
    }
    let seats = core::mem::take(&mut t.after_batch);
    let mut singles = Vec::new();
    let mut scratch: Option<(u8, bool)> = None;
    for seat in seats {
        match seat.as_str() {
            SHUFFLE_ALL => {
                super::each_seat(&PlayerSet::All, true, t, |p| format!("SHUFFLE {p}"))?;
            }
            SHUFFLE_OPP => {
                super::each_seat(&PlayerSet::Opponents(PlayerRef::You), true, t, |p| {
                    format!("SHUFFLE {p}")
                })?;
            }
            _ => {
                let mut skips = Vec::new();
                if !singles.is_empty() {
                    let k = match scratch {
                        Some((k, _)) => k,
                        None => {
                            let pair = match t.arm_regs[0] {
                                Some(r) => (r, false),
                                None => (t.reg()?, true),
                            };
                            scratch = Some(pair);
                            pair.0
                        }
                    };
                    for prev in &singles {
                        t.lines.push(format!("EQ r{k}, {seat}, {prev}"));
                        skips.push(super::skip_hole(&mut t.lines, k, true));
                    }
                }
                t.lines.push(format!("SHUFFLE {seat}"));
                let after = t.lines.len();
                super::patch_skips(&mut t.lines, &skips, after);
                singles.push(seat);
            }
        }
    }
    if let Some((k, true)) = scratch
        && k + 1 == t.next
    {
        t.next = k;
    }
    Ok(())
}

/// "Shuffle `s` into its owners' libraries" (CR 701.24a): each object on top
/// of its owner's library, then each of those libraries shuffled once. The
/// owner of one object is read before it moves, so the library is shuffled
/// even when the object is gone or went elsewhere (CR 701.24c). Inside a
/// simultaneous batch (`alone`), the moves stay inside the batch and each
/// `SHUFFLE` is deferred to [`flush_after_batch`] right after `BATCH_CLOSE`
/// (exec `NeedsFlush`). A set of the cards in a hand, graveyard or library of
/// named players, whose owners are those players (CR 400.3), shuffles each of
/// their libraries even when the set is empty (CR 701.24d); any other set
/// (permanents, several owners, a union) refuses by name.
pub(super) fn shuffled(
    s: &ObjSet,
    alone: bool,
    t: &mut super::Text<'_>,
    c: &mut Compiled,
) -> Result<(), Refusal> {
    c.library = true;
    let top = |o: &str| format!("MOVE {o}, #0, #0");
    match s {
        ObjSet::One(o) => {
            let before = t.next;
            let owner = match o {
                ObjRef::Target(i)
                    if t.targets
                        .get(usize::from(*i))
                        .is_some_and(|spec| filter_owner_is_you(&spec.filter)) =>
                {
                    "ctx.controller".into()
                }
                // CR 108.3: a card of "target player's graveyard" is that player's.
                ObjRef::Target(i)
                    if t.targets
                        .get(usize::from(*i))
                        .and_then(|spec| filter_owner_target(&spec.filter))
                        .is_some() =>
                {
                    let k = t
                        .targets
                        .get(usize::from(*i))
                        .and_then(|s| filter_owner_target(&s.filter));
                    format!("r{}", k.unwrap_or(0))
                }
                _ => super::player(&PlayerRef::OwnerOf(*o), t)?,
            };
            let after_owner = t.next;
            super::each_obj(s, alone, true, t, c, top)?;
            if alone {
                defer_shuffle(owner, t);
            } else {
                t.lines.push(format!("SHUFFLE {owner}"));
                if t.next == after_owner && after_owner > before {
                    t.next = before;
                }
            }
            Ok(())
        }
        ObjSet::Zone {
            zone: Zone::Hand | Zone::Graveyard | Zone::Library,
            players: Some(owners),
            ..
        } => {
            if alone {
                let deferred = match owners {
                    PlayerSet::One(p) if is_loop_bound(p, t) => {
                        return Err("engine:shuffle of a loop-bound library inside a batch".into());
                    }
                    PlayerSet::One(p) => super::player(p, t)?,
                    PlayerSet::All => SHUFFLE_ALL.into(),
                    PlayerSet::Opponents(PlayerRef::You) => SHUFFLE_OPP.into(),
                    PlayerSet::Opponents(p) if is_loop_bound(p, t) => {
                        return Err("engine:shuffle of a loop-bound library inside a batch".into());
                    }
                    PlayerSet::Opponents(_) | PlayerSet::OpponentsExcept(_) => {
                        return Err("engine:opponents of another player".into());
                    }
                };
                super::each_obj(s, alone, true, t, c, top)?;
                defer_shuffle(deferred, t);
                return Ok(());
            }
            if crate::toggle::on("shuffled-set-shuffles-per-card") {
                let op = format!("MOVE {{o}}, #{}, #0", SHUFFLED_IN << 8);
                return super::each_obj(s, alone, true, t, c, |o| op.replace("{o}", o));
            }
            super::each_obj(s, alone, true, t, c, top)?;
            super::each_seat(owners, true, t, |p| format!("SHUFFLE {p}"))
        }
        // CR 601.2c: a run word's picks are read only as a gathered set (`word`), so the
        // body is compiled again with the word gathered.
        ObjSet::RunWord => Err("compile:one object as a set".into()),
        _ => Err("engine:shuffle a set of several owners into libraries".into()),
    }
}

/// The `zone` operand of "`n`th from the top of its owner's library": the
/// library's zone code 0, and `n - 1` cards above it (CR 401.7).
pub(super) fn from_top(n: u8) -> Result<u16, Refusal> {
    if !(2..=128).contains(&n) {
        return Err(format!("engine:library position {n}"));
    }
    if crate::toggle::on("library-from-top-is-top") {
        return Ok(0);
    }
    Ok((FROM_TOP | u16::from(n - 1)) << 8)
}

/// Whether a `Move` destination returns its object to the battlefield: only
/// `BattlefieldAttached` does. A read after such a return must follow the object, which the
/// copy cannot do (CR 608.2h), so `line` refuses it. The match is exhaustive,
/// no wildcard: a new `Destination` cannot compile without choosing.
pub(super) const fn returns_to_battlefield(d: Destination) -> bool {
    match d {
        Destination::Exile
        | Destination::Hand
        | Destination::Graveyard
        | Destination::LibraryTop
        | Destination::LibraryBottom
        | Destination::LibraryBottomRandom
        | Destination::LibraryFromTop(_)
        | Destination::LibraryShuffled
        | Destination::LibraryTopOrBottom
        | Destination::LibraryTopOrBottomYours
        | Destination::LibraryBeneath(_)
        | Destination::LibraryTopYourOrder
        | Destination::CommandZone
        | Destination::ExileFaceDown
        | Destination::ExilePileShuffled => false,
        Destination::BattlefieldAttached(_) | Destination::BattlefieldYours => true,
    }
}
