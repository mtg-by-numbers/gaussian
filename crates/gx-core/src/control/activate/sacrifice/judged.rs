//! `gx-core::control::activate::sacrifice::judged`: the mana ability the payment judge would
//! activate next, listed where the window's own tests hide it (CR 601.2g, 605.3a, 118.3; #6704).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana window".
//!
//! The tests count what is left once a source is given up with one walk, which gives each object
//! to one cost in one order. That walk can say no to a source every way to pay needs. Where a
//! test hides an ability, the judge ([`crate::judge`]) is asked once for the whole payment ([`Said`]):
//! on a yes the first ability of its plan is listed, and every other hidden one that surely pays
//! ([`Plan::rows`]). A no, or no answer, lists nothing.
//!
//! One yes is not always enough to finish: where the plan pays the mana cost of a mana ability, the
//! judge takes the best unit for it, and the engine asks for its own unit only up to a bound
//! (`filter::judged`, #7122). An ability that also takes a `{T}`, an object or one of its times
//! ends that by itself: with the wrong mana gone the next window's question is another, and once
//! no way is left it is a no. One that only mana limits can come back to the same window, so such
//! a payment can be given up all along ([`pays`]).
//!
//! A mana ability whose cost takes an object the player picks asks once more: the pick is listed
//! unless the payment is surely lost with it ([`dead`]).

use core::cell::Cell;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use gx_prog::op::Opcode;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, leg};

use super::super::{SLOT_WORDS, costs, filter, stage};
use crate::control::activate::question::{fall, freed};
use crate::control::question::listing::Purse;
use crate::control::question::{self, Asked, Change, Way};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate, cast};
use crate::cost::WidePips;
use crate::judge::{Answer, MANY, Step, Use, Why, Yield};
use crate::mana;

/// Whether the judge says that the payment of frame `f` can still be made, by a plan the listed
/// answers can carry out, or that comes to an end if they do not: its window then does not offer to
/// give it up (CR 601.2h, 734.1; #6734).
#[cold]
#[inline(never)]
pub(crate) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, &WidePips, u128),
) -> bool {
    // Engine point (wrong): what one walk does not count cannot be paid, so it is given up.
    if gx_state::mutant::on("pay-window-gives-up-unasked") {
        return false;
    }
    // Engine points (wrong): a plan that can come back to where it was counts as sure; none that
    // pays the mana cost of a mana ability does.
    let any = gx_state::mutant::on("pay-window-trusts-a-costed-plan");
    let none = gx_state::mutant::on("pay-window-doubts-each-costed-plan");
    let Some(a) = asked(cx, f, who, Yield::default()) else {
        return false;
    };
    match cx.env.judge.way(&a) {
        Ok(w) => any || !w.circles(none),
        Err(e) => gives_up(cx, f, who, (&a, e)).is_some(),
    }
}

/// Where the judge finds no way to pay `a`, the mana ability that gives something up with a yes after it:
/// a card discarded ([`discards`]), or a permanent whose effect stops mana ([`freed::first`]).
fn gives_up<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, &WidePips, u128),
    (a, (said, mut purse)): (&Asked, (Answer, Purse)),
) -> Option<Next> {
    if let Some(next) = discards(cx, f, who, (a, (said, purse))) {
        return Some(next);
    }
    // Engine point (wrong): the listing alone reads the mana once a permanent is gone.
    if gx_state::mutant::on("pay-window-freed-mana-unread") {
        return None;
    }
    let ask = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
        asked(cx, f, who, Yield::default()).ok_or(question::Skip::Frame)
    };
    let first = freed::first(cx, who.0, &mut purse, ask);
    let ((slot, ability), ()) = first.ok()??;
    Some(Next { slot, ability })
}

/// Where the judge does not know (`said`) whether `a` can be paid, the mana ability that discards a card
/// with a yes after it: what the listing offered such a play for ([`fall::first`]).
fn discards<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, &WidePips, u128),
    (a, (said, mut purse)): (&Asked, (Answer, Purse)),
) -> Option<Next> {
    // As in the listing: where the question itself used up what one may cost, no discard is tried.
    // Engine point (wrong): the listing alone reads an amount after a discard.
    if matches!(said, Answer::No | Answer::Unknown(Why::Budget))
        || !a.leaves_yard()
        || gx_state::mutant::on("pay-window-discard-uncounted")
    {
        return None;
    }
    // They share what the question left of what one may cost.
    let ask = |cx: &mut Ctx<'_, '_, J, L, G, C>, add| {
        let a = asked(cx, f, who, add).filter(|_| !purse.empty())?;
        (purse.says(a.all()) == Answer::Yes).then_some(())
    };
    let ((slot, ability), ()) = fall::first(cx, (who.0, None), ask).ok()??;
    Some(Next { slot, ability })
}

/// The mana ability a plan of the judge activates first.
#[derive(Clone, Copy)]
pub(crate) struct Next {
    /// The source.
    pub slot: u16,
    /// The ability: the one row, where a choice of types is a row for each (CR 106.1b).
    pub ability: u8,
}

/// The ability the judge's plan for the payment of frame `f` activates first; `None` when it
/// activates none, or the judge does not say yes.
#[cold]
#[inline(never)]
pub(crate) fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, &WidePips, u128),
) -> Option<Next> {
    Said::of(cx, f, who).pays?.next
}

/// What automatic payment activates where its rules find no step for the payment of frame `f` though
/// the judge has a plan of nothing but sources that tap themselves for mana, one at least for a mana
/// cost (CR 601.2g, 605.3a; #6991): the plan's first step. The rules' own count can miss such a plan. One
/// with anything else in it (life, damage, an object given up, a counter, a land that stays tapped, a colour
/// to pick, convoke) is the player's.
/// Each step taps a source, so this comes to an end.
#[cold]
#[inline(never)]
pub(crate) fn filter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, &WidePips, u128),
) -> Option<Next> {
    // Engine point (wrong): what the rules' count misses is left to the player.
    if gx_state::mutant::on("autopay-filter-left-to-its-count") {
        return None;
    }
    let asked = asked(cx, f, who, Yield::default())?;
    let way = cx.env.judge.way(&asked).ok()?;
    let uses = asked.facts().uses;
    let by = |s: &Step| uses.get(usize::from(s.by));
    let taps = |u: &Use| {
        let free = !u.late && !u.leaves && (u.life, u.hurts) == (0, 0);
        let picks = u.add.n != 0 && u.tag != MANY;
        u.tap && free && !picks && u.takes.iter().all(|t| t.n == 0)
    };
    let steps = way.plan().steps();
    let paid = steps.iter().filter_map(by).any(|u| u.fee != 0);
    if !paid || !steps.iter().all(|s| by(s).is_some_and(taps)) {
        return None;
    }
    let first = way.act(0)?;
    let next = Next {
        slot: first.slot,
        ability: first.ability,
    };
    // Engine point (wrong): what the judge does not weigh counts as nothing.
    if !gx_state::mutant::on("autopay-filter-changes-more-than-taps") {
        let prog = cx.env.derive.prog;
        for i in 0..steps.len() {
            let a = way.act(i)?;
            only_taps(&activate::ability_of(
                cx.g, &*cx.d, prog, a.slot, a.ability,
            )?)?;
        }
    }
    Some(next)
}

/// Whether activating `ab` changes nothing but that its source is tapped and mana moves: its cost is
/// `{T}`, mana and conditions, and its effect adds mana. A [`Use`] does not say so: a counter taken or
/// put, or a land that stays tapped, costs the payment nothing.
fn only_taps(ab: &Ability<'_>) -> Option<()> {
    let adds = |o: &Op| o.is(Opcode::AddMana) || o.is(Opcode::Ret);
    let free = ab.tap && ab.costs.iter().all(|l| costs::never_paid(l.kind));
    (free && ab.effect.targets.is_empty() && ab.effect.ops.iter().all(adds)).then_some(())
}

/// What the judge says of the payment one window lists for, asked once.
#[derive(Default)]
pub(super) struct Said {
    /// It can be finished.
    pays: Option<Plan>,
    /// It surely can't, whatever is activated. With neither the judge does not know.
    lost: bool,
}

/// A payment the judge knows how to finish.
pub(super) struct Plan {
    asked: Asked,
    /// What its plan activates first ([`next`]).
    next: Option<Next>,
}

impl Said {
    /// Of the payment of frame `f`.
    #[cold]
    #[inline(never)]
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        who: (u8, &WidePips, u128),
    ) -> Self {
        // Engine point (wrong): what one walk does not count cannot be paid.
        if gx_state::mutant::on("pay-window-judge-unasked") {
            return Self::default();
        }
        let Some(asked) = asked(cx, f, who, Yield::default()) else {
            return Self::default();
        };
        let next = |way: &Way<'_>| {
            way.act(0).map(|a| Next {
                slot: a.slot,
                ability: a.ability,
            })
        };
        let said = cx.env.judge.way(&asked).map(|way| next(&way));
        let (pays, lost) = match said {
            Ok(next) => (Some(Plan { asked, next }), false),
            Err(e) => {
                let lost = e.0 == Answer::No;
                let next = gives_up(cx, f, who, (&asked, e));
                (next.map(|_| Plan { asked, next }), lost)
            }
        };
        Self { pays, lost }
    }
}

impl super::Lister<'_> {
    /// Of the abilities `hid` of `slot`, those the judge surely finds a way to pay after, and those
    /// it does not know of ([`Said`]).
    #[cold]
    #[inline(never)]
    pub(super) fn told<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        hid: u64,
    ) -> Result<(u64, u64), StepError> {
        let Some(f) = self.frame.filter(|_| hid != 0 && !self.pooled) else {
            return Ok((0, hid));
        };
        self.told |= hid;
        let who = (seat, self.total, self.cache.admit);
        let said = self.said.get_or_insert_with(|| Said::of(cx, f, who));
        match &said.pays {
            Some(p) => p.rows(cx, (seat, slot), hid),
            None => Ok((0, if said.lost { 0 } else { hid })),
        }
    }
}

impl Plan {
    /// Of the abilities `hid` of the permanent in `slot`, which a test took out of the list, those
    /// after which the judge surely finds a way to pay, and those of which it does not know: the one
    /// its plan begins with pays, and each other is asked about (CR 601.2g, 605.3a, 106.1b). The test
    /// can say no to an ability only because one walk does not find the way, and another ability of
    /// the same source that it finds one for is no reason to hide it.
    #[cold]
    #[inline(never)]
    pub(super) fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot): (u8, u16),
        hid: u64,
    ) -> Result<(u64, u64), StepError> {
        let first = self.next.filter(|n| n.slot == slot);
        // Engine point (wrong): only the source the plan begins with is asked about.
        if first.is_none() && gx_state::mutant::on("pay-window-asks-about-one-source") {
            return Ok((0, 0));
        }
        // Engine points (wrong): a yes for one type is one for every type; the plan's type alone is
        // listed.
        if first.is_some() && gx_state::mutant::on("pay-window-any-type-will-do") {
            return Ok((hid, 0));
        }
        let mut pays = first.map_or(0, |n| hid & 1u64 << n.ability);
        if gx_state::mutant::on("pay-window-lists-the-plans-type-alone") {
            return Ok((pays, 0));
        }
        let (mut left, mut open) = (hid & !pays, 0);
        // They share what one question may cost, half of it: the window has asked one already.
        let n = 2 * left.count_ones();
        while left != 0 {
            let i = left.trailing_zeros() as u8;
            left &= left - 1;
            let ability = (seat, slot, i);
            match after(cx, &self.asked, ability, n)? {
                Answer::Yes => pays |= 1u64 << i,
                Answer::No => {}
                Answer::Unknown(_) => open |= 1u64 << i,
            }
        }
        Ok((pays, open))
    }
}

/// Whether the payment can be finished once mana ability `i` of the permanent in `slot` is
/// activated and its own cost is paid from the pool; one of `n` such questions ([`Asked::share`]).
pub(super) fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    asked: &Asked,
    (seat, slot, i): (u8, u16, u8),
    n: u32,
) -> Result<Answer, StepError> {
    const OPEN: Answer = Answer::Unknown(Why::Partial);
    let prog = cx.env.derive.prog;
    let Some(mut ab) = activate::ability_of(cx.g, &*cx.d, prog, slot, i) else {
        return Ok(OPEN);
    };
    ab.cost = costs::reduce::reduced_total(cx, seat, slot, &ab)?;
    let Some(add) = activate::question::coming(cx, slot, &ab)? else {
        return Ok(OPEN);
    };
    let asked = asked.share(n);
    let Some(used) = asked.with(add.ways()).and_then(|a| a.used(slot, i)) else {
        // Where a cost can still take the card the source becomes in the graveyard, a plan that
        // can begin with this ability, of all the source has, says the same.
        let first = asked.gone_first(slot, i);
        // What it gives others is off in `first`.
        let told = first.tells();
        let frees = || question::holds_effects(cx, slot, told);
        return Ok(match first.way(&Change::default()) {
            Ok(w) if w.can_begin((slot, i), frees) => Answer::Yes,
            Err(e @ Answer::Unknown(_)) => e,
            _ => OPEN,
        });
    };
    let state = (
        &mana::pool(cx.g, seat),
        activate::potential::coupled::own_cost_admit(cx, slot)?,
    );
    // With a mana cost a no is not sure: the pool is not all that can pay it.
    let said = Cell::new(if ab.cost == [0; 8] { Answer::No } else { OPEN });
    let way = filter::ways(&ab, state, &|take| {
        let one = used.steps(take);
        if let Err(e @ Answer::Unknown(_)) = one {
            said.set(e);
        }
        one.is_ok()
    });
    Ok(way.map_or(said.get(), |_| Answer::Yes))
}

/// The question for the payment of frame `f`, with `to_come` besides; `None` where it is not
/// asked, as for the cost of a mana ability itself ([`question::Skip::Frame`]).
pub(super) fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, total, admit): (u8, &WidePips, u128),
    to_come: Yield,
) -> Option<Asked> {
    if question::ask::stands_down() {
        return None;
    }
    let a = match f.kind {
        FrameKind::Cast | FrameKind::Activate => question::window(cx, f, to_come),
        // An attack or block cost: what is tapped for it is tapped already (CR 508.1f).
        _ => question::mana_alone(cx, seat, (total.saturating_pips(), admit), to_come),
    };
    a.ok().map(Asked::as_asked)
}

/// `dead`, the candidates the question of frame `f` must not list, and those the judge refuses:
/// which object to give up or to tap for leg `l` of the cost of the mana ability `ab`, while
/// another cost is being paid (CR 601.2g, 602.2b, 118.3; #6734). One is left out only where the
/// judge surely says that nothing pays without it. `dead` alone when that is said of every one: the
/// question has an answer.
#[cold]
#[inline(never)]
pub(in super::super) fn dead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, l): (&Ability<'_>, &Leg),
    dead: Option<[u32; SLOT_WORDS]>,
) -> Result<Option<[u32; SLOT_WORDS]>, StepError> {
    // Engine point (wrong): the player finds out after the object is gone.
    if !ab.mana || question::ask::stands_down() || gx_state::mutant::on("give-up-pick-unjudged") {
        return Ok(dead);
    }
    let paid = cx.frame(f.below).filter(|p| match p.kind {
        FrameKind::Cast => p.pc == cast::stage::MANA,
        FrameKind::Activate => p.pc == stage::MANA,
        _ => false,
    });
    // A card returned to its owner's hand could be discarded for mana, which no question holds.
    let how = question::how(l.kind).filter(|_| l.kind != leg::MOVE);
    let Some((parent, how)) = paid.zip(how) else {
        return Ok(dead);
    };
    let who = costs::who(cx, f, ab);
    let (mut out, mut open) = (dead.unwrap_or([0; SLOT_WORDS]), [0; SLOT_WORDS]);
    costs::pick::each_unordered(cx, l, who, |si| {
        if !question::hand::has(&out, si) {
            question::hand::mark(&mut open, si);
        }
        true
    });
    // The question has an answer, so the last object left is listed whatever the judge says.
    if open.iter().map(|w| w.count_ones()).sum::<u32>() < 2 {
        return Ok(dead);
    }
    let source = costs::payer(cx, f).1;
    let Some(to_come) = activate::question::coming(cx, source, ab)? else {
        return Ok(dead);
    };
    let hand = activate::question::in_hand(cx, who, ab, Some(l));
    let lost = question::ask::lost_with(cx, parent, to_come.ways(), (&hand, how), &open);
    let Some(lost) = lost.filter(|lost| *lost != open) else {
        return Ok(dead);
    };
    out.iter_mut().zip(lost).for_each(|(o, l)| *o |= l);
    Ok(Some(out).filter(|d| *d != [0; SLOT_WORDS]))
}
