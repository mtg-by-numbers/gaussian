//! `gx-compile::routine::targets`: structural count of target registers read by
//! a routine body (CR 115.1) and the mask of target indexes whose properties,
//! controller or owner the body reads (CR 608.2h).
//!
//! Walks the body's own effects, values, filters, and conditions — never
//! descending into a created token's `TokenFace::abilities`, whose targets
//! belong to the token's own abilities rather than the enclosing routine
//! (CR 111.1, 115.1).

mod branch;
pub(super) mod history;
pub(super) mod leaf;
mod paid_by;
mod reads;
use crate::filter::Refusal;
use branch::{branches, exclusive_lists, exclusive_modes, for_each_object, for_each_player};
use gx_ir::arith::Expr::{
    self, Devoured, ManaSpentColours, ManaSpentFrom, ManaSpentMaxColour, OpponentsAttacked, Speed,
    StartingLife,
};
use gx_ir::effect::{Body, Carries, Counter, Effect, LifeFor, Recipient, Target};
use gx_ir::filter::Filter::{
    AbilityOf, AttachedTo, AttachedToMatching, BlockedBy, BlockingObject, CreatedWith, Crewed,
    CrewedBy, DealtDamageTo, ExiledWith, HasAttached, HasTargetMatching, Not, NthCast, SameObject,
    SharesNameWith, SharesWith, WasDealtDamageBy,
};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::secret::Answer;
use gx_ir::value::Value;
use leaf::{continuous, cost, damage_excess, discard, library, measure, modal_pick, tokens};
pub(crate) use reads::paid_cond;
use reads::{damage_from, may_by, note_paid_cond};

mod seam;

/// What one walk of a body found. `routine::asof` turns it into the body's plan.
#[derive(Default)]
pub(super) struct Seen {
    /// Every object reference met, in body order, with what is read of it (`asof::Tag`).
    pub(super) refs: Vec<(ObjRef, super::asof::Read)>,
    hi: u8,
    mask: u8,
    /// Target indexes whose divided share is read (`Value::Share`, CR 601.2d).
    share: u8,
    pub(super) info: u8,
    pub(super) moved: u8,
    /// Bit mask of effect indexes `k` read as `ObjSet::Moved*` / `MovedBefore`.
    pub(super) this_way: u8,
    /// Bit `k` set: the group effect `k` acted on is read (`ObjSet::Affected`).
    affected: u8,
    /// Bit mask of effect indexes `k` read as `ObjSet::MovedBefore(k, _)` (LKI capture).
    pub(super) this_way_lki: u8,
    /// A moved set is read as it is now, whichever effect moved it (`KEPT` has no bit above).
    live_moved: bool,
    /// The sets a pick kept (`Moved(k)`, `k >= KEPT`) that an instruction acts on as its operand,
    /// not reads inside a number, a filter or a condition (CR 608.2b, 608.2h).
    acted_kept: Vec<u8>,
    /// The walk is inside a number, a filter or a condition: a set read there is information.
    reading: bool,
    /// Bit mask of effect indexes `i` read as `Expr::Performed(i)`.
    performed: u8,
    /// The excess damage it reads (`Expr::Excess`), once each.
    excess: Vec<super::excess::Key>,
    /// The body reads `Expr::Performed(CARRIED)` (`reflexive`).
    carried: bool,
    /// The body reads `Expr::EventAmount`.
    event_amount: bool,
    /// The X of the event's spell or cycling ability (`Expr::CastSpellX`, CR 107.3).
    event_x: bool,
    /// The properties it reads as `Expr::Sum(p, Moved(CARRIED))`, once each.
    carries: Vec<Prop>,
    /// The other numbers it reads of a set at `CARRIED` (`reflexive::of_the_moved`), once each.
    taken: Vec<Value>,
    /// The body reads `Expr::TimesResolved` (`resolved`).
    resolved: bool,
    returned: u8,
    /// Bit mask of targets an instruction walked so far moved, in any branch
    /// (unlike `returned`, which a branch resets).
    moved_any: u8,
    pub(super) ctl: leaf::Ctl,
    /// Bit mask of targets read as `TargetBecame` before any move of them.
    pub(super) became_early: u8,
    pub(super) info_after_return: u8,
    /// Bit mask of cost part indexes `0..8` read as `Expr::Of(p, Paid(k))` (CR 400.7j).
    paid: u8,
    /// The first property `p` those reads name (the ability's X).
    paid_prop: Option<Prop>,
    /// A second, different property of the same object (the choice run's
    /// word 0, CR 602.2b).
    paid_second: Option<Prop>,
    /// A `Paid` reference in any other position: no engine form (CR 400.7j).
    paid_other: bool,
    /// The `(cost part, filter)` test `Cond::Is(ObjRef::Paid(k), f)` makes of a
    /// paid object before it moves (CR 400.7j, 608.2h).
    paid_cond: Option<(u8, Vec<Filter>)>,
    /// Bit mask of cost part indexes `0..8` whose attacked defender is read by
    /// `Effect::PutSelfAttacking` (CR 702.49c, 400.7j).
    paid_attacked: u8,
    /// Bit masks of cost part indexes `0..8` whose post-move object a delayed
    /// trigger (`.0`) or token copy (`.1`) holds (CR 603.7c, 400.7j, 707.2).
    paid_held: (u8, u8),
    /// A read of the triggering event or of a bound value ([`reads_outer`]).
    outer: bool,
    /// A read of the event's group (`ObjSet::EventGroup`, [`reads_event_group`]).
    event_group: bool,
    /// A read of the event's object (`ObjRef::EventSubject`, [`reads_event_object`]).
    event_object: bool,
    /// The counts `Expr::CountersOn(k, Target(i))` reads, as `(k, i)` once each.
    pub(super) counted: Vec<(Option<Counter>, u8)>,
    /// An instruction met so far can have moved cards, and the reads of an earlier
    /// move, each with whether it was met after such an instruction (`look_back`, CR 608.2i).
    pub(super) stirred: bool,
    pub(super) back: Vec<(Value, bool)>,
    /// The history tests a condition makes of a target ([`history`]).
    history: Vec<(u8, Filter)>,
    /// What `Expr::WereAttached` counts, once each ([`were_attached`]).
    attached: Vec<Filter>,
    /// The first link a set or a test of the body reads (`Filter::ExiledWith`, CR 607.2a).
    linked: Option<u8>,
    /// A set or a test of the body reads `Filter::CreatedWith` (CR 607.2c).
    created: bool,
    /// The body's own object was moved so far, and a test of its cast came after that
    /// ([`asks_cast_after_move`]).
    source_moved: bool,
    cast_after_move: bool,
}

/// The first link a set or a test anywhere in `b`, its targets among them, reads (CR 607.2a).
pub(super) fn linked(b: &Body) -> Option<u8> {
    outside(b).linked
}

/// Whether a set or a test anywhere in `b`, the delayed triggers it makes among them, asks for the tokens created
/// with its source (CR 607.2c, 603.7d).
pub(super) fn asks_created(b: &Body) -> bool {
    let delayed = |e: &&Effect| matches!(e, Effect::DelayedTrigger(d) if asks_created(&d.body));
    outside(b).created || crate::walk::all(&b.effects).iter().any(delayed)
}

/// Whether `b`, or a delayed trigger it makes, asks for the cards exiled with its source (CR 607.2a, 603.7d).
pub(super) fn asks_exiled(b: &Body) -> bool {
    let delayed = |e: &&Effect| matches!(e, Effect::DelayedTrigger(d) if asks_exiled(&d.body));
    linked(b).is_some() || crate::walk::all(&b.effects).iter().any(delayed)
}

/// The link of the exiled cards that `f` asks about.
pub(super) fn linked_in(f: &Filter) -> Option<u8> {
    let mut seen = Seen::default();
    filter(f, &mut seen);
    seen.linked
}

/// Bit mask of target indexes `0..8` referenced anywhere in `list`.
pub(crate) fn mask(list: &[Effect]) -> u8 {
    let mut seen = Seen::default();
    effects(list, &mut seen);
    seen.mask
}

/// Bit mask of target indexes `0..8` the player reference `p` reads.
pub(crate) fn player_mask(p: PlayerRef) -> u8 {
    let mut seen = Seen::default();
    player_ref(p, &mut seen);
    seen.mask
}

/// Bit mask of target indexes `0..8` whose divided share `list` reads.
pub(crate) fn share_mask(list: &[Effect]) -> u8 {
    let mut seen = Seen::default();
    effects(list, &mut seen);
    seen.share
}

/// Bit mask of target indexes `0..8` referenced anywhere in `c`.
pub(crate) fn cond_mask(c: &Cond) -> u8 {
    let mut seen = Seen::default();
    cond(c, &mut seen);
    seen.mask
}

/// The reads of an earlier move `list` makes, each with whether one of them comes after an
/// instruction that can move cards (`look_back`).
pub(super) fn reads_back(list: &[Effect]) -> Vec<(Value, bool)> {
    let mut seen = Seen::default();
    effects(list, &mut seen);
    seen.back
}

/// Whether `list` holds an instruction that can move cards (`look_back`).
pub(super) fn stirs(list: &[Effect]) -> bool {
    let mut seen = Seen::default();
    effects(list, &mut seen);
    seen.stirred
}

/// The one walk of `b`'s own effects (`asof::Plan::of`).
pub(super) fn walk(b: &Body) -> Seen {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen
}

/// One past the highest target index read by `b`'s own effects (CR 115.1).
pub(super) fn used(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.hi
}

/// Whether `v` reads the first target, and no other nor an object that a cost takes.
pub(super) fn names_the_first(v: &Value) -> bool {
    let mut seen = Seen::default();
    value(v, &mut seen);
    seen.hi == 1 && seen.paid == 0 && !seen.paid_other
}

/// Whether `v` reads a target or an object that a cost takes.
pub(super) fn names_a_choice(v: &Value) -> bool {
    let mut seen = Seen::default();
    value(v, &mut seen);
    seen.hi > 0 || seen.paid != 0 || seen.paid_other
}

/// Whether one of `list` reads a target.
pub(super) fn reads_any(list: &[Effect]) -> bool {
    let mut seen = Seen::default();
    effects(list, &mut seen);
    seen.hi > 0
}

/// Bit mask of target indexes `i` whose information the body reads: an
/// `Expr::Of(_, ObjRef::Target(i))`, a `Cond::Is(ObjRef::Target(i), _)`, a
/// `PlayerRef::ControllerOf` or `OwnerOf` of `ObjRef::Target(i)`, or an
/// `Effect::DamageFrom { source: ObjRef::Target(i), .. }`, anywhere in `b`'s
/// own effects, including a `Modal`'s modes (CR 608.2h).
pub(super) fn info_mask(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.info
}

/// Sets bit `i` of the information mask (and of `info_after_return` when
/// target `i` was already returned to the battlefield earlier in the body).
fn note_info(i: u8, seen: &mut Seen) {
    super::asof::reads(&mut seen.refs, super::asof::Read::Info);
    note(i, seen);
    if i < 8 {
        let bit = 1 << i;
        seen.info |= bit;
        if seen.returned & bit != 0 {
            seen.info_after_return |= bit;
        }
    }
}

/// Bit mask of effect indexes `i` `0..8` that `list` reads as `Expr::Performed(i)`:
/// "the life lost this way" (CR 608.2c, 119.3).
pub(super) fn performed_mask(list: &[Effect]) -> u8 {
    let mut seen = Seen::default();
    effects(list, &mut seen);
    seen.performed
}

/// The excess damage `list` reads as `Expr::Excess`, once each (CR 120.10).
pub(super) fn excess_reads(list: &[Effect]) -> Vec<super::excess::Key> {
    let mut seen = Seen::default();
    effects(list, &mut seen);
    seen.excess
}

/// What the effects, the read and the target tests of a body take from outside it.
fn outside(b: &Body) -> Seen {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    if let Some(r) = &b.read {
        value(&r.max, &mut seen);
    }
    for t in &b.targets {
        filter(&t.filter, &mut seen);
    }
    seen
}

/// Whether the body reads the amount its reflexive trigger carries
/// (`Expr::Performed(reflexive::CARRIED)` in its effects, its targets or `read`, or
/// `TotalCap::X` in its `totals`, CR 603.12).
pub(super) fn reads_carried(b: &Body) -> bool {
    outside(b).carried || b.totals.iter().any(|t| t.cap == gx_ir::effect::TotalCap::X)
}

/// The property of the one object the instruction before a reflexive trigger moved that its
/// body reads (CR 603.12, 608.2h); one number goes with the trigger, so a second refuses.
pub(super) fn carried_prop(b: &Body) -> Result<Option<Prop>, Refusal> {
    let seen = outside(b);
    let other =
        u8::from(reads_carried(b)) + u8::from(seen.event_amount) + u8::from(!seen.taken.is_empty());
    match seen.carries[..] {
        [] if other < 2 => Ok(None),
        [p] if other == 0 => Ok(Some(p)),
        _ => Err("engine:reflexive two numbers".into()),
    }
}

/// The number of the set the instruction before a reflexive trigger moved that its body reads (CR
/// 603.12, 608.2h), one alone as in [`carried_prop`].
pub(super) fn carried_number(b: &Body) -> Result<Option<Value>, Refusal> {
    let mut seen = outside(b);
    let other = reads_carried(b) || seen.event_amount || !seen.carries.is_empty();
    match (seen.taken.pop(), seen.taken.is_empty() && !other) {
        (None, _) => Ok(None),
        (v, true) => Ok(v),
        _ => Err("engine:reflexive two numbers".into()),
    }
}

/// The permanents whose number attached to the creature that died the body reads (CR 603.10a): the
/// trigger keeps one number, so a second refuses.
pub(crate) fn were_attached(b: &Body) -> Result<Option<Filter>, Refusal> {
    let mut seen = outside(b);
    match (seen.attached.pop(), seen.attached.is_empty()) {
        (f, true) => Ok(f),
        _ => Err("engine:two numbers of what was attached".into()),
    }
}

/// Whether the body reads the amount of the event its first trigger is about
/// (`Expr::EventAmount`): a reflexive trigger takes it along (CR 603.12, 603.2).
pub(super) fn reads_event_amount(b: &Body) -> bool {
    outside(b).event_amount
}

/// What the body, its targets among it, reads of the number its trigger keeps: the X of the event's
/// spell or cycling ability (`Expr::CastSpellX`), and the event's own amount.
pub(super) fn reads_event_x(b: &Body) -> (bool, bool) {
    let seen = outside(b);
    (seen.event_x, seen.event_amount)
}

/// Whether the body reads `Expr::TimesResolved` (CR 603.7h).
pub(super) fn reads_resolved(b: &Body) -> bool {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.resolved
}

/// Whether the body asks how its own object was cast after it moved that object: a spell that
/// exiled itself has the facts of its cast no more (CR 608.2h, 400.7).
pub(super) fn asks_cast_after_move(b: &Body) -> bool {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.cast_after_move
}

/// Whether the body reads what no reflexive trigger takes along (CR 603.12): the player or the destination of
/// the event that triggered it, `SourceBecame`, or a value bound outside it. The event's object is asked for
/// apart ([`reads_event_object`]).
pub(super) fn reads_outer(b: &Body) -> bool {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    if let Some(r) = &b.read {
        value(&r.max, &mut seen);
    }
    seen.outer
}

/// Whether the body reads its trigger event's group (`ObjSet::EventGroup`, CR 603.12).
pub(crate) fn reads_event_group(b: &Body) -> bool {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.event_group
}

/// Whether the body reads its trigger event's object ("that spell", `ObjRef::EventSubject`, CR 603.2).
pub(crate) fn reads_event_object(b: &Body) -> bool {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.event_object
}

/// Bit mask of the effect indexes `k` whose group `list` reads (`ObjSet::Affected`, CR 608.2c).
pub(super) fn affected(list: &[Effect]) -> u8 {
    let mut seen = Seen::default();
    effects(list, &mut seen);
    seen.affected
}

/// Bit mask of cost part indexes `k` the body reads as an object's power
/// (`Expr::Of(Prop::Power, ObjRef::Paid(k))`): the object the cost at part `k`
/// moved (CR 400.7j, 608.2h).
pub(crate) fn paid_mask(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.paid
}

/// The property the body reads of a paid object ([`paid_mask`]).
pub(crate) fn paid_prop(b: &Body) -> Option<Prop> {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.paid_prop
}

/// The second property the body reads of a paid object ([`paid_prop`] is the
/// first): it travels in the choice run of the spell or ability, not X (CR 400.7j, 602.2b). Beside
/// a test of the object, whose answer is X, it is the one property read.
pub(crate) fn paid_second(b: &Body) -> Option<Prop> {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.paid_second
        .or_else(|| seen.paid_prop.filter(|_| seen.paid_cond.is_some()))
}

/// Whether the body names a paid object anywhere but a power read: such a
/// body has no engine form (CR 400.7j).
pub(crate) fn paid_other(b: &Body) -> bool {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.paid_other
}

/// Bit mask of cost part indexes `0..8` whose attacked defender is read by
/// `Effect::PutSelfAttacking` (CR 702.49c, 400.7j).
pub(crate) fn paid_attacked_mask(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.paid_attacked
}

/// Bit masks of cost part indexes `0..8` whose post-move object a delayed
/// trigger (`.0`) or token copy (`.1`) holds (CR 603.7c, 400.7j, 707.2).
pub(crate) fn paid_held_mask(b: &Body) -> (u8, u8) {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.paid_held
}

/// Sets bit `i` of the moved mask.
fn note_moved(s: &ObjSet, seen: &mut Seen) {
    seen.source_moved |= matches!(s, ObjSet::One(ObjRef::Source | ObjRef::SourceCard));
    if let ObjSet::One(ObjRef::Target(i)) = *s
        && i < 8
    {
        seen.moved |= 1 << i;
        seen.moved_any |= 1 << i;
    }
}

fn note(i: u8, seen: &mut Seen) {
    seen.hi = seen.hi.max(i.saturating_add(1));
    if i < 8 {
        seen.mask |= 1 << i;
    }
}

fn obj_ref(o: ObjRef, seen: &mut Seen) {
    seen.refs.push((o, super::asof::Read::Act));
    match o {
        ObjRef::Target(i) => note(i, seen),
        // CR 608.2h: the host is read as the target last had it (a kept reference).
        ObjRef::HostOfTarget(i) => note_info(i, seen),
        // CR 113.7a: read as the body begins ([`super::asof::Plan::sources`]).
        ObjRef::SourceOf(i) => note(i, seen),
        // CR 400.7j: an object a cost paid is a routine operand only as a
        // power read (`value`'s `Expr::Of` arm); anywhere else it has no
        // engine form.
        ObjRef::Paid(_) => seen.paid_other = true,
        ObjRef::Source | ObjRef::AttachedToSource | ObjRef::SourceCard => {}
        ObjRef::AttachedToSourceLki | ObjRef::HostOfSourceHost | ObjRef::GrantingObject => {}
        ObjRef::RingBearer => {}
        // CR 608.2c: the register of the loop around the read.
        ObjRef::Bound(_) | ObjRef::HostOfBound(_) => {}
        // CR 400.7 (M1L-19): what target `i` became reads target `i`'s register,
        // which a move of it must have left holding the new object.
        ObjRef::TargetBecame(i) => {
            note(i, seen);
            if i < 8 && seen.moved_any & (1 << i) == 0 {
                seen.became_early |= 1 << i;
            }
        }
        ObjRef::SourceBecame
        | ObjRef::EventDestination
        | ObjRef::EventOther
        | ObjRef::EventSpellSoleTarget => seen.outer = true,
        ObjRef::EventSubject => seen.event_object = true,
        // CR 701.40a, 406.1: the register the manifest or top exile left; no target is read.
        ObjRef::Manifested(_) | ObjRef::Exiled(_) | ObjRef::Returned(_) | ObjRef::Picked(_) => {}
        ObjRef::Moved(k) => {
            seen.live_moved = true;
            seen.this_way |= 1u8.checked_shl(u32::from(k)).unwrap_or(0);
        }
    }
}

/// A filter's relation atom: `TargetPlayer(i)` reads target register `i` (CR 115.1).
fn relation(r: Relation, seen: &mut Seen) {
    match r {
        Relation::You
        | Relation::Opponent
        | Relation::DefendingPlayerOfSource
        | Relation::EnchantedPlayer
        | Relation::ChosenPlayer
        | Relation::NamedOpponent
        | Relation::OpponentSeat(_) => {}
        Relation::TargetPlayer(i) => note(i, seen),
        Relation::ControllerOf(o) => {
            player_ref(PlayerRef::ControllerOf(o), seen);
            if let ObjRef::Target(i @ 0..8) = o {
                seen.ctl.filter |= 1 << i;
            }
        }
        Relation::DefendingPlayerOf(o) => player_ref(PlayerRef::DefendingPlayerOf(o), seen),
        Relation::EventSubject | Relation::Bound(_) => seen.outer = true,
    }
}

/// The reads of [`Effect::ExchangeLife`].
fn exchange_life(p: PlayerRef, with: &LifeFor, seen: &mut Seen) {
    player_ref(p, seen);
    match with {
        LifeFor::Life(q) => player_ref(*q, seen),
        LifeFor::Power(o) | LifeFor::Toughness(o) => obj_ref(*o, seen),
    }
}

fn player_ref(p: PlayerRef, seen: &mut Seen) {
    match p {
        PlayerRef::Target(i) => note(i, seen),
        PlayerRef::ControllerOf(o) | PlayerRef::OwnerOf(o) => {
            use super::asof::Read::{Controller, Owner};
            obj_ref(o, seen);
            let read = if matches!(p, PlayerRef::ControllerOf(_)) {
                Controller
            } else {
                Owner
            };
            super::asof::reads(&mut seen.refs, read);
            if let ObjRef::Target(i) = o {
                note_info(i, seen);
                leaf::read_controller(p, i, seen);
            }
        }
        PlayerRef::DefendingPlayerOf(o) | PlayerRef::EnchantedBy(o) => obj_ref(o, seen),
        PlayerRef::Bound(_) | PlayerRef::EventSubject => seen.outer = true,
        PlayerRef::You
        | PlayerRef::GiftedPlayer
        | PlayerRef::ActivePlayer
        | PlayerRef::Held
        | PlayerRef::Chosen => {}
    }
}

fn player_set(p: &PlayerSet, seen: &mut Seen) {
    match p {
        PlayerSet::One(x) | PlayerSet::Opponents(x) | PlayerSet::OpponentsExcept(x) => {
            player_ref(*x, seen)
        }
        PlayerSet::All => {}
    }
}

/// Whether some instruction of `list` acts on the set a pick `k` keeps (`Moved(k)` as an instruction's
/// operand, not read inside a number, a filter or a condition): moving the card or changing it needs
/// the card itself still there (CR 608.2b, 608.2d, 400.7), where a read of its information (a copy,
/// CR 608.2h, 707.2) may use what it last was.
pub(super) fn acts_on_kept(list: &[Effect], k: u8) -> bool {
    let mut seen = Seen::default();
    effects(list, &mut seen);
    seen.acted_kept.contains(&k)
}

pub(crate) fn reads_moved(v: &Value) -> bool {
    let mut s = Seen::default();
    value(v, &mut s);
    s.live_moved
}

/// What a chosen attachment is put on.
pub(super) fn attach_host(h: &gx_ir::effect::AttachHost, seen: &mut Seen) {
    match h {
        gx_ir::effect::AttachHost::Object(o) => obj_ref(*o, seen),
        gx_ir::effect::AttachHost::Player(p) => player_ref(*p, seen),
        gx_ir::effect::AttachHost::Among(s) | gx_ir::effect::AttachHost::Each(s) => {
            obj_set(s, seen)
        }
    }
}

fn obj_set(s: &ObjSet, seen: &mut Seen) {
    if !seen.reading {
        let acted = match s {
            ObjSet::Moved(k) | ObjSet::MovedWhere(k, _) | ObjSet::MovedBefore(k, _)
                if *k >= gx_ir::effect::KEPT =>
            {
                Some(*k)
            }
            ObjSet::One(ObjRef::Moved(k)) if *k >= gx_ir::effect::KEPT => Some(*k),
            _ => None,
        };
        if let Some(k) = acted {
            keep(&mut seen.acted_kept, k);
        }
    }
    match s {
        ObjSet::One(o) => obj_ref(*o, seen),
        ObjSet::Zone {
            players, filter: f, ..
        } => {
            if let Some(p) = players {
                player_set(p, seen);
            }
            filter(f, seen);
        }
        ObjSet::Top(x) => {
            player_ref(x.player, seen);
            value(&x.n, seen);
            filter(&x.filter, seen);
        }
        ObjSet::EventGroup => seen.event_group = true,
        ObjSet::Held => seen.outer = true,
        ObjSet::Without(all, those) => {
            obj_set(all, seen);
            obj_set(those, seen);
        }
        ObjSet::CreatedWhere(_, f) => filter(f, seen),
        ObjSet::EventGroupWhere(f) => {
            seen.event_group = true;
            filter(f, seen);
        }
        ObjSet::Created(_) | ObjSet::Entering(_) | ObjSet::Found(_) | ObjSet::RunWord => {}
        ObjSet::Affected(k) => seen.affected |= 1u8.checked_shl(u32::from(*k)).unwrap_or(0),
        ObjSet::Moved(k) => {
            seen.live_moved = true;
            seen.this_way |= 1u8.checked_shl(u32::from(*k)).unwrap_or(0);
        }
        ObjSet::MovedWhere(k, f) => {
            seen.live_moved = true;
            seen.this_way |= 1u8.checked_shl(u32::from(*k)).unwrap_or(0);
            filter(f, seen);
        }
        ObjSet::MovedBefore(k, f) => {
            let bit = 1u8.checked_shl(u32::from(*k)).unwrap_or(0);
            seen.this_way |= bit;
            seen.this_way_lki |= bit;
            filter(f, seen);
        }
        // CR 608.2f: every arm's references are named, in arm order.
        ObjSet::Union(v) => v.iter().for_each(|s| obj_set(s, seen)),
        ObjSet::ChosenUpTo(x) => obj_set(&x.set, seen),
    }
}

fn recipient(r: &Recipient, seen: &mut Seen) {
    match r {
        Recipient::Target(i) => note(*i, seen),
        Recipient::Objects(s) | Recipient::Live(s) => obj_set(s, seen),
        Recipient::Players(p) => player_set(p, seen),
        Recipient::AttackedBy(o) => obj_ref(*o, seen),
        Recipient::PlayerOrPlaneswalker(p) => player_ref(*p, seen),
    }
}

/// An object whose information is read: a target's as it last was (CR 608.2h).
fn obj_info(o: ObjRef, seen: &mut Seen) {
    obj_ref(o, seen);
    if let ObjRef::Target(i) = o {
        note_info(i, seen);
    }
}

/// The set a total, a greatest or a number of kinds reads: a total over targets
/// reads each as it last was (CR 608.2h).
fn folded(s: &ObjSet, seen: &mut Seen) {
    let outer = seen.reading;
    seen.reading = true;
    obj_set(s, seen);
    seen.reading = outer;
    if let ObjSet::Union(arms) = s {
        let at = super::target_sum::places(arms).unwrap_or_default();
        at.iter().for_each(|&i| note_info(i, seen));
    }
}

fn filter(f: &Filter, seen: &mut Seen) {
    let outer = seen.reading;
    seen.reading = true;
    filter_in(f, seen);
    seen.reading = outer;
}

fn filter_in(f: &Filter, seen: &mut Seen) {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().for_each(|x| filter(x, seen)),
        Not(x) | AttachedToMatching(x) | HasTargetMatching(x) => filter(x, seen),
        HasAttached(x) | NthCast(x, _) | AbilityOf(x) => filter(x, seen),
        Filter::ControllerHas { filter: x, .. } => filter(x, seen),
        SameObject(o) | AttachedTo(o) | DealtDamageTo(o) => obj_ref(*o, seen),
        SharesNameWith(o) | BlockingObject(o) | WasDealtDamageBy(o) => obj_ref(*o, seen),
        SharesWith(_, ObjRef::Paid(p)) if *p < 8 => seam::held_paid(*p, true, seen),
        Crewed(_, o) | CrewedBy(_, o) | SharesWith(_, o) | BlockedBy(o) => obj_ref(*o, seen),
        Filter::SharesWithSet(_, s) | Filter::SharesWithOther(_, s) => obj_set(s, seen),
        ExiledWith { .. } | CreatedWith | Filter::CombatHistory(_) => source_link(f, seen),
        Filter::Player(q) => quality(q, seen),
        Filter::Alike { first: k, .. } | Filter::WordPlace(k) => obj_ref(ObjRef::Target(*k), seen),
        Filter::Compare(_, _, v) | Filter::Counters { value: v, .. } => value(v, seen),
        Filter::Controller(r) | Filter::Owner(r) => relation(*r, seen),
        Filter::AttackingPlayer(r) | Filter::AttackingPlayerOrWalker(r) => relation(*r, seen),
        // One that no arm above reads is known to name no target.
        other => debug_assert!(is_leaf(other), "{other:?} may read a target"),
    }
}

/// Whether `f` is a filter that names no target; a new one goes here or gets its arm in [`filter`].
fn is_leaf(f: &Filter) -> bool {
    matches!(
        f,
        Filter::Any
            | Filter::Type(_)
            | Filter::Subtype(_)
            | Filter::Supertype(_)
            | Filter::Colour(_)
            | Filter::Colourless
            | Filter::Multicoloured
            | Filter::Zone(_)
            | Filter::Tapped
            | Filter::Attacking
            | Filter::Blocking
            | Filter::Token
            | Filter::Card
            | Filter::Permanent
            | Filter::Keyword(_)
            | Filter::Spell
            | Filter::StackAbility(_)
            | Filter::HasTargetPlayer(_)
            | Filter::SingleTarget
            | Filter::OneSameTarget
            | Filter::Commander
            | Filter::Named(_)
            | Filter::Nameless
            | Filter::ChosenType
            | Filter::ChosenColour
            | Filter::ChosenName
            | Filter::ChosenQuality(_)
            | Filter::Parity(..)
            | Filter::CounterParity(_)
            | Filter::AttackedControllerThisCombat
            | Filter::DealtDamageToControllerBySource
            | Filter::ConvokedSource
            | Filter::SharesColourAmong(_)
            | Filter::Transformed
            | Filter::FaceDown
            | Filter::Unblocked
            | Filter::HadToAttack
            | Filter::Blocked
            | Filter::Goaded
            | Filter::Alone
            | Filter::Designated(_)
            | Filter::PowerVsToughness(_)
            | Filter::TotalSize(..)
            | Filter::BaseSize(..)
            | Filter::EnteredThisTurn
            | Filter::WasDealtDamageThisTurn
            | Filter::AttackedThisTurn
            | Filter::DealtDamageThisTurn
            | Filter::DealtDamageToPlayer { .. }
            | Filter::CountersPut { .. }
            | Filter::Paired { .. }
            | Filter::AttackedLastTurn { .. }
            | Filter::HasDealtDamage { .. }
            | Filter::ThisTurn(_)
            | Filter::Stickered(_)
            | Filter::ActivatedThisTurn
            | Filter::Modified
            | Filter::Equipped
            | Filter::Enchanted
            | Filter::IsAttached
            | Filter::WasCast
            | Filter::WasCastByYou
            | Filter::HasFamily(_)
            | Filter::CastFrom(_)
            | Filter::EnteredFrom(_)
            | Filter::ManaWasSpent
            | Filter::Warped
            | Filter::ArrivedThisTurn(_)
            | Filter::AttachedToPlayer(_)
    )
}

/// Notes the link by which the filter asks for what its source exiled, that it asks for what it created, or the
/// object with which a creature blocked.
fn source_link(f: &Filter, seen: &mut Seen) {
    match f {
        ExiledWith { link } => seen.linked = seen.linked.or(Some(*link)),
        Filter::CombatHistory(h) => h.with.iter().for_each(|o| obj_ref(*o, seen)),
        _ => seen.created = true,
    }
}

/// The targets a quality of a player reads: those of the filter it counts by.
fn quality(q: &gx_ir::players::Quality, seen: &mut Seen) {
    if let Some(f) = q.counts() {
        filter(f, seen);
    }
}

fn value(v: &Value, seen: &mut Seen) {
    let outer = seen.reading;
    seen.reading = true;
    if !super::reflexive::of_the_moved(v) {
        parts(v, seen);
    } else if !seen.taken.contains(v) {
        seen.taken.push(v.clone());
    }
    seen.reading = outer;
}

/// Adds `x` to `list` once.
fn keep<T: PartialEq>(list: &mut Vec<T>, x: T) {
    if !list.contains(&x) {
        list.push(x);
    }
}

/// The damage dealt to `to`, by the sources of the player `by`.
fn dealt_to(to: ObjRef, by: Option<&PlayerRef>, seen: &mut Seen) {
    obj_ref(to, seen);
    by.into_iter().for_each(|p| player_ref(*p, seen));
}

/// [`value`] of a number that is none of the set at `CARRIED`.
/// The read of whom damage effect `i` hurt.
fn hurt(i: u8, p: Option<PlayerRef>, seen: &mut Seen) {
    seen.performed |= 1u8.checked_shl(u32::from(i)).unwrap_or(0);
    if let Some(p) = p {
        player_ref(p, seen);
    }
}

/// The counters of kind `k` on `o`: a target's are read with it.
fn counters_on(k: Option<Counter>, o: ObjRef, seen: &mut Seen) {
    obj_ref(o, seen);
    if let ObjRef::Target(i) = o {
        note_info(i, seen);
        keep(&mut seen.counted, (k, i));
    }
}

fn parts(v: &Value, seen: &mut Seen) {
    super::look_back::read(v, seen);
    match v {
        Value::Bound(_) => seen.outer = true,
        Value::Fixed(_) | Value::X | Value::Kicks => {}
        // M1T-5 (seam M1-IR2): the share of target `i`.
        Value::Share(i) => {
            note(*i, seen);
            seen.share |= 1u8.checked_shl(u32::from(*i)).unwrap_or(0);
        }
        Value::Count(s) => obj_set(s, seen),
        Value::When(c, n) => {
            cond(c, seen);
            value(n, seen);
        }
        Value::Expr(e) => match &**e {
            Expr::Mul(a, b)
            | Expr::Add(a, b)
            | Expr::Sub(a, b)
            | Expr::Div(a, b, _)
            | Expr::Max(a, b)
            | Expr::Min(a, b)
            | Expr::Pow(a, b) => {
                value(a, seen);
                value(b, seen);
            }
            Expr::Sum(p, ObjSet::Moved(super::reflexive::CARRIED)) => {
                keep(&mut seen.carries, *p);
            }
            Expr::Most(_, s) | Expr::Sum(_, s) | Expr::Distinct(s, _) => folded(s, seen),
            Expr::Least(_, s) | Expr::ManaSymbols(_, s) => obj_set(s, seen),
            Expr::CountersIn(_, s) | Expr::DoorsOf(s) | Expr::LargestGroup(s, _) => {
                obj_set(s, seen)
            }
            Expr::Players(p) => player_set(p, seen),
            Expr::Life(p) | Expr::PartySize(p) | Expr::DungeonsCompleted(p) => player_ref(*p, seen),
            Expr::OpponentsAttackedThisCombat(p) | Expr::CommanderCasts(p) => player_ref(*p, seen),
            Expr::CastSpellX => (seen.outer, seen.event_x) = (true, true), // CR 603.12
            Expr::CastInstantsBefore { .. } | Expr::SubjectCountersLki(_) => seen.outer = true,
            Expr::EventAmount => seen.event_amount = true,
            Expr::WereAttached(f) => attached(f, seen),
            Expr::IdentityColours(_)
            | Expr::PlayersLost
            | Expr::TimesActivated
            | Expr::RollDie(_)
            | Expr::PickNumber(..)
            | Expr::ChosenNumber
            | Expr::ChosenColour
            | Expr::Secret(Answer::Highest | Answer::Lowest | Answer::Times(_))
            | Expr::Devotion(_)
            | Expr::TimesMutated
            | Expr::LowestLife
            | Expr::AmongPlayers(..)
            | Expr::SpellsLastTurnMax
            | Expr::ConvokeCount(_)
            | Expr::Watched { .. }
            | Expr::DealtBy { .. }
            | Expr::WatchedBy { .. }
            | Expr::Earlier(..) => {}
            Expr::TimesResolved => seen.resolved = true,
            Expr::Performed(i) if *i == super::reflexive::CARRIED => seen.carried = true,
            Expr::Performed(i) => seen.performed |= 1u8.checked_shl(u32::from(*i)).unwrap_or(0),
            Expr::Excess(i, of) => keep(&mut seen.excess, (*i, *of)),
            StartingLife(p) | OpponentsAttacked(p) | Speed(p) => player_ref(*p, seen),
            Expr::Secret(Answer::Of(p) | Answer::ForPlayer(p))
            | Expr::Unspent(p)
            | Expr::StickerTotal(_, p)
            | Expr::AtTurnStart(_, p) => {
                player_ref(*p, seen);
            }
            Expr::DealtTo { to, by, .. } => dealt_to(*to, by.as_ref(), seen),
            Expr::Hurt(i, p) => hurt(*i, *p, seen),
            Expr::OpponentsWithMore(m) | Expr::OpponentsWithFewer(m) => measure(m, seen),
            Expr::PlayersWho(x) => cond(&x.cond, seen),
            // M1P-0b (seam M1P): a tally of this turn names no target.
            Expr::TurnHistory(p, _) | Expr::PlayerCounters(_, p) => player_set(p, seen),
            // CR 122.1, 608.2h: a count of the counters on an object reads it.
            Expr::CountersOn(k, o) => counters_on(*k, *o, seen),
            Expr::ManaSpent(o, _) | ManaSpentFrom(o, _) | Devoured(o) => obj_info(*o, seen),
            ManaSpentColours(o) | ManaSpentMaxColour(o) | Expr::CrewedBy(o) => obj_info(*o, seen),
            Expr::NameStickers(_, o) => obj_info(*o, seen),
            Expr::Of(p, o) => characteristic(*p, *o, seen),
        },
    }
}

/// What was attached to the creature that died, a number the event carries (CR 603.10a).
fn attached(f: &Filter, seen: &mut Seen) {
    seen.event_amount = true;
    keep(&mut seen.attached, f.clone());
    filter(f, seen);
}

/// A characteristic of one object: of a target, or of the object a cost paid.
fn characteristic(p: Prop, o: ObjRef, seen: &mut Seen) {
    match o {
        // CR 400.7j, 608.2h: the power, toughness or mana value of
        // the object a cost paid; two different ones have no form.
        ObjRef::Paid(k) => {
            seen.refs.push((o, super::asof::Read::Info));
            let known = |q: Option<Prop>| q == Some(p);
            if k >= 8 {
                seen.paid_other = true;
            } else if seen.paid_prop.is_none() || known(seen.paid_prop) {
                seen.paid |= 1 << k;
                seen.paid_prop = Some(p);
            } else if seen.paid_second.is_none() || known(seen.paid_second) {
                seen.paid |= 1 << k;
                seen.paid_second = Some(p);
            } else {
                seen.paid_other = true;
            }
        }
        o => obj_info(o, seen),
    }
}

/// Whether `f` asks only in which zone an object is: "if it's still in your graveyard" follows the
/// card to where it is now (CR 400.7, 608.2c) and reads nothing of what it was before a move.
pub(super) const fn asks_zone(f: &Filter) -> bool {
    matches!(f, Filter::Zone(_))
}

fn cond(c: &Cond, seen: &mut Seen) {
    let outer = seen.reading;
    seen.reading = true;
    cond_in(c, seen);
    seen.reading = outer;
}

fn cond_in(c: &Cond, seen: &mut Seen) {
    match c {
        Cond::Compare(a, _, b) => {
            value(a, seen);
            value(b, seen);
        }
        Cond::Prime(n) => value(n, seen),
        Cond::Is(ObjRef::Paid(k), f) => {
            seen.refs.push((ObjRef::Paid(*k), super::asof::Read::Info));
            note_paid_cond(*k, f, seen);
            filter(f, seen);
        }
        Cond::Is(o, f) => {
            obj_ref(*o, seen);
            if let ObjRef::Target(i) = *o
                && !asks_zone(f)
            {
                note_info(i, seen);
                history::note(i, f, seen);
            }
            filter(f, seen);
        }
        // `routine::flow::test` pushes the negation into the filter.
        Cond::Not(x) if matches!(&**x, Cond::Is(ObjRef::Target(_), _)) => history::not_is(x, seen),
        Cond::Not(x) | Cond::OnEvent(x) => cond(x, seen),
        Cond::All(v) | Cond::Any(v) => {
            for x in v {
                cond(x, seen);
            }
        }
        Cond::Paid(_)
        | Cond::Kicked
        | Cond::KickedWith(_)
        | Cond::GiftPromised
        | Cond::SpellCastFrom(_)
        | Cond::FirstStepDraw
        | Cond::Crafting
        | Cond::PlayerAttackedYou { .. }
        | Cond::SpellCastFromCaster(_) => {}
        Cond::Caused(_, f) => f.iter().for_each(|f| filter(f, seen)),
        // Seam M1-IR2 (M1L-17, M1L-22).
        Cond::OpponentHasMore(m) => measure(m, seen),
        Cond::Leads(p, m) => {
            player_ref(*p, seen);
            measure(m, seen);
        }
        Cond::SomePlayer(x) => cond(&x.cond, seen),
        Cond::Holds(_, p) | Cond::MaxSpeed(p) | Cond::AttacksEnchanted(p) => player_ref(*p, seen),
        Cond::HighestAmong(_, f) => filter(f, seen),
        Cond::SubjectHadCounters
        | Cond::SubjectCounters(..)
        | Cond::DayNight(_)
        | Cond::LibrarySearched
        | Cond::FlipWon => {}
        Cond::Can(e) => {
            seen.reading = false;
            effect(e, seen);
            seen.reading = true;
        }
        Cond::FlipWonBy(p) | Cond::Kept(p) | Cond::SorceryTime(p) => player_ref(*p, seen),
        Cond::EventSubjectIs(f) => filter(f, seen),
        // Seam M1-combat (M1Z-8).
        Cond::DuringStep(_) | Cond::DuringCombat | Cond::During(..) | Cond::FirstTurns(_) => {}
        // M1P-0b (seam M1P).
        Cond::ActivePlayerIs(p) => player_ref(*p, seen),
        Cond::SamePlayer(a, b) => [a, b].into_iter().for_each(|p| player_ref(*p, seen)),
        // M1P-5c: a tally of the opponents names no target.
        Cond::OpponentHistory(_, _, n) | Cond::OpponentCounters(_, _, n) => value(n, seen),
        // #4684, #5513: one opponent's or the attacked player's count.
        Cond::OpponentCount(f, _, n) | Cond::DefenderCount(f, _, n) => {
            filter(f, seen);
            value(n, seen);
        }
        // CR 702.30a, 702.74a: the echo-due mark and the alternative cost name no target.
        Cond::EchoDue
        | Cond::AltCostPaid(_)
        | Cond::Renowned
        | Cond::TributeNotPaid
        | Cond::DeclaredAttacker
        | Cond::DefenderHasMostLife => {}
        Cond::SourceCast(_) | Cond::SourceCastByYou(_) => seen.cast_after_move |= seen.source_moved,
    }
}

fn effects(list: &[Effect], seen: &mut Seen) {
    for e in list {
        // CR 603.12: the objects the instruction moved go along with the trigger.
        if let Effect::Reflexive { after, body } = e {
            match body.carries {
                Carries::Nothing => {}
                Carries::Done => obj_set(&ObjSet::Moved(*after), seen),
                Carries::Object(o) => obj_ref(o, seen),
            }
        }
        effect(e, seen);
        super::look_back::left(e, seen);
    }
}

/// The reads of a shield against the next damage of one source.
fn next_time(x: &gx_ir::shield::NextTime, seen: &mut Seen) {
    match &x.from {
        gx_ir::shield::NextSource::Chosen(f) => filter(f, seen),
        gx_ir::shield::NextSource::Object(o) => obj_ref(*o, seen),
    }
    if let Some(to) = &x.to {
        recipient(to, seen);
    }
}

fn made(x: &gx_ir::shield::MadeReplacement, seen: &mut Seen) {
    use gx_ir::shield::{MadeEvent, MadeTo};
    let MadeEvent::Damage { sources, to, .. } = &x.event;
    filter(sources, seen);
    x.chosen.iter().for_each(|f| filter(f, seen));
    match to {
        MadeTo::Named(to) => recipient(to, seen),
        MadeTo::Described { objects, players } => {
            if let Some(f) = objects {
                filter(f, seen);
            }
            if let Some(p) = players {
                player_set(p, seen);
            }
        }
    }
    if let Some(n) = &x.amount {
        value(n, seen);
    }
    if let gx_ir::shield::MadeChange::Redirect(to) = x.change {
        redirect_to(to, seen);
    }
    if let Some(gx_ir::shield::ShieldTextOf::Target(i)) = x.then.as_ref().map(|t| t.about) {
        recipient(&Recipient::Target(i), seen);
    }
}

fn redirect_next(shield: &Effect, dest: gx_ir::shield::RedirectTo, seen: &mut Seen) {
    effect(shield, seen);
    redirect_to(dest, seen);
}

fn redirect_to(dest: gx_ir::shield::RedirectTo, seen: &mut Seen) {
    match dest {
        gx_ir::shield::RedirectTo::Target(i) => recipient(&Recipient::Target(i), seen),
        gx_ir::shield::RedirectTo::Object(o) => obj_ref(o, seen),
        _ => {}
    }
}

fn put_sticker(x: &gx_ir::effect::PutSticker, seen: &mut Seen) {
    player_ref(x.who, seen);
    obj_set(&x.on, seen);
}

/// One effect's reads: damage, object moves, counters, life, mana and tokens;
/// the rest are in `effect_rest`.
fn effect(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::Damage { to, amount } | Effect::PreventNext { to, amount } => {
            recipient(to, seen);
            value(amount, seen);
        }
        Effect::RedirectNext { shield, dest } => redirect_next(shield, *dest, seen),
        Effect::NextTimeFrom(x) => next_time(x, seen),
        Effect::MakeReplacement(x) => made(x, seen),
        Effect::MakePrinted(x) => {
            x.on.iter().for_each(|p| player_ref(*p, seen));
            x.it.iter().for_each(|o| obj_ref(*o, seen));
        }
        Effect::PreventNextFromChosenSource { sources, to } => {
            filter(sources, seen);
            to.iter().for_each(|to| recipient(to, seen));
        }
        Effect::DamageFrom { source, to, amount } => damage_from(*source, to, amount, seen),
        Effect::DamageExcess { source, to, amount } => damage_excess(source, to, amount, seen),
        Effect::Destroy(s)
        | Effect::DestroyNoRegen(s)
        | Effect::Counter(s, _)
        | Effect::Move(s, _) => {
            note_moved(s, seen);
            obj_set(s, seen);
        }
        Effect::CounterWhen { on, when, .. } => counter_when(on, when, seen),
        Effect::AddCountersEach { on, .. } | Effect::CountersWhole(on, ..) => obj_set(on, seen),
        Effect::Tap(s)
        | Effect::Untap(s)
        | Effect::Regenerate(s)
        | Effect::RemoveDamage(s)
        | Effect::CantBeRegenerated(s)
        | Effect::Transform(s)
        | Effect::Convert(s)
        | Effect::Flip(s)
        | Effect::UnlockDoor(s)
        | Effect::LockOrUnlockDoor(s)
        | Effect::Prepare(s)
        | Effect::Unprepare(s)
        | Effect::TapAnyNumber { set: s, .. }
        | Effect::PutWithCounter { set: s, .. }
        | Effect::Reveal(s) => obj_set(s, seen),
        Effect::ReselectAttack(o, _)
        | Effect::Explore(o)
        | Effect::BecomeBlocked(o)
        | Effect::RemoveFromCombat(o) => obj_ref(*o, seen),
        Effect::ExchangeControl(a, b) => [a, b].into_iter().for_each(|o| obj_ref(*o, seen)),
        Effect::ExchangeLife(p, with) => exchange_life(*p, with, seen),
        Effect::AddCounters { on, count, .. } | Effect::RemoveCounters(on, _, count) => {
            seam::acted(on, seen);
            value(count, seen);
        }
        Effect::Meld { objects, .. } => obj_set(objects, seen),
        Effect::DrawUpTo { player, n } => {
            player_ref(*player, seen);
            value(n, seen);
        }
        Effect::Draw(p, n)
        | Effect::GainLife(p, n)
        | Effect::LoseLife(p, n)
        | Effect::SetLife(p, n)
        | Effect::Mill(p, n) => {
            player_set(p, seen);
            value(n, seen);
        }
        Effect::AddMana(_) | Effect::AddManaChoice { .. } | Effect::AddManaMore(_) => {}
        Effect::AddManaMarked(made, _) => effect(made, seen),
        Effect::AddManaEachColour(set) => obj_set(set, seen),
        Effect::AddManaCounted { count, .. } | Effect::AddManaCountedEach { count, .. } => {
            value(count, seen)
        }
        Effect::CreateTokens(k) | Effect::CreateTokenAndAttach(k) => tokens(k, seen),
        Effect::CreateTokensSized(k, (p, n)) => {
            tokens(k, seen);
            value(p, seen);
            value(n, seen);
        }
        other => effect_rest(other, seen),
    }
}

/// The targets a conditional counter reads.
fn counter_when(on: &ObjSet, when: &Filter, seen: &mut Seen) {
    note_moved(on, seen);
    obj_set(on, seen);
    filter(when, seen);
}

/// The targets a keyword action reads.
fn keyword_act(a: &gx_ir::effect::KeywordAct, seen: &mut Seen) {
    use gx_ir::effect::KeywordAct;
    match a {
        KeywordAct::Connive(o, n) => {
            obj_ref(*o, seen);
            value(n, seen);
        }
        KeywordAct::ExtraTurn(p)
        | KeywordAct::RingTempts(p)
        | KeywordAct::Did(p, _)
        | KeywordAct::AttackNextTurn { player: p, .. }
        | KeywordAct::GetCitysBlessing(p)
        | KeywordAct::OpenAttraction(p)
        | KeywordAct::RollToVisit(p)
        | KeywordAct::KeepChosen(gx_ir::effect::KeptChoice::Player(p))
        | KeywordAct::SkipNext { player: p, .. }
        | KeywordAct::SkipThisTurn { player: p, .. } => player_ref(*p, seen),
        KeywordAct::BecomeDayNight(_)
        | KeywordAct::KeepChosen(_)
        | KeywordAct::TimeTravel
        | KeywordAct::CastKeptCard
        | KeywordAct::Exploit
        | KeywordAct::EndTurn
        | KeywordAct::EndCombat
        | KeywordAct::BecomeCrewed => {}
        KeywordAct::AttachChosen {
            what, player, host, ..
        } => {
            obj_set(what, seen);
            player_ref(*player, seen);
            attach_host(host, seen);
        }
        KeywordAct::Airbend(o) => obj_ref(*o, seen),
        KeywordAct::AirbendEach(s) => obj_set(s, seen),
        KeywordAct::Monstrosity(n) | KeywordAct::Evolve(n) => value(n, seen),
        KeywordAct::PhaseOut(s)
        | KeywordAct::PhaseOutUntilLeaves { objects: s, .. }
        | KeywordAct::Pair(s)
        | KeywordAct::TurnFaceUp(s)
        | KeywordAct::Unattach(s)
        | KeywordAct::BecomeSaddled(s)
        | KeywordAct::BecomeBlocked(s)
        | KeywordAct::Suspect(s)
        | KeywordAct::Unsuspect(s) => obj_set(s, seen),
        KeywordAct::Manifest {
            who,
            library,
            count,
            ..
        } => {
            player_ref(*who, seen);
            if let Some(p) = library {
                player_ref(*p, seen);
            }
            value(count, seen);
        }
        KeywordAct::Clash { with, won, lost } => {
            if let Some(p) = with {
                player_ref(*p, seen);
            }
            effects(won, seen);
            effects(lost, seen);
        }
        KeywordAct::ChosePlayer {
            chooser,
            from,
            gains,
            only,
            ..
        } => {
            player_ref(*chooser, seen);
            player_set(from, seen);
            only.iter().for_each(|(_, k)| cond(k, seen));
            gains.iter().for_each(|s| obj_set(s, seen));
        }
        KeywordAct::CountersOnChosen { set, n, .. } => {
            obj_set(set, seen);
            value(n, seen);
        }
    }
}

/// The reads of the effects that follow `effect`'s: continuous effects, branches,
/// choices, costs, discards and values.
fn effect_rest(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::PutSticker(x) => put_sticker(x, seen),
        Effect::SpellEntersWith(o, _, n) => {
            obj_ref(*o, seen);
            value(n, seen);
        }
        Effect::EntersWhen(w) => {
            filter(&w.test, seen);
            for (_, n) in &w.counters {
                value(n, seen);
            }
        }
        Effect::Continuous(ce) => continuous(ce, seen),
        Effect::If {
            cond: c,
            then,
            otherwise,
        } => branches(c, then, otherwise, seen),
        Effect::May(v) | Effect::MayOnceEachTurn(v) => effects(v, seen),
        Effect::MayBy(p, v) => may_by(*p, v, seen),
        Effect::ChooseOne(arms) | Effect::MayElse(arms) => exclusive_lists(&arms[..], seen),
        Effect::MayCast(arms) => exclusive_lists(&arms[..], seen),
        Effect::MayByElse(p, arms) => {
            player_ref(*p, seen);
            exclusive_lists(&arms[..], seen)
        }
        Effect::ChooseAmongBy(p, lists) => {
            player_ref(*p, seen);
            exclusive_lists(lists, seen)
        }
        Effect::ChooseAmong(lists) | Effect::ChooseSubset(lists) => exclusive_lists(lists, seen),
        Effect::Intervening(c) => cond(c, seen),
        Effect::Library(l) => library(l, seen),
        Effect::Modal(m) => exclusive_modes(&m.modes, seen),
        Effect::ModalPick(p) => modal_pick(p, seen),
        Effect::ModalWeighted(p) => modal_pick(&p.pick, seen),
        Effect::Pay(p) | Effect::PayMust(p) | Effect::PayPerCounter(p, _) => cost(&p.cost, seen),
        Effect::PayBy(p) => paid_by::reads(p, seen),
        Effect::ForEachPlayer(x) => for_each_player(&x.body, seen),
        Effect::Repeat(n, v) => {
            value(n, seen);
            effects(v, seen);
        }
        Effect::Again(n) => n.iter().for_each(|n| value(n, seen)),
        Effect::ForEachObject(x) => for_each_object(x, seen),
        Effect::Discard(d) => discard(d, seen),
        Effect::Unpreventable(e) => effects(std::slice::from_ref(&**e), seen),
        Effect::BindValue(_, v) => value(v, seen),
        Effect::Amass { who, n, .. } => {
            player_ref(*who, seen);
            value(n, seen);
        }
        Effect::RollDice(x) => {
            player_ref(x.who, seen);
            value(&x.times, seen);
        }
        Effect::FlipCoins(f) => {
            player_ref(f.who, seen);
            if let gx_ir::effect::FlipTimes::Number(n) = &f.times {
                value(n, seen);
            }
        }
        Effect::KeywordAct(a) => keyword_act(a, seen),
        Effect::PlayCards(p) => {
            obj_set(&p.set, seen);
            player_ref(p.by, seen);
            p.copies.iter().for_each(|n| value(n, seen));
        }
        // Seam and M1P effects live in `targets::seam` (`census_target_reads`
        // keeps an exhaustive match over `Effect`).
        other => seam::other(other, seen),
    }
}

/// Refuses a target "controlled by target `i`'s controller" (CR 608.2b, 608.2h): the last-known
/// information of a target that left before the resolution is not kept, so the later target
/// would be called illegal with it. When every instruction is damage dealt by target `i`, or moves
/// counters from it (CR 122.5), nothing happens either way. Two cards in graveyards are safe: a card there has no controller,
/// its owner stands for one (CR 108.4a), and the engine reads the owner of a card that left. So
/// is a target "not controlled by" that player: a target that left has no controller in common
/// with it.
pub(super) fn refuse_lost_controller(b: &Body) -> Result<(), super::Refusal> {
    let by = |i: u8| {
        let from = |e: &Effect| match e {
            Effect::DamageFrom { source, .. } => *source == ObjRef::Target(i),
            Effect::PickedCounters(x) => x.to.is_some() && x.from == ObjSet::One(ObjRef::Target(i)),
            _ => false,
        };
        b.effects.iter().all(from)
    };
    let buried = |t: &Target| {
        use gx_ir::effect::{TargetBase, TargetKind};
        matches!(
            t.kind,
            TargetKind::Object(Zone::Graveyard)
                | TargetKind::UpTo(TargetBase::Object(Zone::Graveyard), _)
        )
    };
    let owned = |t: &Target, i: u8| buried(t) && b.targets.get(usize::from(i)).is_some_and(buried);
    let lost = |t: &Target| controller_of_target(&t.filter).is_some_and(|i| !by(i) && !owned(t, i));
    if b.targets.iter().any(lost) {
        return Err("engine:target of an earlier target's controller".into());
    }
    Ok(())
}

/// The earlier target whose controller `f` names.
fn controller_of_target(f: &Filter) -> Option<u8> {
    match f {
        Filter::Controller(Relation::ControllerOf(ObjRef::Target(i))) => Some(*i),
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().find_map(controller_of_target),
        Filter::Not(x) if !matches!(**x, Filter::Controller(_)) => controller_of_target(x),
        _ => None,
    }
}
