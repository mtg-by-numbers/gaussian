//! `gx-core::control::combat::attack`: the `DeclareAttackers` frame (CR 508.1).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Flow"; D16.
//!
//! The frame poses one decision per action: `ATTACK(slot, target)` for every
//! candidate at or after the frame's cursor and every legal target, then
//! `DONE`. A candidate is an untapped, phased-in, non-summoning-sick creature
//! the attacking seat controls (CR 508.1a, 302.6); a target is a live
//! opponent or a planeswalker an opponent controls (CR 508.1b, 506.2; at four
//! seats every opponent defends). Choosing one proposes one `DeclareAttacker`
//! through `act` (so "whenever ... attacks" observes it, 508.1m) and moves the
//! cursor past that slot; `DONE` taps every declared attacker in one batch
//! (508.1f) and pops.
//!
//! **Requirements and restrictions** (508.1c, 508.1d): a restriction is a
//! `chars` rule bit ([`super::rule`]); a requirement is one too, with goad's
//! per-goader targets read by [`super::require`], which makes the list hold
//! only the options that reach the requirement maximum and withholds `DONE`
//! while a creature able to obey its requirement has not attacked. The
//! general solver hook is [`super::solver::attack_extendable`]. Before the
//! first decision the frame opens a CR 508.1a undo mark and closes it once
//! tapping and any attack costs (508.1f to 508.1j) complete.

use core::mem::offset_of;

use gx_state::event::emit::{DECLARE_HAD_TO, combat_flag, combat_role};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d10_combat::FrameAttackers;
use gx_state::zone::status;

use super::checks::{self, Active, company::NOBODY};
use super::company::{Fit, Whole};
use super::pay::Layout as PayLayout;
use super::with_one::WithOne;
use super::{SlotSet, TARGET_OBJ, Unit, afford, kw, operand, split, ty};
use crate::control::cast::origin::{exile_permit, permit::Point};
use crate::control::step::{propose_one, stage};
use crate::control::{
    Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError,
};
use crate::legal::{Sink, arg_of, class, class_of, code};
use gx_prog::combat::attack_despite;
use gx_prog::spell::Pips;

/// The frame's stages (its header `pc`).
pub mod pc {
    /// Offer one more attacker, or finish (CR 508.1a-508.1d).
    pub const DECLARE: u16 = 0;
    /// Tap the attackers (CR 508.1f).
    pub const TAP: u16 = 1;
    /// Pop.
    pub const POP: u16 = 2;
    /// Lock the total cost to attack (CR 508.1h).
    pub const TOTAL: u16 = 3;
    /// Mana window for attack costs (CR 508.1i).
    pub const MANA: u16 = 4;
    /// Pay locked attack costs or roll back to the 508.1a undo mark (CR 508.1j).
    pub const PAY: u16 = 5;
    /// Observe all declared attackers in one closing batch (CR 508.1k, 508.1m, 508.2a).
    pub const OBSERVE: u16 = 6;
    /// Choose optional attack exert costs (CR 508.1g, 701.43d).
    pub const EXERT: u16 = 7;
    /// Announce the bands (CR 508.1e).
    pub const BAND: u16 = 8;
    /// Choose the creature each enlist attacker taps (CR 702.154a).
    pub const ENLIST: u16 = 9;
}

/// Bits of `FrameAttackers.flags`.
mod flag {
    /// The 508.1a undo mark in `mark` is currently open.
    pub const MARKED: u8 = 1 << 0;
}

/// Bits 1 and 2 of the `flags` of this frame and of `DeclareBlockers`: how often the declaration
/// was taken back because its company could not be paid ([`give_up`]). A stopgap: the bits and the
/// limit go out once the payment question judges the costs of several creatures as one (CR 508.1h).
const BACK: u8 = 0b110;
/// Taken back this often, a declaration counts no company with a cost any more.
const MOST_BACK: u8 = 3;

const H: usize = FrameHeader::SIZE;
pub(super) const SEAT: usize = offset_of!(FrameAttackers, seat);
const FLAGS: usize = offset_of!(FrameAttackers, flags);
pub(super) const CURSOR: usize = offset_of!(FrameAttackers, cursor);
const DECLARED: usize = offset_of!(FrameAttackers, declared);
const MARK: usize = offset_of!(FrameAttackers, mark);
/// The 8-byte locked attack cost plan stored in `FrameAttackers.reserve`.
const PLAN: usize = offset_of!(FrameAttackers, reserve);

pub(super) const PAY_LAYOUT: PayLayout = PayLayout {
    seat: SEAT,
    flags: FLAGS,
    mark: MARK,
    plan: PLAN,
    marked_bit: flag::MARKED,
    pay_pc: pc::PAY,
    block: false,
};

/// Returns the open undo mark handle of the `DeclareAttackers` frame at
/// `base` and the frame's attacking seat, if a mark is open (CR 508.1a,
/// 800.4a; a concession rolls back only a leaver's, #433).
pub fn open_mark_handle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    base: usize,
) -> Option<(u32, u8)> {
    let fl = cx.read(base + FLAGS, 1) as u8;
    (fl & flag::MARKED != 0).then(|| {
        (
            cx.read(base + MARK, 4) as u32,
            cx.read(base + SEAT, 1) as u8,
        )
    })
}

/// Pushes the frame for attacking seat `seat` (CR 508.1).
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<u16, StepError> {
    let mut body = [0u8; FrameAttackers::SIZE - H];
    if let Some(b) = body.get_mut(SEAT - H) {
        *b = seat;
    }
    cx.push(FrameKind::DeclareAttackers, pc::DECLARE, &body)
}

/// The frame's handler.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    match f.pc {
        pc::DECLARE => {
            let seat = cx.read(f.at as usize + SEAT, 1) as u8;
            super::pull(cx)?;
            // The list is made once: `pose` takes it from `env.legal`.
            let n = crate::legal::listed(cx, |cx, s| {
                if options(cx, f, s)? && s.count() != 0 {
                    s.push(code(class::DONE, 0));
                }
                Ok(())
            })?;
            if n != 0 {
                // CR 508.1a: always open the undo mark before the first
                // declare-attackers decision (508.1a, 734.1).
                super::pay::ensure_mark(cx, f, PAY_LAYOUT)?;
                let ask = Ask {
                    seat,
                    answerer: seat,
                    kind: DecisionKind::DeclareAttackers,
                };
                crate::legal::keep_listed(cx.env.legal_tag, n);
                return Ok(Flow::Decide(ask));
            }
            if cx.read(f.at as usize + DECLARED, 2) != 0
                && cx.env.derive.prog.has_combat_checks()
                && owes(cx, f)
            {
                return give_up(cx, f, PAY_LAYOUT);
            }
            let next = super::band::after_declare(cx, f)?;
            cx.set_pc(f.at, next)?;
        }
        pc::TAP => {
            let declared = cx.read(f.at as usize + DECLARED, 2) != 0;
            let next = if declared && cx.env.derive.prog.has_combat_checks() {
                cx.set(f.at as usize + CURSOR, 2, 0)?;
                pc::EXERT
            } else if cx.env.derive.prog.has_combat_checks() {
                pc::TOTAL
            } else {
                pc::OBSERVE
            };
            cx.set_pc(f.at, next)?;
            super::attack_tap::tap(cx, f.at)?;
        }
        pc::EXERT => return super::exert::run(cx, f),
        pc::ENLIST => return super::enlist::run(cx, f),
        pc::BAND => return super::band::run(cx, f),
        pc::TOTAL => total_cost(cx, f)?,
        pc::MANA | pc::PAY => return super::pay::open(cx, f, PAY_LAYOUT),
        pc::OBSERVE => {
            super::pay::close_if_marked(cx, f, PAY_LAYOUT)?;
            cx.set_pc(f.at, pc::POP)?;
            observe(cx, f.at)?;
        }
        _ => cx.pop()?,
    }
    Ok(Flow::Continue)
}

/// A declaration that nothing can make legal is taken back whole and starts again (CR 508.1, 734.1):
/// the attackers whose company has a cost make the mana for it together or not at all.
#[cold]
pub(super) fn give_up<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    lay: PayLayout,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + lay.flags, 1) as u8;
    if fl & lay.marked_bit == 0 {
        return Err(StepError::OutOfRange);
    }
    let h = gx_state::journal::MarkHandle(cx.read(at + lay.mark, 4) as u32);
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    let n = (((fl & BACK) >> 1) + 1).min(MOST_BACK);
    let fl = cx.read(at + lay.flags, 1) as u8;
    cx.set(at + lay.flags, 1, u64::from(fl & !BACK | n << 1))?;
    Ok(Flow::Continue)
}

/// Whether company that has a cost still counts in the declaration being made. After the third one
/// that was taken back only those that can be completed are offered, so it comes to an end whoever
/// answers.
#[cold]
pub(super) fn counts_paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let Some(f) = cx.top() else {
        return true;
    };
    let flags = match f.kind {
        FrameKind::DeclareAttackers => FLAGS,
        FrameKind::DeclareBlockers => super::block::PAY_LAYOUT.flags,
        _ => return true,
    };
    let n = (cx.read(f.at as usize + flags, 1) as u8 & BACK) >> 1;
    // Engine point (CR 734.1): wrong, the same declaration is offered for ever.
    n < MOST_BACK || gx_state::mutant::on("company-taken-back-for-ever")
}

/// The next defending player starts anew ([`give_up`]).
pub(super) fn forget_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<(), StepError> {
    let fl = cx.read(at, 1) as u8;
    if fl & BACK != 0 {
        cx.set(at, 1, u64::from(fl & !BACK))?;
    }
    Ok(())
}

/// CR 508.1h: locks the total attack cost into the frame's plan bytes; with no
/// cost, closes any open mark and pops.
fn total_cost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    super::pull(cx)?;
    let active = checks::Active::collect(cx);
    let total = checks::declared_attack_cost(cx, &active);
    if checks::is_zero(&total) {
        super::pay::close_if_marked(cx, f, PAY_LAYOUT)?;
        cx.set_pc(f.at, pc::OBSERVE)
    } else {
        super::pay::store_plan(cx, f, PAY_LAYOUT, total)?;
        super::pay::enter(cx, f.at, pc::MANA)
    }
}

/// The legal list: `ATTACK` codes in slot then target order, then `DONE`; at
/// `pc::MANA`, the 508.1i mana window; at `pc::PAY`, which mana is spent (118.3a).
#[inline(never)]
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if matches!(f.pc, pc::MANA | pc::PAY) {
        return super::pay::window(cx, f, PAY_LAYOUT, sink);
    }
    if f.pc == pc::EXERT {
        super::exert::enumerate(sink);
        return Ok(());
    }
    if f.pc == pc::ENLIST {
        return super::enlist::enumerate(cx, f, sink);
    }
    if f.pc == pc::BAND {
        return super::band::enumerate(cx, f, sink);
    }
    super::pull(cx)?;
    if options(cx, f, sink)? {
        sink.push(code(class::DONE, 0));
    }
    Ok(())
}

/// Shared per-listing facts for `DeclareAttackers`.
pub(super) struct Scan {
    pub(super) seat: u8,
    pub(super) walkers: SlotSet,
    pub(super) active: Active,
    pub(super) base_cost: Pips,
    /// What the attacking player has to do with some creature of theirs (CR 508.1d).
    pub(super) one: WithOne,
}

impl Scan {
    pub(super) fn build<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        field: &SlotSet,
    ) -> Self {
        let walkers = walkers(cx, seat, field);
        let active = checks::Active::collect(cx);
        let base_cost = checks::declared_attack_cost(cx, &active);
        let one = WithOne::of(cx, seat);
        Self {
            one,
            seat,
            walkers,
            active,
            base_cost,
        }
    }
}

/// Pushes every `ATTACK` code; `Ok(false)` once the sink stopped. Caller pulled `chars`.
fn options<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let from = cx.read(f.at as usize + CURSOR, 2) as usize;
    // One pass over the battlefield for the candidates and one for the
    // planeswalkers they may attack, not a slot scan per candidate (F39).
    let field = super::field(cx);
    let scan = Scan::build(cx, seat, &field);
    let mut unless = super::rule::UnlessCache::EMPTY;
    // CR 508.1d: the first candidate with a tax-free requirement stands in the
    // way of every later slot and of `DONE` until it attacks.
    let whole = Whole::of(cx, &field, &scan, &mut unless);
    let owed = if whole.is_some() {
        None
    } else {
        required(cx, &field, from, &scan, &mut unless)
    };
    let mut offers = afford::Offers::of(&scan);
    for slot in super::members(&field, from) {
        if owed.is_some_and(|o| slot > o) {
            break;
        }
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        if !candidate(cx, &scan.active, &u, seat, &mut unless) {
            continue;
        }
        let fit = match &whole {
            Some(w) => Some(w.fit(cx, &scan, &u, (slot + 1, &NOBODY))?),
            None => None,
        };
        if !targets(cx, (&scan, &mut offers, fit.as_ref()), &u, sink)? {
            return Ok(false);
        }
    }
    let ended = whole.as_ref().is_none_or(Whole::done);
    Ok(afford::finish(cx, &mut offers, sink)? && owed.is_none() && ended)
}

/// The first slot at or after `from` holding a candidate that attacks each
/// combat if able (CR 508.1d) with at least one tax-free legal target.
fn required<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    field: &SlotSet,
    from: usize,
    scan: &Scan,
    unless: &mut super::rule::UnlessCache,
) -> Option<usize> {
    if !possible(cx, scan.seat, &scan.active) {
        return None;
    }
    super::members(field, from)
        .find(|&slot| super::unit(cx, slot).is_some_and(|u| owed_at(cx, &u, scan, unless)))
}

/// Whether a CR 508.1d requirement can stand in the way at all: the program
/// has a rule, a rule row or an active attack-requirement check, and the attacking seat has a
/// live opponent to attack.
pub(super) fn possible<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    active: &Active,
) -> bool {
    // `has_turn_rules`: an `ATTACK_NEXT_TURN` row may name an object to attack (CR 508.1d).
    (cx.env.derive.prog.has_rules()
        || cx.env.derive.prog.has_turn_rules()
        || active.has_attack_reqs())
        && cx.live_mask() & !(1 << seat) != 0
}

/// CR 508.1d: `u` must attack now, and has at least one tax-free legal target
/// that obeys a requirement.
pub(super) fn owed_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    scan: &Scan,
    unless: &mut super::rule::UnlessCache,
) -> bool {
    // Engine point (CR 508.1c, 508.1d): the wrong engine owes an object requirement
    // to a creature that cannot attack.
    let forced = gx_state::mutant::on("attack-next-turn-forces-the-unable")
        && super::require::attack_object(cx, u);
    if !forced && !candidate(cx, &scan.active, u, scan.seat, unless) {
        return false;
    }
    let must = super::require::must_attack(cx, u);
    if !must
        && !scan.active.has_attack_reqs()
        && !super::require::attack_player(cx, u)
        && !super::require::attack_object(cx, u)
    {
        return false;
    }
    // CR 508.1c, 508.1d: a creature with no defender it may attack is not owed.
    (must
        && !scan.active.has_attack_costs()
        && (!scan.active.has_attack_where()
            // Engine point (CR 508.1d): the wrong engine owes it with nowhere to go.
            || gx_state::mutant::on("attack-where-owed")
            || scan.active.has_defender(cx, u, scan.seat, &scan.walkers)))
        || super::require::pref(cx, u, scan.seat, &scan.walkers, &scan.active).has_free()
}

/// Every `ATTACK` code from the cursor, ignoring CR 508.1d's ordering cut, and
/// which candidates must attack: for drivers that pose every attacker at once.
/// The engine's own list (`enumerate`) stays cut. Caller pulled `chars`;
/// `owed` gains bit `slot` for every candidate [`owed_at`] holds for. Returns
/// `false` once the sink stopped.
pub fn every_candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
    owed: &mut SlotSet,
) -> bool {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let from = cx.read(f.at as usize + CURSOR, 2) as usize;
    let field = super::field(cx);
    let scan = Scan::build(cx, seat, &field);
    let mut unless = super::rule::UnlessCache::EMPTY;
    let req = possible(cx, seat, &scan.active);
    let whole = Whole::of(cx, &field, &scan, &mut unless);
    let mut offers = afford::Offers::of(&scan);
    for slot in super::members(&field, from) {
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        if !candidate(cx, &scan.active, &u, seat, &mut unless) {
            continue;
        }
        let must = match &whole {
            Some(w) => {
                let mut me = NOBODY;
                super::set_slot(&mut me, u.obj.slot);
                !w.goes_on(from, &me)
            }
            None => req && owed_at(cx, &u, &scan, &mut unless),
        };
        if must && let Some(w) = owed.get_mut(slot / 32) {
            *w |= 1 << (slot % 32);
        }
        let fit = match &whole {
            Some(w) => match w.fit(cx, &scan, &u, (from, &NOBODY)) {
                Ok(fit) => Some(fit),
                Err(_) => return false,
            },
            None => None,
        };
        if !targets(cx, (&scan, &mut offers, fit.as_ref()), &u, sink).unwrap_or(false) {
            return false;
        }
    }
    afford::finish(cx, &mut offers, sink).unwrap_or(false)
}

/// The planeswalkers and battles on `field` that `seat` may attack: a live
/// opponent's planeswalker, or a battle whose protector is a live opponent
/// (CR 508.1b, 310.9b — a Siege's controller may attack it).
#[inline(never)]
fn walkers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    field: &SlotSet,
) -> SlotSet {
    let live = cx.live_mask();
    let mut set = [0u32; super::super::activate::SLOT_WORDS];
    for p in super::members(field, 0) {
        let enemy = super::unit(cx, p).is_some_and(|w| {
            w.types & (ty::PLANESWALKER | ty::BATTLE) != 0 && w.attackable_by(seat, live)
        });
        if enemy && let Some(w) = set.get_mut(p / 32) {
            *w |= 1 << (p % 32);
        }
    }
    set
}

/// CR 508.1a: an untapped creature `seat` controls that is not attacking,
/// has no defender, or a rule lets it attack although it has (702.3b, 609.4: it keeps the keyword) and is not summoning sick unless it has haste
/// (302.6, 702.10b).
pub(super) fn candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    u: &Unit,
    seat: u8,
    unless: &mut super::rule::UnlessCache,
) -> bool {
    if u.controller != seat
        || u.types & ty::CREATURE == 0
        // CR 609.4: what a check passes over keeps it from some defenders only (`Active::may_attack`).
        || barred(cx, u) & !active.passed_over() != 0
        || u.status & (status::ATTACKING | status::BLOCKING) != 0
        || (u.status & status::TAPPED != 0 && !tapped_haste_point(u))
        || (active.has_only_these() && active.left_out(cx, u))
    {
        return false;
    }
    // CR 508.1, 613.11: a rule that keeps it from attacking (the rule family's).
    super::rule::may_attack(cx, u, seat, unless) && super::attack_ext::extra(cx, u, seat)
}

/// What of itself keeps `u` from attacking, as [`attack_despite`] bits: that it is summoning sick with no haste (CR
/// 302.6, 702.10b), and defender (702.3b) where no rule lets it attack anyone.
#[inline]
pub(super) fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> u8 {
    let sick = u.status & status::SICK != 0
        && (!super::rule::hasty(u)
            || (gx_state::mutant::LIVE && super::rule::taken_haste_unread(cx, u)));
    let defends = u.any(kw::DEFENDER) && !super::rule::ignore_defender(cx, u);
    (u8::from(sick) * attack_despite::SICK) | (u8::from(defends) * attack_despite::DEFENDER)
}

/// Engine point (CR 702.10b): wrong, a tapped creature with haste may
/// attack, as if haste lifted more than summoning sickness. Debug builds only.
#[cold]
fn tapped_haste_point(u: &Unit) -> bool {
    gx_state::mutant::on("haste-attacker-may-be-tapped") && u.any(kw::HASTE)
}

/// Pushes `slot`'s `ATTACK` codes: each live opponent, then each planeswalker
/// an opponent controls, in slot order (CR 508.1b).
pub(super) fn targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (scan, offers, fit): (&Scan, &mut Option<afford::Offers>, Option<&Fit>),
    u: &Unit,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let slot = u.obj.slot;
    let live = cx.live_mask();
    let n = cx.seats();
    // CR 508.1d, 701.15b: a required attacker goes where it obeys the most.
    let pref = (super::require::required(cx, u) || scan.active.has_attack_reqs())
        .then(|| super::require::pref(cx, u, scan.seat, &scan.walkers, &scan.active));
    let ok = |t: u32, on: u8| {
        // A creature may obey fewer of its own requirements for one of its player's: `fit` judges that.
        (scan.one.weighs() || pref.as_ref().is_none_or(|p| p.allows(t)))
            && fit.is_none_or(|f| f.allows(pref.as_ref().map_or(0, |p| p.obeyed(t)), on))
    };
    for s in 0..n as u8 {
        if s == scan.seat
            || super::attack_ext::wrong_range(scan.seat, s, n)
            || live & (1 << s) == 0
            || !ok(s as u32, scan.one.place(cx, s as u32))
            || !scan.active.may_attack(cx, u, checks::Defending::Player(s))
        {
            continue;
        }
        let cost = (scan.active.attack_cost(cx, u, checks::Defending::Player(s))).pips;
        let way = (code(class::ATTACK, operand(slot, s as u32)), u);
        if super::solver::attack_extendable(slot, s as u32)
            && !afford::offer(cx, offers, way, (&scan.base_cost, &cost), sink)?
        {
            return Ok(false);
        }
    }
    for p in super::members(&scan.walkers, 0) {
        let t = TARGET_OBJ + p as u32;
        let on = scan.one.place(cx, t);
        if !ok(t, on) {
            continue;
        }
        let Some(w) = super::unit(cx, p) else {
            continue;
        };
        if Active::of_walker(&w).is_some_and(|d| !scan.active.may_attack(cx, u, d)) {
            continue;
        }
        let at = checks::Defending::Permanent {
            seat: w.controller,
            walker: true,
            ctl: w.controller,
            slot: w.obj.slot,
        };
        let cost = scan.active.attack_cost(cx, u, at).pips;
        // The planeswalker targets ask the solver too (CR 508.1c; F30).
        let way = (code(class::ATTACK, operand(slot, t)), u);
        if super::solver::attack_extendable(slot, t)
            && !afford::offer(cx, offers, way, (&scan.base_cost, &cost), sink)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `ATTACK(arg)` is in the frame's current list: the same tests
/// [`options`] runs, for one slot and one target. Caller pulled `chars`.
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    arg: u32,
) -> Result<bool, StepError> {
    let (slot, t) = split(arg);
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let from = cx.read(f.at as usize + CURSOR, 2) as usize;
    let live = cx.live_mask();
    let mut unless = super::rule::UnlessCache::EMPTY;
    if (slot as usize) < from {
        return Ok(false);
    }
    let field = super::field(cx);
    let scan = Scan::build(cx, seat, &field);
    let Some(u) = super::unit(cx, slot as usize)
        .filter(|u| candidate(cx, &scan.active, u, seat, &mut unless))
    else {
        return Ok(false);
    };
    // CR 508.1d, 701.15b: not past a required attacker, and only targets that
    // obey at least as many requirements as the best tax-free target.
    if let Some(w) = Whole::of(cx, &field, &scan, &mut unless) {
        let asked = super::require::required(cx, &u) || scan.active.has_attack_reqs();
        let n = if asked {
            super::require::pref(cx, &u, seat, &scan.walkers, &scan.active).obeyed(t)
        } else {
            0
        };
        if !w
            .fit(cx, &scan, &u, (slot as usize + 1, &NOBODY))?
            .allows(n, scan.one.place(cx, t))
        {
            return Ok(false);
        }
    } else if required(cx, &field, from, &scan, &mut unless).is_some_and(|o| slot as usize > o) {
        return Ok(false);
    }
    if !scan.one.weighs()
        && (super::require::required(cx, &u) || scan.active.has_attack_reqs())
        && !super::require::pref(cx, &u, seat, &scan.walkers, &scan.active).allows(t)
    {
        return Ok(false);
    }
    if t < TARGET_OBJ {
        let valid =
            t as usize != seat as usize && (t as usize) < cx.seats() && live & (1 << t) != 0;
        let cost = (scan.active)
            .attack_cost(cx, &u, checks::Defending::Player(t as u8))
            .pips;
        return Ok(valid
            && scan
                .active
                .may_attack(cx, &u, checks::Defending::Player(t as u8))
            && afford::can_afford_once(cx, (seat, &u), (&scan.base_cost, &cost))?
            && super::solver::attack_extendable(slot, t));
    }
    let Some(w) = super::unit(cx, (t - TARGET_OBJ) as usize)
        .filter(|w| w.types & (ty::PLANESWALKER | ty::BATTLE) != 0)
    else {
        return Ok(false);
    };
    let Some(d) = w.defending_seat().filter(|_| w.attackable_by(seat, live)) else {
        return Ok(false);
    };
    let def = checks::Defending::Permanent {
        seat: d,
        walker: w.types & ty::PLANESWALKER != 0,
        ctl: w.controller,
        slot: w.obj.slot,
    };
    let cost = scan.active.attack_cost(cx, &u, def).pips;
    Ok(scan.active.may_attack(cx, &u, def)
        && afford::can_afford_once(cx, (seat, &u), (&scan.base_cost, &cost))?
        && super::solver::attack_extendable(slot, t))
}

/// The answer: `ATTACK` proposes one `DeclareAttacker` (the cursor moves on
/// first, so a suspended batch never repeats); `DONE` moves to tapping; at
/// `pc::MANA` and `pc::PAY`, answers the 508.1i mana window or which mana is spent.
#[inline(never)]
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if matches!(f.pc, pc::MANA | pc::PAY) {
        return super::pay::answer(cx, f, PAY_LAYOUT, action);
    }
    if f.pc == pc::EXERT {
        return super::exert::resume(cx, f, action);
    }
    if f.pc == pc::ENLIST {
        return super::enlist::resume(cx, f, action);
    }
    if f.pc == pc::BAND {
        return super::band::resume(cx, f, action);
    }
    super::pull(cx)?;
    match class_of(action) {
        class::DONE if owes(cx, f) => Err(StepError::OutOfRange),
        class::DONE => {
            let next = super::band::after_declare(cx, f)?;
            cx.set_pc(f.at, next)
        }
        class::ATTACK if offered(cx, f, arg_of(action))? => declare(cx, f, arg_of(action)),
        _ => Err(StepError::OutOfRange),
    }
}

/// Whether a required attacker has not attacked yet (CR 508.1d): the
/// declaration cannot end. Caller pulled `chars`.
fn owes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let from = cx.read(f.at as usize + CURSOR, 2) as usize;
    let field = super::field(cx);
    let scan = Scan::build(cx, seat, &field);
    let mut unless = super::rule::UnlessCache::EMPTY;
    match Whole::of(cx, &field, &scan, &mut unless) {
        Some(w) => !w.done(),
        None => required(cx, &field, from, &scan, &mut unless).is_some(),
    }
}

/// Engine point (CR 508.1m, 508.2a): observe each attacker in its own batch
/// instead of holding attack-trigger observation to the closing batch.
#[inline]
fn per_attacker_mutant() -> bool {
    gx_state::mutant::on("attack-trigger-per-attacker")
}

fn declare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    arg: u32,
) -> Result<(), StepError> {
    let (slot, t) = split(arg);
    let at = f.at as usize;
    cx.set(at + CURSOR, 2, slot as u64 + 1)?;
    let k = cx.read(at + DECLARED, 2);
    cx.set(at + DECLARED, 2, k.saturating_add(1))?;
    let obj = live_ref(cx, slot).ok_or(StepError::OutOfRange)?;
    let seat = cx.read(at + SEAT, 1) as u8;
    // The seats are layer 2's (D12, CR 508.1a, 508.1b): the attacking
    // player, and a planeswalker's or battle's controller in `chars`.
    let (target, def) = if t < TARGET_OBJ {
        super::attack_ext::declared_seat(seat, t, cx.seats())
    } else {
        let p = (t - TARGET_OBJ) as u16;
        let def = super::unit(cx, usize::from(p))
            .and_then(|w| w.defending_seat())
            .ok_or(StepError::OutOfRange)?;
        let r = live_ref(cx, p).ok_or(StepError::OutOfRange)?;
        (r.to_u32(), def)
    };
    // CR 506.7: an effect requiring it to attack, as attackers are declared.
    let had_to = !gx_state::mutant::on("had-to-attack-never-set")
        && (gx_state::mutant::on("had-to-attack-by-choice")
            || super::unit(cx, usize::from(slot))
                .is_some_and(|u| super::require::required(cx, &u)));
    let ev = Event::new(K::DeclareAttacker, 0)
        .with_a(obj.to_u32())
        .with_b(target)
        .with_seat(seat)
        .with_c(u32::from(def) + 1)
        .with_flags(if had_to { DECLARE_HAD_TO } else { 0 });
    if per_attacker_mutant() {
        propose_one(cx, f.at, ev)?;
    } else {
        let b = cx.batch()?;
        let ev = Event { batch: b, ..ev };
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

fn live_ref<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<ObjRef> {
    let r = cx.g.regions();
    let s = r.slots.get(slot as usize)?;
    (s.incarnation != 0).then_some(ObjRef {
        slot,
        incarnation: s.incarnation,
    })
}

/// CR 508.1k, 508.1m, 508.2a: observes all declared attackers together in one
/// closing batch after every attacker is in the attacking state and
/// characteristics are derived. When a single creature attacks alone
/// (CR 506.5), pends exalted triggers (CR 702.83a; point: any count, 702.83b).
fn observe<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<(), StepError> {
    if cx.read(at as usize + DECLARED, 2) == 0 {
        return Ok(());
    }
    super::pull(cx)?;
    let seat = cx.read(at as usize + SEAT, 1) as u8;
    let n = cx.seats();
    let mut k = 0usize;
    let mut lone = Event::ZERO;
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        if c.flags & combat_flag::ENTERED != 0 || !super::is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        let def = super::target_seat(cx, n, c.declared_target).map_or(0, |d| u32::from(d) + 1);
        let ev = Event::new(K::DeclareAttacker, 0)
            .with_a(c.obj)
            .with_b(c.declared_target)
            .with_seat(seat)
            .with_c(def);
        stage(cx, k, ev)?;
        lone = ev;
        k += 1;
    }
    if k == 0 {
        return Ok(());
    }
    let attackers = k;
    if exile_permit::some_permission(cx) {
        for i in 0..super::n_rows(cx.g) {
            if let Some(c) = super::row(cx.g, i)
                && c.flags & combat_flag::ENTERED == 0
                && super::is(cx.g, &c, combat_role::ATTACKER)
            {
                exile_permit::at(cx, Point::Attack(c.obj))?;
            }
        }
    }
    if cx.env.derive.prog.has_combat_checks() {
        super::exert::apply_and_pend(cx, seat, &mut k)?;
        super::enlist::pend_all(cx, seat)?;
    }
    if !per_attacker_mutant() {
        let env = &mut *cx.env;
        let rows = env.staged.get(..k).unwrap_or(&[]);
        crate::trigger::observe_batch::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows)
            .map_err(crate::trigger::step_error)?;
    }
    for j in 0..attackers {
        let Some(ev) = cx.env.staged.get(j).copied() else {
            continue;
        };
        let prog = cx.env.derive.prog;
        crate::trigger::keyword::decayed_attacks::<J, L, G>(cx.g, cx.d, cx.log, seat, &ev, prog)
            .map_err(crate::trigger::step_error)?;
    }
    if attackers == 1 || gx_state::mutant::on("exalted-on-two-attackers") {
        crate::trigger::keyword::exalted_attacks_alone::<J, L, G>(
            cx.g,
            cx.d,
            cx.log,
            seat,
            &lone,
            cx.env.derive.prog,
        )
        .map_err(crate::trigger::step_error)?;
    }
    Ok(())
}
