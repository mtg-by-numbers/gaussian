//! `gx-core::control::activate::question`: a seat's mana abilities, and an activation's own cost,
//! read into a question for the payment judge (CR 602.2b, 605.3a, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

mod counted;
mod differ;

pub(in crate::control) use counted::lasting;

use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::spec::facet;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::part::Does;
use gx_prog::spell::{Ability, Leg, Pips, Timing, leg};
use gx_prog::spell_legs;
use gx_prog::touch::Touch;
use gx_state::event::{EventKind, mana as unit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::ce;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::super::cast::{convoke, question::help};
use super::super::question::hand::{Hand, mark};
use super::super::question::steady::{self, conditional, reads_counters};
use super::super::question::{
    Asked, Skip, Want, Without, begin, condition, finish, given, holding, how, left, mixed,
    passive, stays_put, turn,
};
use super::super::{FrameKind, admit};
use super::costs::{self, pick, tap};
use super::potential::{chosen_ty, each as units, own_ops, ways, yield_chosen, yield_raw};
use super::{Ctx, FrameRef, GameStore, SLOT_WORDS, StepError};
use super::{ability_of, each, flex, frame_ability, mana_mask, try_ready};
use crate::judge::{Fee, How, NO_LIMIT, OBJS, Take, Use, Yield};
use crate::mana;

pub(in crate::control) mod after;
pub(in crate::control) use after::puts_any;
pub(super) use after::{Ends, buries, ends, puts};
pub(super) mod comes;
pub(super) mod exact;
pub(in crate::control) mod fall;
pub(in crate::control) mod freed;
mod marks;
pub(in crate::control) mod most;
pub(in crate::control) mod yard;

/// The own cost of the activation in frame `f`, at its mana window: nothing of it is paid yet.
pub(in crate::control) fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    a: &mut Asked,
) -> Result<(), Skip> {
    let ab = frame_ability(cx, f).ok_or(Skip::Frame)?;
    if a.without == Without::Nothing && ab.mana && paid_mana(cx, f).is_none() {
        return Err(Skip::Frame);
    }
    for i in 0..ab.costs.len() {
        let life = flex::life_at(cx, f, &ab, i);
        a.owes_life(life);
    }
    let mut who = costs::who(cx, f, &ab);
    if cx.read(f.at as usize + super::FLAGS, 1) as u8 & super::flag::COST_ONLY == 0 {
        let src = cx.read(f.at as usize + super::OBJ, 4) as u32;
        a.gone = costs::gone(cx, ObjRef::from_u32(src));
    }
    if who.2 && costs::could_tap_own(&ab) {
        (a.beside, who.2) = (!a.beside, !a.beside);
    }
    // CR 107.3a: with the X announced, or the one supposed for it.
    super::xcost::at_costs(cx, f, &ab, |cx, ab| own(cx, who, ab, a))?;
    match convoke::tap_pay_face(cx, f)? {
        Some(tp) => help(cx, who.0, (who.1, tp), a),
        None => Ok(()),
    }
}

/// The payment of `ab` before it is begun, `who` its source and who activates it: its own cost, and
/// `total` with the restricted mana it admits.
pub(super) fn before<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: pick::Who,
    ab: &Ability<'_>,
    (total, admit): (Pips, u128),
) -> Result<Asked, Skip> {
    let mut a = Asked::new();
    begin(cx, who.0, &mut a)?;
    a.set_total(total, admit);
    own(cx, who, ab, &mut a)?;
    finish(cx, who.0, None, &mut a)?;
    Ok(a)
}

/// The mana ability that frame `f` pays for and its permanent, when it was begun with priority. One
/// begun inside another payment is not asked about: what is left for the other is not in the
/// question (CR 601.2g, 605.3a).
pub(in crate::control) fn paid_mana<
    'p,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
) -> Option<(u16, Ability<'p>)> {
    cx.frame(f.below)
        .filter(|p| f.kind == FrameKind::Activate && p.kind == FrameKind::Priority)?;
    let ab = frame_ability(cx, f).filter(|ab| ab.mana)?;
    let slot = costs::payer(cx, f).1;
    Some((slot, ab))
}

/// Leaves out of `a` what the window of mana ability `ab` of the permanent in `slot` does not list
/// (CR 601.2g, 605.3a): that permanent's own abilities that cost mana and leave it as it is
/// ([`super::afford::fed`]), those that take it where the window keeps it ([`costs::Outer`],
/// CR 118.3; `ab` itself can be one), and all of them when its own `{T}` still has to tap it
/// (`Bar::bars`). Nor may another ability take it there.
pub(in crate::control) fn apart(a: &mut Asked, slot: u16, ab: &Ability<'_>) {
    let me = a.slots().iter().position(|&s| s == slot);
    let outer = costs::Outer::source(ab, slot);
    let keeps = |how| outer.is_some_and(|o| o.refuses(slot.into(), how == How::Tap));
    // Engine point (wrong): the ability is mana for its own cost.
    let itself = !gx_state::mutant::on("paid-mana-ability-counted-for-itself");
    a.without(|u| {
        let stays = !u.tap && !u.leaves;
        Some(usize::from(u.obj)) == me
            && (ab.tap || u.fee != 0 && stays || u.leaves && itself && keeps(How::Leave))
    });
    a.keeps(slot, keeps);
}

/// What the cost of `ab` takes besides mana.
pub(super) fn own<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: pick::Who,
    ab: &Ability<'_>,
    a: &mut Asked,
) -> Result<(), Skip> {
    let me = Take {
        from: itself(cx, who.1, a)?,
        n: 1,
        how: How::Tap,
    };
    if ab.tap {
        a.add_own(me)?;
    }
    // CR 400.7, 118.3: a card that a mana ability put into the graveyard is not the permanent that the cost exiles.
    // Engine point (wrong): it pays all the same.
    if a.gone
        && costs::needs_source(ab)
        && !gx_state::mutant::on("card-given-up-pays-as-the-source")
    {
        a.add_own(Take { from: 0, ..me })?;
    }
    if needs_in_place(ab) {
        // Engine point (wrong): it is gone once that is paid, so conditions and counts that read it end.
        if !ab.tap && gx_state::mutant::on("counter-cost-source-leaves") {
            a.add_own(Take {
                how: How::Leave,
                ..me
            })?;
        } else {
            a.stays = me.from;
        }
    }
    if costs::needs_self(ab)
        && costs::Outer::source(ab, who.1).is_some_and(|o| o.to_tap().is_none())
    {
        a.kept = me.from;
    }
    let s = cx.g.regions().slots.get(usize::from(who.1));
    let away = if s.is_some_and(|s| s.zone == zone::graveyard(usize::from(who.0))) {
        How::Yard
    } else {
        How::Exile
    };
    for l in ab.costs {
        match l.kind {
            leg::SACRIFICE_SELF => a.add_own(Take {
                how: How::Leave,
                ..me
            })?,
            spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE | spell_legs::MOVE_SELF_BOTTOM => {
                a.add_itself(Take { how: away, ..me })?
            }
            leg::LIFE => a.owes_life(l.n),
            // Their mana is in the total, their life taken by the caller (CR 107.4f).
            leg::FLEX_PIP => {}
            _ if left_out(cx, who.1, l, a)? => {}
            leg::REMOVE_COUNTERS_SELF => marks::own(l, me.from, a),
            // CR 122.8, 601.2h: it takes what is there once the mana is made, none included.
            _ if spell_legs::takes_all_counters(l) => {}
            _ if passive(l) => {}
            _ => others(cx, who, l, a)?,
        }
    }
    Ok(())
}

/// Whether the cost of `ab` taps its source, puts counters on it or removes some, and leaves it where it is: that is
/// done once the mana is paid, so nothing gives the source up before (CR 118.3).
fn needs_in_place(ab: &Ability<'_>) -> bool {
    !costs::removes_self(ab) && (ab.tap || costs::needs_self(ab))
}

/// The source of a cost in `slot`, as the bit of `a`'s objects.
fn itself<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    a: &mut Asked,
) -> Result<u32, Skip> {
    // CR 118.12: a cost that an instruction makes may be left without its source.
    if a.without != Without::Nothing && cx.g.regions().slots.get(usize::from(slot)).is_none() {
        return Ok(0);
    }
    Ok(1 << a.obj(slot)?)
}

/// What the part `l` of a cost takes of other objects.
fn others<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: pick::Who,
    l: &Leg,
    a: &mut Asked,
) -> Result<(), Skip> {
    match l.kind {
        // CR 701.9b, 601.2h: which card it is shows after the mana is made: any that fits will do.
        leg::DISCARD_RANDOM => {
            let l = Leg {
                kind: leg::DISCARD,
                ..*l
            };
            let t = take(cx, who, &l, How::Leave, a)?;
            a.add_own(t)
        }
        k if mixed::field(k).is_some() => {
            // Of a forage any graveyard card will do, whatever the permanent has to be.
            let picks = if k == spell_legs::CRAFT_EXILE {
                How::Yard
            } else {
                How::Leave
            };
            let t = take(cx, who, l, picks, a)?;
            let yard = zone::graveyard(usize::from(who.0));
            let slots = cx.g.regions().slots;
            let there = |s: u16| slots.get(usize::from(s)).is_some_and(|s| s.zone == yard);
            a.add_mixed(k, t, a.bits(there))
        }
        _ if l.part().joint() || l.part().uncounts() => {
            cx.pull(gx_view::derive::ViewId::Chars)?;
            let fits = costs::fit_set(cx, l, who);
            a.add_sum(cx, (who.0, who.1, l), &fits)
        }
        _ if a.packed && stays_put(l.kind) => {
            let now = take(cx, who, l, How::Tap, a)?.from;
            let then = if l.part().does == Does::Untap {
                let tap = Leg {
                    kind: leg::TAP_UNTAPPED,
                    ..*l
                };
                let from = take(cx, who, &tap, How::Tap, a)?.from;
                // It has to fit once it is tapped (CR 614.17b).
                let (.., gone, _) = who;
                let fits =
                    |s: u16| pick::fits(cx, l, (who.0, who.1, who.2, gone, Some(s)), s.into());
                from & a.bits(fits)
            } else {
                0
            };
            a.add_near(l, (now, then))
        }
        k => {
            let how = how(k).ok_or(Skip::Leg(k))?;
            let t = take(cx, who, l, how, a)?;
            a.add_own(t)
        }
    }
}

/// Whether the question goes without the part `l` of the cost of the ability of `slot` ([`Without`]). The
/// one that taps what the source is attached to is in it all the same.
fn left_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    l: &Leg,
    a: &mut Asked,
) -> Result<bool, Skip> {
    if a.without == Without::Nothing {
        return Ok(false);
    }
    if l.kind == spell_legs::TAP_HOST {
        let host = costs::host(cx, slot).ok_or(Skip::Frame)?;
        let from = 1 << a.obj(host)?;
        a.add_own(Take {
            from,
            n: 1,
            how: How::Tap,
        })?;
        return Ok(true);
    }
    let read = matches!(l.kind, leg::DISCARD_RANDOM | leg::REMOVE_COUNTERS_SELF)
        || mixed::field(l.kind).is_some()
        || l.part().joint();
    Ok(a.without == Without::Others || how(l.kind).is_none() && !read)
}

/// The objects leg `l` may take.
fn take<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: pick::Who,
    l: &Leg,
    how: How,
    a: &mut Asked,
) -> Result<Take, Skip> {
    let (mut from, mut room) = (0u32, Ok(()));
    pick::each_unordered(cx, l, who, |slot| {
        match a.obj(slot) {
            Ok(i) => from |= 1 << i,
            Err(e) => room = Err(e),
        }
        room.is_ok()
    });
    room?;
    if how == How::Yard {
        a.picks(&l.filter, false);
    }
    a.reads(l);
    Ok(Take {
        from,
        n: u8::try_from(l.picks()).map_err(|_| Skip::Room)?,
        how,
    })
}

/// What the cost of the mana ability `ab`, which `who` pays, can still take, beside the one object
/// that is picked for its part `picked`.
pub(super) fn in_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: pick::Who,
    ab: &Ability<'_>,
    picked: Option<&Leg>,
) -> Hand {
    let mut hand = Hand {
        does: ab.changes(),
        ..Hand::NOTHING
    };
    let one = picked.filter(|l| l.n == 1);
    let one = one.and_then(|p| ab.costs.iter().position(|l| l == p));
    for (i, l) in ab.costs.iter().enumerate() {
        match (l.kind, how(l.kind)) {
            (leg::SACRIFICE_SELF, _) => {
                mark(&mut hand.leaves, who.1);
                hand.buries = true;
            }
            (
                spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_EXILE | spell_legs::MOVE_SELF_BOTTOM,
                _,
            ) => {
                mark(&mut hand.leaves, who.1);
            }
            (leg::LIFE, _) | (_, Some(How::Tap)) => {}
            (k, Some(how)) if k != leg::MOVE => {
                hand.buries |= how == How::Leave;
                if one == Some(i) {
                    continue;
                }
                pick::each_unordered(cx, l, who, |slot| {
                    mark(&mut hand.leaves, slot);
                    true
                });
            }
            (k, None) if passive(l) && !counted(k) => {}
            _ => hand.helps = true,
        }
    }
    // The ability itself could give life: the question does not hold that.
    let hurts = |o: &Op| lost(*o, ab.effect.consts).is_some();
    if ab.effect.ops.iter().any(hurts) && gains(cx, (who.0, who.1), ab) != Some(0) {
        hand.helps = true;
    }
    // A counter it puts on its source could help another ability.
    hand.helps |= after::puts(ab);
    hand
}

/// Whether a cost part of kind `k` puts counters on its source or removes some.
const fn counted(k: u8) -> bool {
    matches!(k, leg::ADD_COUNTERS_SELF | leg::REMOVE_COUNTERS_SELF)
}

/// Engine point (wrong): an amount that counts the board, or a graveyard ([`yard`]), is never read.
#[inline(always)]
fn unread() -> bool {
    gx_state::mutant::on("judge-count-unread")
}

/// The mana abilities `seat` can activate now. One whose amount counts the board is in the question
/// for the amount now when nothing else is left out of it, and nothing in it or in the cost in hand
/// ([`Asked::moves`]) changes that count ([`counted`]); else for the least that count can become,
/// and the question says that it can be more.
pub(in crate::control) fn sources<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
) -> Result<(), Skip> {
    let before = *a;
    let any = gather(cx, seat, a, None)? && a.left & left::AMOUNT != 0;
    if !any || unread() {
        return Ok(());
    }
    // A condition that no payment changes changes no count.
    let some = conditional(cx, seat);
    let board = !a.moves && (!some || steady::stays(cx, seat, a));
    // First with every amount that is what it is now ([`exact`]), where nothing in the question
    // could change one; where something could, once more without those.
    // Engine point (wrong): a size or a condition that no payment changes is not read.
    let now = board && !a.in_hand && !gx_state::mutant::on("judge-size-unread");
    if now && counting(cx, seat, (&before, true, true), a, some)? {
        return Ok(());
    }
    if counting(cx, seat, (&before, board, false), a, some && board)? {
        return Ok(());
    }
    counting(cx, seat, (&before, false, false), a, false).map(|_| ())
}

/// Reads the mana abilities of `seat` after `before` into `a`, those that count the board too where
/// that may be, and with `now` each amount as it is now ([`exact`]). `false`, and `a` is as it was,
/// where one of these could change and is to be read another way; `some`: there are conditions, which
/// a payment could change with what is read here.
fn counting<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (before, board, now): (&Asked, bool, bool),
    a: &mut Asked,
    some: bool,
) -> Result<bool, Skip> {
    // Where the mana of different colours cannot be held beside the rest, the rest is read alone.
    for split in [true, false] {
        let mut new = counted::Reads::new(board, leaving(a), split);
        new.now = now;
        let (mut b, mut reads) = (*before, new);
        let mut read = gather(cx, seat, &mut b, Some(&mut reads));
        let gone = leaving(&b);
        // Engine point (wrong): what a source of different colours gives up stays in a count.
        let forgets = gx_state::mutant::on("judge-colours-given-up-uncounted");
        if b.apart() && read.is_ok() && !reads.holds(&gone) && !forgets {
            (b, reads) = (*before, new);
            reads.wide = Some(gone);
            read = gather(cx, seat, &mut b, Some(&mut reads));
        }
        if moved(cx, seat, (&reads, some), &b) {
            return Ok(false);
        }
        // Too many abilities to hold is no reason to leave out the question without them.
        if matches!(read, Ok(true)) {
            let stays = board && reads.stay(gives_up(&b));
            let whole = stays && b.left == 0;
            // Engine point (wrong): what leaves is taken to change every count.
            let doubt = b.varies || gx_state::mutant::on("judge-count-in-doubt");
            // Mana of different colours counts nothing: whatever leaves, it is what it is.
            if whole || !reads.any || least(cx, seat, &reads, &b)? {
                // A count that is the same without all that could leave is whole too.
                let stays = stays || board && reads.stay(false) && !doubt;
                let whole = stays && b.left == 0;
                read_as(&mut b, stays, whole);
                *a = b;
                a.counts = board && reads.any;
                break;
            }
        }
        if !b.apart() {
            break;
        }
    }
    Ok(true)
}

/// Whether an amount in `b` could change while it is paid: one read as it is now, or with `some` one
/// beside a condition that this payment could change.
fn moved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (reads, some): (&counted::Reads, bool),
    b: &Asked,
) -> bool {
    !reads.is_now(b) || some && !steady::stays(cx, seat, b)
}

/// Notes what the amounts in `b` are worth: `whole`, or the least they can become. Where they stay as
/// they are and nothing else is left out, only what counts a graveyard can still be missing: that
/// changes none of the rest ([`yard`]).
fn read_as(b: &mut Asked, stays: bool, whole: bool) {
    b.blind |= !stays || b.left & !left::AMOUNT != 0;
    b.left |= if whole { 0 } else { left::AMOUNT };
}

/// Whether the amounts in `a` are the least that each can become: what `reads` leaves out of every
/// count is all that a payment can take away, and nothing else changes with that (CR 611.3b).
fn least<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    reads: &counted::Reads,
    a: &Asked,
) -> Result<bool, Skip> {
    let gone = leaving(a);
    if !reads.least(&gone) {
        return Ok(false);
    }
    if !reads.board || gone == [0; SLOT_WORDS] {
        return Ok(true);
    }
    let holding = holding(cx, seat, given::Told::default())?;
    Ok(gone.iter().zip(&holding).all(|(g, h)| g & h == 0))
}

/// Whether the amount of a mana ability `ab` is counted or depends on a condition.
pub(in crate::control) fn counts(ab: &Ability<'_>) -> bool {
    counted::is(ab)
}

/// Whether a cost takes something away with `t`, more than taps it.
fn away(t: &Take) -> bool {
    t.n != 0 && t.how != How::Tap
}

/// Whether a cost in `a` takes something away.
pub(in crate::control) fn gives_up(a: &Asked) -> bool {
    let q = a.facts();
    let uses = || q.uses.iter().any(|u| u.leaves || u.takes.iter().any(away));
    own_gives_up(a) || !counted::taken_to_stay() && uses()
}

/// The same for the play's own cost.
pub(in crate::control) fn own_gives_up(a: &Asked) -> bool {
    !counted::taken_to_stay() && a.facts().own.iter().any(away)
}

/// The objects that a cost in `a` could take away, by slot.
pub(in crate::control) fn leaving(a: &Asked) -> [u32; SLOT_WORDS] {
    let (q, mut set) = (a.facts(), [0; SLOT_WORDS]);
    let takes = q.uses.iter().flat_map(|u| &u.takes).chain(q.own);
    let from = takes.filter(|t| away(t)).fold(0, |m, t| m | t.from);
    let own = q.uses.iter().filter(|u| u.leaves);
    let from = own.fold(from, |m, u| m | 1 << (u.obj & 31));
    for (i, &slot) in a.slots().iter().enumerate() {
        if from >> (i & 31) & 1 != 0 && !counted::taken_to_stay() {
            mark(&mut set, slot);
        }
    }
    set
}

/// Whether some way to pay takes or gives life, and an effect puts something else in its place (CR
/// 614.1a): cards that are milled or exiled, say.
pub(in crate::control) fn life_replaced<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Asked,
) -> bool {
    let kinds = [
        EventKind::DamageDealt,
        EventKind::LoseLife,
        EventKind::GainLife,
    ];
    let life = |u: &Use| u.life != 0 || u.hurts != 0 || u.gives != 0;
    let begun = a.begun.meets(Touch::of(facet::LIFE));
    (begun || a.facts().uses.iter().any(life)) && kinds.into_iter().any(|k| tap::watched(cx, k))
}

/// The mana abilities of `seat`; `true` when one counts the board and none gives life. With `reads` those are read
/// by the count now, and it notes what their count is of.
fn gather<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
    reads: Option<&mut counted::Reads>,
) -> Result<bool, Skip> {
    // CR 106.12b, 614.1a: a replacement of the mana could take it away.
    if tap::watched(cx, EventKind::AddMana) {
        return Err(Skip::Replaced);
    }
    if super::potential::manatrig::adds_on_tap(cx, seat)? {
        a.left |= left::TRIGGER;
    }
    a.note_given(ce::grants(&cx.d.view()));
    let mut any = all(cx, seat, a, reads)?;
    // CR 119.4, 601.2g: what one gives can pay for those that cost more life than there is now.
    if a.gives() {
        // What the life makes payable could change a count, and nothing below says so: none is read.
        any = false;
        let was = *a;
        a.rich = true;
        let read = !a.dry || all(cx, seat, a, None).is_ok();
        if read && comes::steady(cx, seat, a) {
            // What they leave out is no doubt about the answer without them.
            (a.left, a.conditions, a.waits) = (was.left, was.conditions, was.waits);
            (a.picky, a.strays) = (was.picky, was.strays);
        } else {
            *a = was;
            a.gives_none();
            a.vague = true;
        }
    }
    Ok(any)
}

/// Every mana ability of `seat` that [`source`] takes; the answer and `reads` as in [`gather`].
fn all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
    mut reads: Option<&mut counted::Reads>,
) -> Result<bool, Skip> {
    let (mut skip, mut any) = (Ok(()), false);
    each(cx, seat, true, |cx, slot| {
        let mut want = mana_mask(cx, slot)?;
        while want != 0 && skip.is_ok() {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let prog = cx.env.derive.prog;
            if let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) {
                any |= ab.mana && counted::is(&ab);
                if let Some(r) = reads.as_deref_mut().filter(|_| ab.mana) {
                    r.note(slot, &ab);
                }
                skip = source(cx, (seat, slot, i), &ab, a, reads.as_deref());
            }
        }
        Ok(skip.is_ok())
    })?;
    skip.map(|()| any)
}

/// Whether `ab` can be activated only with priority: as a sorcery or as an instant (CR 602.5d,
/// 602.5e). Who pays a cost has none (CR 601.2g, 605.3a) and gets none while paying, so it is no
/// use now or later, though a question asked before the play begins would find it ready.
fn barred(ab: &Ability<'_>) -> bool {
    costs::instant_only(ab) || ab.effect.timing != Timing::Instant
}

/// Whether cost part `l` can take cards of the graveyard.
fn digs(l: &Leg) -> bool {
    how(l.kind) == Some(How::Yard) || l.kind == spell_legs::FORAGE
}

/// Notes the conditions that `ab`, which cannot be activated now, waits for, and what could change
/// each. An untap cost can be paid once the source is tapped (CR 107.6).
fn waits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
    a: &mut Asked,
) -> Result<(), Skip> {
    for l in ab.costs {
        let untap = l.kind == spell_legs::UNTAP_SELF;
        if untap || condition(l.kind) && !costs::stays_off(l) {
            a.waits = a.waits.and(if untap {
                Touch::of(facet::TAPPED)
            } else {
                steady::of_own_leg(cx, at, l)?
            });
            a.conditions.1 = true;
        }
    }
    Ok(())
}

/// Whether `ab` of the object in `slot`, its mana cost left out, can be activated now; what could
/// still help when it cannot is noted. With [`Asked::rich`], whether only life is missing.
fn now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    a: &mut Asked,
) -> Result<bool, Skip> {
    if barred(ab) {
        return Ok(false);
    }
    if !try_ready(cx, seat, slot, ab, true)? {
        waits(cx, (seat, slot), ab, a)?;
        // What the payment could still make payable. `finish` knows whether anything fills the
        // graveyard; energy comes from no mana ability the question holds.
        let evidence = |l: &Leg| l.kind == spell_legs::COLLECT_EVIDENCE;
        let known = |l: &Leg| {
            let own = [
                leg::LIFE,
                leg::SACRIFICE_SELF,
                spell_legs::MOVE_SELF,
                spell_legs::MOVE_SELF_EXILE,
                spell_legs::MOVE_SELF_BOTTOM,
                spell_legs::UNTAP_SELF,
                spell_legs::PAY_ENERGY,
            ];
            how(l.kind).is_some() || passive(l) || digs(l) || own.contains(&l.kind) || evidence(l)
        };
        let fed = ab.costs.iter().any(evidence);
        // Too few cards in the graveyard now: a mana ability can put more there (CR 601.2g).
        let mut legs = [NO_LEG; LEGS];
        let rest = without(ab, &mut legs, digs);
        if rest.costs.len() != ab.costs.len() && try_ready(cx, seat, slot, &rest, true)? {
            counters(cx, ab, a);
            return Ok(!a.rich);
        }
        if thirsty(cx, (seat, slot), ab)? {
            a.dry = true;
            if a.rich {
                return Ok(true);
            }
        }
        let other = !ab.costs.iter().all(known) && !never_fed(cx, (seat, slot), ab, known)?;
        // Without the parts of its cost that could be payable later.
        let bare = Ability { costs: &[], ..*ab };
        if (fed || other) && try_ready(cx, seat, slot, &bare, true)? {
            a.unfed |= fed;
            a.left |= if other { left::LEG } else { 0 };
        }
        return Ok(false);
    }
    counters(cx, ab, a);
    Ok(!a.rich)
}

/// Whether all that `ab` of the object in `slot` lacks and `known` does not name are counters there,
/// and no mana ability puts one on that object (CR 118.3, 122.1).
fn never_fed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    known: impl Fn(&Leg) -> bool,
) -> Result<bool, Skip> {
    let takes = |l: &Leg| known(l) || l.kind == leg::REMOVE_COUNTERS_SELF;
    let mut me = [0; SLOT_WORDS];
    mark(&mut me, slot);
    Ok(ab.costs.iter().all(takes) && !steady::marks(cx, seat, &me, false)?)
}

/// Whether `ab`, which cannot be activated now, costs only life besides mana and its `{T}`, and
/// lacks only that: a mana ability can give some (CR 119.4, 601.2g).
fn thirsty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> Result<bool, Skip> {
    let life = !ab.costs.is_empty() && ab.costs.iter().all(|l| l.kind == leg::LIFE);
    let rest = Ability { costs: &[], ..*ab };
    Ok(life && try_ready(cx, seat, slot, &rest, true)?)
}

/// Whether each mana ability of the permanent in `slot` that has a condition keeps it when the objects
/// `gone` leave ([`costs::outlasts`]).
#[cold]
#[inline(never)]
pub(in crate::control) fn outlasts<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    gone: &[u32; SLOT_WORDS],
) -> Result<bool, Skip> {
    let (mut want, prog) = (mana_mask(cx, slot)?, cx.env.derive.prog);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i).filter(|ab| ab.mana) else {
            continue;
        };
        let mut waits = ab.costs.iter().filter(|l| condition(l.kind));
        if !waits.all(|l| costs::outlasts(cx, (seat, slot), l, gone)) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Notes that `ab` puts counters on or removes some, and of its cost: those put on could pay for
/// another ability, and an effect could read any.
fn counters<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    a: &mut Asked,
) {
    let counted = |k| ab.costs.iter().any(|l| l.kind == k);
    let puts = |o: &Op| o.is(Opcode::AddCounters) || o.is(Opcode::RemoveCounters);
    a.counters |= counted(leg::ADD_COUNTERS_SELF)
        || counted(leg::REMOVE_COUNTERS_SELF)
        || ab.effect.ops.iter().any(puts);
    if counted(leg::ADD_COUNTERS_SELF)
        || counted(leg::REMOVE_COUNTERS_SELF) && gx_view::ce::count(&cx.d.view()) != 0
    {
        a.left |= left::OFF;
    }
}

/// Mana ability `ab`, number `i`, of the object in `slot`, if it can be activated: once for each of
/// the two questions ([`turn`]) where they count something else.
fn source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16, u8),
    ab: &Ability<'_>,
    a: &mut Asked,
    reads: Option<&counted::Reads>,
) -> Result<(), Skip> {
    let wide = reads.filter(|r| r.wide.is_some() && ab.mana && counted::is(ab));
    let Some(r) = wide.filter(|_| differ::ways(cx, at.1, ab).is_none()) else {
        return source_of(cx, at, ab, a, reads);
    };
    for t in [turn::EARLY, turn::LATE] {
        a.turn = t;
        source_of(cx, at, ab, a, Some(&r.of(t)))?;
    }
    a.turn = turn::BOTH;
    Ok(())
}

/// [`source`] for the question [`Asked::turn`] says.
fn source_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i): (u8, u16, u8),
    ab: &Ability<'_>,
    a: &mut Asked,
    reads: Option<&counted::Reads>,
) -> Result<(), Skip> {
    if !ab.mana {
        return Ok(());
    }
    // Engine point (wrong): a source that taps others is left out, and nothing says so.
    if gx_state::mutant::on("judge-tapping-source-left-out")
        && ab.costs.iter().any(|l| l.kind == leg::TAP_UNTAPPED)
    {
        return Ok(());
    }
    // A symbol with a choice is announced (CR 107.4e, 601.2b), which a mana ability has no step
    // for: the compiler makes one ability of each half, so none is read here.
    if flex::any(ab) {
        a.left |= left::COSTS_MANA;
        return Ok(());
    }
    let rest = Ability {
        cost: [0; 8],
        ..*ab
    };
    if !now(cx, (seat, slot), &rest, a)? {
        return Ok(());
    }
    let count = reads.is_some();
    let mut known = amount(cx, slot, ab)?;
    // CR 122.1, 611.3a: an effect or a condition could read the counters it puts on its source.
    if known.is_some() && after::puts(ab) && reads_counters(cx, seat, a) {
        known = None;
    }
    if let Some(r) = reads.filter(|_| known.is_none()) {
        let counted = counted::amount(cx, (seat, slot), ab, r);
        a.varies |= counted.is_some_and(|(_, varies)| varies);
        known = counted.map(|(y, _)| (y, 0));
        if known.is_none() && r.now {
            known = exact::amount(cx, (seat, slot), ab, r.yard);
            a.sized |= known.is_some();
        }
    }
    // It adds nothing now (CR 106.5): no use, unless its cost could help another, or its tap.
    if known.is_some_and(|(y, _)| y.units() == 0) {
        if only_taps(ab, a) || count {
            return Ok(());
        }
        known = None;
    }
    if let Some((ways, n)) = reads
        .filter(|r| r.split)
        .and_then(|_| differ::ways(cx, slot, ab))
    {
        // Engine point (wrong): there is one question, with all these ways in it.
        if !gx_state::mutant::on("judge-colours-in-one-question") {
            a.turn = turn::LATE;
        }
        for &add in ways.iter().take(n) {
            uses_of(cx, (seat, slot, i), (ab, &rest), (add, 0), a)?;
        }
        a.turn = turn::BOTH;
        return Ok(());
    }
    if known.is_none() {
        // What it adds whatever its condition is then can still pay.
        a.left |= left::AMOUNT;
        let of_yard = counted::of_yard(ab);
        a.counts_yard |= of_yard;
        a.unread(slot, of_yard && yard::is(ab));
        known = reads.and_then(|r| Some((counted::floor(cx, (seat, slot), ab, r)?, 0)));
    }
    match known {
        Some(known) => uses_of(cx, (seat, slot, i), (ab, &rest), known, a),
        None => Ok(()),
    }
}

/// The mana an ability under way is still to add: one of a few ways.
#[derive(Clone, Copy)]
pub(super) struct Coming([Yield; differ::WAYS], usize);

impl Coming {
    pub(super) fn ways(&self) -> &[Yield] {
        self.0.get(..self.1).unwrap_or(&[])
    }
}

/// The mana that `ab` of the object in `slot` adds once its cost is paid ([`amount`]), a way for each
/// set of colours where they are to differ ([`differ`]); `None` when it is not read.
pub(super) fn coming<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Option<Coming>, StepError> {
    if let Some((add, _)) = amount(cx, slot, ab)? {
        let mut ways = [Yield::default(); differ::WAYS];
        ways[0] = add;
        return Ok(Some(Coming(ways, 1)));
    }
    // Engine point (wrong): what such an ability adds is not known while its own cost is paid.
    if gx_state::mutant::on("judge-colours-to-come-unread") {
        return Ok(None);
    }
    Ok(differ::ways(cx, slot, ab).map(|(ways, n)| Coming(ways, n)))
}

/// Adds the uses of `ab`, ability `i` of the object in `slot`, that add `add` and take `hurts` life
/// besides; `rest` is `ab` without its mana cost.
fn uses_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i): (u8, u16, u8),
    (ab, rest): (&Ability<'_>, &Ability<'_>),
    (add, hurts): (Yield, u16),
    a: &mut Asked,
) -> Result<(), Skip> {
    let Some(fee) = fee(cx, (seat, slot), ab, a)? else {
        a.left |= left::COSTS_MANA;
        return Ok(());
    };
    let gives = if hurts == 0 {
        Some(0)
    } else {
        gains(cx, (seat, slot), ab)
    };
    a.vague |= gives.is_none();
    // CR 701.21a: whether the source is there for another cost is not always told.
    let ends = ends(cx, slot, ab, false);
    a.left |= if ends == Ends::Unsure { left::LEG } else { 0 };
    let u = Use {
        obj: a.obj(slot)?,
        tag: i,
        tap: ab.tap,
        most: u8::from(ab.tap),
        fee,
        add,
        hurts,
        gives: gives.unwrap_or(0),
        leaves: ends != Ends::Stays,
        ..Use::default()
    };
    // One that counts them itself is read with them ([`counted`]).
    if after::puts(ab) && !counted::is(ab) {
        a.puts |= 1 << (u.obj & 31);
    }
    // CR 701.61a: a forage is one of two costs, each an ability here. They share the `{T}`, a
    // source given up and an amount of life; not another limit.
    let Some(at) = rest.costs.iter().position(|l| l.kind == spell_legs::FORAGE) else {
        return add_use(cx, (seat, slot), rest, u, a);
    };
    let whole = u.tap || costs::removes_self(ab);
    let mut both = [NO_LEG; LEGS];
    let n = rest.costs.len();
    if n > LEGS || !whole && rest.costs.iter().any(|l| once(l.kind)) {
        a.left |= left::LEG;
        return Ok(());
    }
    both.iter_mut().zip(rest.costs).for_each(|(b, l)| *b = *l);
    let forage = both.get(at).copied().unwrap_or(NO_LEG);
    // Engine point (wrong): a forage is the exile of cards alone.
    let food = !gx_state::mutant::on("judge-forage-without-food");
    for way in ways(&forage).into_iter().take(1 + usize::from(food)) {
        if let Some(l) = both.get_mut(at) {
            *l = way;
        }
        let costs = both.get(..n).unwrap_or(&[]);
        add_use(cx, (seat, slot), &Ability { costs, ..*rest }, u, a)?;
    }
    Ok(())
}

/// [`Use::needs`] of ability `i` of the permanent in `slot`: 0 too where there is no place for the one
/// that gives it, and then no payment here gives that one up.
#[cold]
#[inline(never)]
fn needs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    id: (u16, u8),
    a: &mut Asked,
) -> u8 {
    let by = given::giver(cx, id);
    by.and_then(|by| a.obj(by).ok()).map_or(0, |x| x + 1)
}

/// [`Use::quick`] of the permanent in `slot`; 0 as there.
#[cold]
#[inline(never)]
fn quick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    a: &mut Asked,
) -> u8 {
    let by = given::quick(cx, slot);
    let x = by.and_then(|by| a.obj(by).ok()).map_or(0, |x| x + 1);
    a.note_given(a.is_given() || x != 0);
    x
}

/// Adds `u` with what the cost parts of `ab` take, or notes that the judge does not hold them.
fn add_use<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
    u: Use,
    a: &mut Asked,
) -> Result<(), Skip> {
    let Some((mut u, limit)) = legs_of(cx, at, ab, u, a)? else {
        a.left |= left::LEG;
        return Ok(());
    };
    if a.is_given() {
        u.needs = needs(cx, (at.1, u.tag), a);
    }
    let r = cx.g.regions_ref();
    let slot = r.slots.get(usize::from(at.1));
    if u.tap && slot.is_some_and(|s| s.status & zone::status::SICK != 0) {
        u.quick = quick(cx, at.1, a);
    }
    // Engine point (wrong): each colour is an ability of its own, and the judge runs out of steps.
    let apart = u.fee == 0 && (limit == 0 || u.tap || u.leaves);
    if apart && gx_state::mutant::on("judge-colour-rows-apart") {
        return a.add_use(u);
    }
    // A choice of colours is a row for each (CR 106.1b): they are one ability, with one limit.
    let iffy = ab.costs.iter().any(|l| condition(l.kind));
    if !a.join(u, limit, iffy)? {
        a.left |= left::COSTS_MANA;
    }
    Ok(())
}

/// Whether `ab`, which adds nothing now, costs no more than its `{T}`. That tap is noted: it is a step
/// all the same, for what a tap could change (CR 602.5b, 611.3a).
fn only_taps(ab: &Ability<'_>, a: &mut Asked) -> bool {
    let bare = ab.cost == [0; 8] && ab.costs.iter().all(|l| condition(l.kind));
    a.idle |= bare;
    bare
}

/// Whether a counter that the cost of `ab` puts on its source is put once: without a limit it can be
/// put as often as its player likes (CR 118.3, 602.5b).
fn put_once(ab: &Ability<'_>) -> bool {
    // Engine point (wrong): nobody knows how often.
    ab.costs.iter().any(|l| once(l.kind)) && !gx_state::mutant::on("judge-counter-cost-unread")
}

/// What the question leaves out when the cost of `ab` returns something to the hand: it could be
/// discarded there.
fn returns(ab: &Ability<'_>) -> u8 {
    let some = ab.costs.iter().any(|l| l.kind == leg::MOVE);
    if some { left::LEG } else { 0 }
}

/// `u` with what the cost parts of `ab` take and how often they let it be activated, and the name
/// of its limit ([`Asked::join`]); `None` when the judge does not hold one of them.
fn legs_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    mut u: Use,
    a: &mut Asked,
) -> Result<Option<(Use, u32)>, Skip> {
    let who = (seat, slot, costs::spent(cx, (seat, slot), ab), None, None);
    let (mut parts, mut limit) = (0, 0);
    for l in ab.costs {
        match l.kind {
            leg::SACRIFICE_SELF
            | spell_legs::MOVE_SELF
            | spell_legs::MOVE_SELF_EXILE
            | spell_legs::MOVE_SELF_BOTTOM => {
                (u.leaves, u.most) = (true, 1);
                a.strays |= u32::from(l.kind != leg::SACRIFICE_SELF) << (u.obj & 31);
            }
            leg::ONCE_PER_TURN | spell_legs::ONCE_EVER => {
                (u.most, limit) = (1, costs::limit_name(cx, slot, ab, l));
            }
            spell_legs::MAX_PER_TURN if u.most == 0 && l.n & spell_legs::MAX_PER_COUNT == 0 => {
                let used = costs::uses_this_turn(cx, slot, ab);
                let left = l.n.saturating_sub(used).min(254) as u8;
                (u.most, limit) = (left, costs::limit_name(cx, slot, ab, l));
            }
            spell_legs::MAX_PER_TURN if u.most != 0 => {}
            leg::LIFE => u.life = u.life.saturating_add(l.n),
            // CR 602.5b: one that reads a tap could change with every tap.
            leg::REQUIRES_CONTROL if l.n & leg::SOURCE_MATCHES != 0 => return Err(Skip::Condition),
            k if condition(k) => a.conditions.0 = true,
            // Counters to put on or remove: with `{T}` it is one activation all the same.
            leg::ADD_COUNTERS_SELF if ab.tap => {}
            leg::ADD_COUNTERS_SELF if put_once(ab) => a.marked |= 1 << (u.obj & 31),
            // Without `{T}` the counters there are its limit ([`marks::limit`]).
            leg::REMOVE_COUNTERS_SELF => {}
            k => {
                let (Some(how), Some(t)) = (how(k), u.takes.get_mut(parts)) else {
                    return Ok(None);
                };
                *t = take(cx, who, l, how, a)?;
                // What it wants of a graveyard is no part of the play's own cost.
                a.want = Want::Any;
                parts += 1;
            }
        }
    }
    a.left |= returns(ab);
    if u.most == 0 {
        u.most = times(&u, a);
    }
    let Some(limit) = marks::limit(cx, slot, ab, (&mut u, limit), a)? else {
        return Ok(None);
    };
    Ok(known(&mut u, a).then_some((u, limit)))
}

/// Whether `u` can be activated, now or with more life ([`Asked::rich`]: it is off until then), or
/// takes counters that are all owed to the play itself ([`Asked::owes_marks`]: off, and still known).
fn known(u: &mut Use, a: &Asked) -> bool {
    let some = u.most != 0 || a.owes_marks(u);
    if a.rich {
        u.most = 0;
    }
    some
}

/// Whether cost parts of kind `k` limit how often an ability can be activated (CR 602.5b).
const fn once(k: u8) -> bool {
    matches!(
        k,
        leg::ONCE_PER_TURN | spell_legs::ONCE_EVER | spell_legs::MAX_PER_TURN
    )
}

/// Cost parts of one ability at most (`costs::NIBBLE`: one with more is never payable).
const LEGS: usize = 15;
pub(super) const NO_LEG: Leg = Leg {
    kind: 0,
    n: 0,
    filter: Filter::ANY,
};

/// `ab` without the cost parts `out` picks, written into `legs`; as it is with too many.
fn without<'a>(ab: &Ability<'a>, legs: &'a mut [Leg; LEGS], out: fn(&Leg) -> bool) -> Ability<'a> {
    if ab.costs.len() > LEGS {
        return *ab;
    }
    let mut n = 0;
    let kept = ab.costs.iter().filter(|l| !out(l));
    for (to, l) in legs.iter_mut().zip(kept) {
        (*to, n) = (*l, n + 1);
    }
    Ability {
        costs: legs.get(..n).unwrap_or(&[]),
        ..*ab
    }
}

/// The mana `ab` of the object in `slot` costs, as [`Use::fee`] names it (0 for none); `None` when
/// the judge holds no more of them.
fn fee<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    a: &mut Asked,
) -> Result<Option<u8>, Skip> {
    if ab.cost == [0; 8] {
        return Ok(Some(0));
    }
    let mut fee = Fee {
        // The total the activation locks, and the restricted mana its payment takes: an ability of
        // this source, not the spell being cast (CR 601.2f, 602.2b, 106.6).
        pips: costs::reduce::total(cx, seat, slot, ab)?,
        admit: admit::listing(cx, seat, slot, Some(ab))?,
        either: 0,
    };
    // Engine point (wrong): the cost takes the mana the spell being cast takes.
    if gx_state::mutant::on("judge-fee-admits-as-the-spell") {
        fee.admit = a.has().0;
    }
    Ok(a.add_fee(fee))
}

/// How often what `u` takes and the life let it be activated, [`NO_LIMIT`] when only the mana it
/// costs does; 0 when nothing limits it.
fn times(u: &Use, a: &Asked) -> u8 {
    // With one unit out the judge finds itself how often, life counted too; with more it needs a
    // number, and life gives one.
    if u.fee != 0 && u.takes.iter().all(|t| t.n == 0) && (u.life == 0 || u.add.units() < 2) {
        // Engine point (wrong): it is taken for one to use once.
        let once = gx_state::mutant::on("judge-endless-source-once");
        return if once { 1 } else { NO_LIMIT };
    }
    let by = |have: u32, need: u32| have.checked_div(need).map(|n| n.clamp(1, 255) as u8);
    let life = by(a.has().1, u32::from(u.life));
    let takes = u.takes.iter();
    // The payment can fill the graveyard: no limit the judge does not find itself.
    let have = |t: &Take| match t.how {
        How::Yard => OBJS as u32,
        _ => t.from.count_ones(),
    };
    let takes = takes.filter_map(|t| by(have(t), u32::from(t.n)));
    takes.chain(life).min().unwrap_or(0)
}

/// What one activation of each mana ability of the object in `slot` adds; `None` for one that is
/// not read ([`amount`]). Beside it, whether its source is tapped for it and how much mana it costs.
pub(in crate::control) fn amounts<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    mut each: impl FnMut(Option<Yield>, bool, u32),
) -> Result<(), StepError> {
    let mut want = mana_mask(cx, slot)?;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let prog = cx.env.derive.prog;
        if let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i).filter(|ab| ab.mana) {
            let fee = ab.cost.iter().map(|&n| u32::from(n)).sum();
            each(amount(cx, slot, &ab)?.map(|(y, _)| y), ab.tap, fee);
        }
    }
    Ok(())
}

/// The mana that ability `i` of the permanent in `slot` adds for `seat` ([`amount`]); with `now` also an
/// amount that it counts, as the board is, and one beside life that it gives ([`exact::whole`]). The mana says of its
/// source what the cards ask ([`mana::spent::of_added`]).
pub(in crate::control) fn adds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    i: u8,
    now: bool,
) -> Result<Option<Yield>, StepError> {
    let ab = ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
    let Some(ab) = ab.filter(|ab| ab.mana) else {
        return Ok(None);
    };
    let told = match amount(cx, slot, &ab)? {
        None if now => exact::whole(cx, (seat, slot), &ab).map(|(y, ..)| y),
        told => told.map(|(y, _)| y),
    };
    let prog = cx.env.derive.prog;
    Ok(told.and_then(|y| {
        let (words, key) = mana::spent::of_added(prog, &*cx.d, slot, (y.words, y.key, y.n))?;
        Some(Yield { words, key, ..y })
    }))
}

/// The mana one activation of `ab` adds, and the life it can take besides ([`Use::hurts`]); `None`
/// when its amount of mana is not a constant, or it does something else that could help to pay.
pub(super) fn amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Option<(Yield, u16)>, StepError> {
    let snow = mana::slot_is_snow(&*cx.d, slot);
    if let Some(e) = units::shape(ab, snow) {
        let add = Yield {
            key: e.key,
            mask: e.mask,
            n: e.n,
            ..Yield::default()
        };
        return Ok(Some((add, 0)));
    }
    let src = (chosen_ty(cx, slot), snow);
    let (mut cells, mut hurts) = ([0u32; unit::CELLS], 0u16);
    let (mut adds, mut only) = (false, None);
    for op in own_ops(ab.effect.ops) {
        match yield_chosen(op, ab.effect.consts, src) {
            Some(w) => {
                adds = true;
                mana::merge(&mut cells, w);
            }
            None if op.is(Opcode::Ret) => {}
            // CR 106.5: a type that was not chosen is none, and no mana is added.
            // Engine point (wrong): it could be any amount.
            None if yield_raw(op, ab.effect.consts).is_some()
                && !gx_state::mutant::on("judge-type-not-chosen-unread") =>
            {
                adds = true;
            }
            // An amount that is counted.
            None if op.is(Opcode::AddMana) => return Ok(None),
            None => match lost(op, ab.effect.consts) {
                Some(n) => hurts = hurts.saturating_add(n),
                None => {
                    let prog = cx.env.derive.prog;
                    if !*only.get_or_insert_with(|| after::only(prog, ab)) {
                        return Ok(None);
                    }
                }
            },
        }
    }
    // An effect that changes damage or a loss of life can make it more (CR 614.1a, 616.1).
    let changed = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
        let kinds = [EventKind::DamageDealt, EventKind::LoseLife];
        kinds.into_iter().any(|k| tap::watched(cx, k))
    };
    if hurts != 0 && changed(cx) {
        hurts = u16::MAX;
    }
    // One that adds none of any type is a whole answer too (CR 106.5).
    let none = adds && hurts == 0 && cells.iter().all(|&c| unit::count(c) == 0);
    Ok(yielded(cells, none).map(|add| (add, hurts)))
}

/// The mana `cells` holds: two words, and a third type as units of that type alone; `None` for more,
/// and for none at all unless `none` says that this is the whole answer.
#[inline]
fn yielded(cells: [u32; unit::CELLS], none: bool) -> Option<Yield> {
    let [a, b, c, rest @ ..] = cells;
    let (key, n) = (unit::key_of(c), u8::try_from(unit::count(c)));
    // Engine point (wrong): three types are not read.
    let third = c == 0 || !gx_state::mutant::on("judge-third-type-unread");
    let whole = none || a != 0 && third && n.is_ok() && rest.iter().all(|&c| c == 0);
    let mut add = Yield {
        words: [a, b],
        ..Yield::default()
    };
    if c != 0 {
        add.key = unit::key(unit::class(key), 0, unit::attr(key));
        (add.mask, add.n) = (mana::type_mask(key), n.unwrap_or(0));
    }
    whole.then_some(add)
}

/// The life that one activation of `ab` of the object in `slot` leaves `seat` more than before,
/// without what its cost takes; `None` where none is known now to come each time, though a change of
/// the effects on it could give some. Lifelink gives
/// back what the damage takes and no more (CR 120.3a, 120.3f), unless the damage takes no life (dealt
/// to another, or by a source with infect, CR 120.3b) or an effect changes one of the two (CR 614.1a).
#[cold]
pub(super) fn gains<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> Option<u16> {
    // Engine point (wrong): what an ability does besides its mana can only hurt.
    if gx_state::mutant::on("judge-own-gain-unread") {
        return Some(0);
    }
    let kw = chars::get(&cx.d.view(), usize::from(slot)).map_or(0, |e| chars::keywords(&e));
    let kinds = [
        EventKind::DamageDealt,
        EventKind::LoseLife,
        EventKind::GainLife,
    ];
    let watched = kinds.into_iter().any(|k| tap::watched(cx, k));
    // Engine point (wrong): a gain without an effect that changes one is not thought of.
    let link = kw & chars::kw::LIFELINK != 0
        && !gx_state::mutant::on("judge-gain-without-an-effect-unread");
    if !link && !watched {
        return Some(0);
    }
    // Engine point (wrong): every effect on damage, a loss or a gain of life is one that gives some.
    if watched && gx_state::mutant::on("judge-any-effect-gives-life") {
        return Some(u16::MAX);
    }
    let mut life = 0i64;
    for &op in ab.effect.ops {
        if let Some(n) = lost(op, ab.effect.consts) {
            life += comes::one(cx, (seat, slot), op, n)?;
        }
    }
    // Engine point (wrong): how much comes is not asked, any amount could.
    if life > 0 && gx_state::mutant::on("judge-gain-is-any-amount") {
        return Some(u16::MAX);
    }
    (life > 0).then(|| life.min(u16::MAX.into()) as u16)
}

/// The life that one activation of `ab` can take: what its cost pays, and what its effect takes from a
/// player at most.
pub(in crate::control) fn life_taken(ab: &Ability<'_>) -> u32 {
    let ops = ab.effect.ops.iter();
    let hurts = ops.filter_map(|&op| lost(op, ab.effect.consts));
    hurts.fold(super::life_cost(ab), |n, more| {
        n.saturating_add(more.into())
    })
}

/// The life that `op`, damage or a loss of life, takes from a player at most: any amount where it
/// is no constant. `None` for another op.
pub(super) fn lost(op: Op, consts: &[u32]) -> Option<u16> {
    let at = match () {
        () if op.is(Opcode::LoseLife) => 1,
        () if op.is(Opcode::DealDamage) => 2,
        () => return None,
    };
    let n = match Instr::decode(op).ok().and_then(|i| i.args.get(at).copied()) {
        Some(Arg::Const(k)) => consts.get(usize::from(k)).copied(),
        Some(Arg::Imm(v)) => Some(u32::from(v)),
        _ => None,
    };
    Some(n.and_then(|n| u16::try_from(n).ok()).unwrap_or(u16::MAX))
}
