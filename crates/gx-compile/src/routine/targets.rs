//! `gx-compile::routine::targets`: structural count of target registers read by
//! a routine body (CR 115.1) and the mask of target indexes whose properties,
//! controller or owner the body reads (CR 608.2h).
//!
//! Walks the body's own effects, values, filters, and conditions — never
//! descending into a created token's `TokenFace::abilities`, whose targets
//! belong to the token's own abilities rather than the enclosing routine
//! (CR 111.1, 115.1).

use gx_ir::arith::Expr;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation};
use gx_ir::flow::{Cond, Measure};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value;

#[derive(Default)]
struct Seen {
    hi: u8,
    mask: u8,
    /// Target indexes whose divided share is read (`Value::Share`, CR 601.2d).
    share: u8,
    info: u8,
    moved: u8,
    /// Bit mask of effect indexes `k` read as `ObjSet::Moved(k)`.
    this_way: u8,
    /// Bit mask of effect indexes `i` read as `Expr::Performed(i)`.
    performed: u8,
    returned: u8,
    /// Bit mask of targets an instruction walked so far moved, in any branch
    /// (unlike `returned`, which a branch resets).
    moved_any: u8,
    /// Bit mask of targets read as `TargetBecame` before any move of them.
    became_early: u8,
    info_after_return: u8,
    /// Bit mask of cost part indexes `0..8` read as `Expr::Of(p, Paid(k))`
    /// (CR 400.7j).
    paid: u8,
    /// The one property `p` those reads name.
    paid_prop: Option<Prop>,
    /// A `Paid` reference in any other position: no engine form (CR 400.7j).
    paid_other: bool,
}

/// Bit mask of target indexes `0..8` referenced anywhere in `list`.
pub(crate) fn mask(list: &[Effect]) -> u8 {
    let mut seen = Seen::default();
    effects(list, &mut seen);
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

/// One past the highest target index read by `b`'s own effects (CR 115.1).
pub(super) fn used(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.hi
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

/// Bit mask of target indexes `i` whose information the body reads after a
/// `Library::Put` returning `Target(i)` to the battlefield (CR 400.7, 608.2h).
/// Reads on the `Put` itself (such as `OwnerOf(Target(i))`) run before the
/// return and are not included.
pub(super) fn info_after_return_mask(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.info_after_return
}

/// Sets bit `i` of the information mask (and of `info_after_return` when
/// target `i` was already returned to the battlefield earlier in the body).
fn note_info(i: u8, seen: &mut Seen) {
    if i < 8 {
        let bit = 1 << i;
        seen.info |= bit;
        if seen.returned & bit != 0 {
            seen.info_after_return |= bit;
        }
    }
}

/// Bit mask of target indexes `i` the body can move with a zone op of its
/// own (`Destroy`, `Counter` or `Move` of `ObjSet::One(ObjRef::Target(i))`).
/// Only those targets need the copy taken at pc 0: a target the body never
/// moves keeps its followed register current (CR 608.2h).
pub(super) fn moved_mask(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.moved
}

/// Bit mask of effect indexes `k` `0..8` the body reads as `ObjSet::Moved(k)`:
/// "for each creature sacrificed this way" (CR 608.2c, 400.7j).
pub(super) fn this_way_mask(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.this_way
}

/// Bit mask of effect indexes `i` `0..8` the body reads as `Expr::Performed(i)`:
/// "the life lost this way" (CR 608.2c, 119.3).
pub(super) fn performed_mask(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.performed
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

/// Whether the body names a paid object anywhere but a power read: such a
/// body has no engine form (CR 400.7j).
pub(crate) fn paid_other(b: &Body) -> bool {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.paid_other
}

/// Bit mask of target indexes `i` the body reads as `TargetBecame(i)` before
/// any earlier instruction moves target `i`: no object a move made (CR 400.7).
pub(super) fn became_early(b: &Body) -> u8 {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.became_early
}

/// Sets bit `i` of the moved mask.
fn note_moved(s: &ObjSet, seen: &mut Seen) {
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
    match o {
        ObjRef::Target(i) => note(i, seen),
        // CR 400.7j: an object a cost paid is a routine operand only as a
        // power read (`value`'s `Expr::Of` arm); anywhere else it has no
        // engine form.
        ObjRef::Paid(_) => seen.paid_other = true,
        ObjRef::Source | ObjRef::AttachedToSource | ObjRef::SourceCard => {}
        ObjRef::AttachedToSourceLki => {}
        // CR 400.7 (M1L-19): what target `i` became reads target `i`'s register,
        // which a move of it must have left holding the new object.
        ObjRef::TargetBecame(i) => {
            note(i, seen);
            if i < 8 && seen.moved_any & (1 << i) == 0 {
                seen.became_early |= 1 << i;
            }
        }
        ObjRef::SourceBecame | ObjRef::EventDestination | ObjRef::EventSubject => {}
    }
}

/// A filter's relation atom: `Relation::TargetPlayer(i)` is about the player
/// chosen as target `i`, so the body reads target register `i` (CR 115.1).
fn relation(r: Relation, seen: &mut Seen) {
    match r {
        Relation::You | Relation::Opponent | Relation::DefendingPlayerOfSource => {}
        Relation::TargetPlayer(i) => note(i, seen),
    }
}

fn player_ref(p: PlayerRef, seen: &mut Seen) {
    match p {
        PlayerRef::Target(i) => note(i, seen),
        PlayerRef::ControllerOf(o) | PlayerRef::OwnerOf(o) => {
            obj_ref(o, seen);
            if let ObjRef::Target(i) = o {
                note_info(i, seen);
            }
        }
        PlayerRef::You
        | PlayerRef::Bound(_)
        | PlayerRef::EventSubject
        | PlayerRef::GiftedPlayer
        | PlayerRef::ActivePlayer => {}
    }
}

fn player_set(p: &PlayerSet, seen: &mut Seen) {
    match p {
        PlayerSet::One(x) | PlayerSet::Opponents(x) => player_ref(*x, seen),
        PlayerSet::All => {}
    }
}

fn obj_set(s: &ObjSet, seen: &mut Seen) {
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
        ObjSet::EventGroup | ObjSet::Created(_) | ObjSet::Found(_) => {}
        ObjSet::Moved(k) => seen.this_way |= 1u8.checked_shl(u32::from(*k)).unwrap_or(0),
        // CR 608.2f: every arm's references are named, in arm order.
        ObjSet::Union(v) => v.iter().for_each(|s| obj_set(s, seen)),
    }
}

fn recipient(r: &Recipient, seen: &mut Seen) {
    match r {
        Recipient::Target(i) => note(*i, seen),
        Recipient::Objects(s) => obj_set(s, seen),
        Recipient::Players(p) => player_set(p, seen),
        Recipient::AttackedBy(o) => obj_ref(*o, seen),
    }
}

fn filter(f: &Filter, seen: &mut Seen) {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => {
            for x in v {
                filter(x, seen);
            }
        }
        Filter::Not(x) => filter(x, seen),
        Filter::SameObject(o) => obj_ref(*o, seen),
        Filter::Compare(_, _, v) | Filter::Counters { value: v, .. } => value(v, seen),
        Filter::Controller(r) | Filter::Owner(r) | Filter::AttackingPlayer(r) => relation(*r, seen),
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
        | Filter::Commander
        | Filter::ChosenType
        | Filter::ChosenColour
        | Filter::ExiledWith { .. }
        | Filter::AttackedControllerThisCombat
        | Filter::DealtDamageToControllerBySource
        | Filter::Transformed => {}
    }
}

fn value(v: &Value, seen: &mut Seen) {
    match v {
        Value::Fixed(_) | Value::X | Value::Bound(_) | Value::Kicks => {}
        // M1T-5 (seam M1-IR2): the share of target `i`.
        Value::Share(i) => {
            note(*i, seen);
            if *i < 8 {
                seen.share |= 1 << *i;
            }
        }
        Value::Count(s) => obj_set(s, seen),
        Value::Expr(e) => match &**e {
            Expr::Mul(a, b) | Expr::Add(a, b) | Expr::Sub(a, b) | Expr::Div(a, b, _) => {
                value(a, seen);
                value(b, seen);
            }
            Expr::Most(_, s) | Expr::Sum(_, s) => obj_set(s, seen),
            Expr::Players(p) => player_set(p, seen),
            Expr::Life(p) => player_ref(*p, seen),
            // CR 903.4: the activator's identity, which reads no target.
            Expr::IdentityColours(_) => {}
            Expr::EventAmount | Expr::Devotion(_) | Expr::TimesMutated => {}
            Expr::Performed(i) => seen.performed |= 1u8.checked_shl(u32::from(*i)).unwrap_or(0),
            Expr::StartingLife(p) => player_ref(*p, seen),
            Expr::OpponentsWithMore(m) => measure(m, seen),
            // M1P-0b (seam M1P): a tally of this turn names no target.
            Expr::TurnHistory(p, _) => player_set(p, seen),
            Expr::Of(p, o) => match *o {
                // CR 400.7j, 608.2h: the power, toughness or mana value of
                // the object a cost paid; two different ones have no form.
                ObjRef::Paid(k) => {
                    if k < 8 && seen.paid_prop.is_none_or(|q| q == *p) {
                        seen.paid |= 1 << k;
                        seen.paid_prop = Some(*p);
                    } else {
                        seen.paid_other = true;
                    }
                }
                o => {
                    obj_ref(o, seen);
                    if let ObjRef::Target(i) = o {
                        note_info(i, seen);
                    }
                }
            },
        },
    }
}

fn cond(c: &Cond, seen: &mut Seen) {
    match c {
        Cond::Compare(a, _, b) => {
            value(a, seen);
            value(b, seen);
        }
        Cond::Is(o, f) => {
            obj_ref(*o, seen);
            if let ObjRef::Target(i) = *o {
                note_info(i, seen);
            }
            filter(f, seen);
        }
        Cond::Not(x) | Cond::OnEvent(x) => cond(x, seen),
        Cond::All(v) | Cond::Any(v) => {
            for x in v {
                cond(x, seen);
            }
        }
        Cond::Paid(_) | Cond::Kicked | Cond::KickedWith(_) | Cond::GiftPromised => {}
        // Seam M1-IR2 (M1L-17, M1L-22).
        Cond::OpponentHasMore(m) => measure(m, seen),
        Cond::Monarch(p) => player_ref(*p, seen),
        Cond::HighestAmong(_, f) => filter(f, seen),
        Cond::SubjectHadCounters => {}
        Cond::EventSubjectIs(f) => filter(f, seen),
        // Seam M1-combat (M1Z-8).
        Cond::DuringStep(_) => {}
        // M1P-0b (seam M1P).
        Cond::ActivePlayerIs(p) => player_ref(*p, seen),
        // M1P-5c: a tally of the opponents names no target.
        Cond::OpponentHistory(_, _, n) => value(n, seen),
    }
}

fn measure(m: &Measure, seen: &mut Seen) {
    match m {
        Measure::Life => {}
        Measure::Count(f) => filter(f, seen),
    }
}

fn cost(c: &Cost, seen: &mut Seen) {
    for p in &c.parts {
        match p {
            CostPart::Mana(_) | CostPart::Tap | CostPart::Untap => {}
            // Counters on the source name no target (CR 118.3).
            CostPart::PutCountersOnSource { .. } => {}
            CostPart::Sacrifice { set, .. } => obj_set(set, seen),
            CostPart::Discard { filter: f, .. } => filter(f, seen),
            CostPart::PayLife(v) => value(v, seen),
            CostPart::RemoveCounters { from, .. } => obj_ref(*from, seen),
            // A tap of other permanents reads its set, so a target the set
            // names is a target the activation announces (CR 602.2b,
            // 702.122a).
            CostPart::TapUntapped { set, .. }
            | CostPart::TapPower { set, .. }
            | CostPart::Move { set, .. } => {
                obj_set(set, seen);
            }
            CostPart::ReduceGenericEach { filter: f, .. }
            | CostPart::ReduceGenericIf {
                opponent_controls: (_, f),
                ..
            } => filter(f, seen),
            // M1P-0b (seam M1P): costs of the loyalty and additional-cost lanes.
            CostPart::Loyalty(_) | CostPart::LoyaltyX => {}
            CostPart::OneOf(v) => {
                for x in v {
                    cost(x, seen);
                }
            }
            CostPart::Behold(f) => filter(f, seen),
        }
    }
}

fn library(l: &Library, seen: &mut Seen) {
    match l {
        Library::Search {
            searcher,
            owner,
            filter: f,
            ..
        } => {
            player_ref(*searcher, seen);
            player_ref(*owner, seen);
            filter(f, seen);
        }
        Library::Shuffle(p) => player_set(p, seen),
        Library::Put {
            from,
            to,
            controller,
            ..
        } => {
            if let Chosen::Set(s) = from {
                obj_set(s, seen);
            }
            player_ref(*controller, seen);
            if let Chosen::Set(ObjSet::One(ObjRef::Target(i))) = from
                && *i < 8
            {
                seen.moved_any |= 1 << *i;
                if *to == Dest::Battlefield {
                    seen.returned |= 1 << *i;
                }
            }
        }
        Library::Scry(p, n) | Library::Surveil(p, n) => {
            player_ref(*p, seen);
            value(n, seen);
        }
        Library::LookTake {
            player, n, pick, ..
        } => {
            player_ref(*player, seen);
            value(n, seen);
            filter(pick, seen);
        }
        Library::RevealUntil {
            player, filter: f, ..
        } => {
            player_ref(*player, seen);
            filter(f, seen);
        }
        Library::RevealFound(_) => {}
        // CR 702.75a: `n` and `link` are numbers, so no target is named.
        Library::Hideaway { .. } => {}
        // M1P-0b (seam M1P): the lanes refuse these in compile; the walk reads the
        // players, values and filters they name.
        Library::ExilePlayable { player, n, .. } => {
            player_ref(*player, seen);
            value(n, seen);
        }
        Library::LookArrange {
            player, n, pick, ..
        }
        | Library::RevealArrange {
            player, n, pick, ..
        } => {
            player_ref(*player, seen);
            value(n, seen);
            filter(pick, seen);
        }
        Library::RevealUntilRest {
            player,
            filter: f,
            cast_free,
            ..
        } => {
            player_ref(*player, seen);
            filter(f, seen);
            if let Some(v) = cast_free {
                value(v, seen);
            }
        }
        Library::PutFoundOnTop(_) => {}
    }
}

/// The source and the damaged object of an excess-damage instruction are both
/// objects whose information the routine reads (CR 120.4a, 608.2h).
fn damage_excess(source: &ObjRef, to: &ObjRef, amount: &Value, seen: &mut Seen) {
    obj_ref(*source, seen);
    if let ObjRef::Target(i) = *source {
        note_info(i, seen);
    }
    obj_ref(*to, seen);
    if let ObjRef::Target(i) = *to {
        note_info(i, seen);
    }
    value(amount, seen);
}

/// A conditional's two bodies (CR 608.2c): a return in one branch does not
/// reach a read in the other, so both are read from the same entry state.
fn branches(c: &Cond, then: &[Effect], otherwise: &[Effect], seen: &mut Seen) {
    cond(c, seen);
    let before = seen.returned;
    effects(then, seen);
    let after_then = seen.returned;
    seen.returned = before;
    effects(otherwise, seen);
    seen.returned |= after_then;
}

/// The modes of a choose-one spell (CR 700.2a): only one happens, so a return
/// in one mode does not reach a read in another; what follows sees them all.
fn exclusive_modes(modes: &[(u8, Vec<Effect>)], seen: &mut Seen) {
    let before = seen.returned;
    let mut joined = before;
    for (_, v) in modes {
        seen.returned = before;
        effects(v, seen);
        joined |= seen.returned;
    }
    seen.returned = joined;
}

/// The two lists of a choose-one instruction (CR 608.2d): only one happens,
/// as with a modal spell's modes.
fn exclusive_lists(lists: &[Vec<Effect>], seen: &mut Seen) {
    let before = seen.returned;
    let mut joined = before;
    for v in lists {
        seen.returned = before;
        effects(v, seen);
        joined |= seen.returned;
    }
    seen.returned = joined;
}

/// CR 111.1, 115.1: token abilities are compiled on the token face, never in
/// the enclosing routine's register frame; the count and the creator are read.
fn tokens(k: &gx_ir::tokens::CreateTokens, seen: &mut Seen) {
    player_ref(k.who, seen);
    value(&k.count, seen);
}

/// CR 610.3a: the returning objects and the object whose leaving returns them.
fn return_after(objects: &ObjSet, until: ObjRef, seen: &mut Seen) {
    obj_set(objects, seen);
    obj_ref(until, seen);
}

/// The planned effects (seams M1T-IR, SK-CHOOSE) that read players or sets.
fn planned(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::SacrificeAny { players, set } => {
            player_set(players, seen);
            obj_set(set, seen);
        }
        Effect::PutFromHand { filter: f, .. } => filter(f, seen),
        Effect::ChooseMove { player, set, .. } => {
            player_ref(*player, seen);
            obj_set(set, seen);
        }
        _ => {}
    }
}

/// A continuous effect's recipients and its computed pumps.
fn continuous(ce: &gx_ir::continuous::Continuous, seen: &mut Seen) {
    recipient(&ce.on, seen);
    for ch in &ce.changes {
        if let gx_ir::change::Change::PumpExpr { power, toughness } = ch {
            value(power, seen);
            value(toughness, seen);
        }
    }
}

/// A body run once per player: walked twice when it returns an object, so a
/// later player's pass sees what an earlier one returned.
fn for_each_player(body: &[Effect], seen: &mut Seen) {
    let before = seen.returned;
    effects(body, seen);
    if seen.returned != before {
        effects(body, seen);
    }
}

fn effects(list: &[Effect], seen: &mut Seen) {
    for e in list {
        match e {
            Effect::Damage { to, amount } => {
                recipient(to, seen);
                value(amount, seen);
            }
            Effect::DamageFrom { source, to, amount } => damage_from(*source, to, amount, seen),
            Effect::DamageExcess { source, to, amount } => damage_excess(source, to, amount, seen),
            Effect::FightEach { fighters, others } => {
                obj_set(fighters, seen);
                obj_set(others, seen);
            }
            Effect::Destroy(s)
            | Effect::DestroyNoRegen(s)
            | Effect::Counter(s)
            | Effect::Move(s, _) => {
                note_moved(s, seen);
                obj_set(s, seen);
            }
            Effect::Tap(s)
            | Effect::Untap(s)
            | Effect::Regenerate(s)
            | Effect::Transform(s)
            | Effect::Convert(s)
            | Effect::UnlockDoor(s)
            | Effect::LockOrUnlockDoor(s)
            | Effect::Prepare(s)
            | Effect::Unprepare(s) => {
                obj_set(s, seen);
            }
            Effect::ReselectAttack(o) => obj_ref(*o, seen),
            Effect::TapAnyNumber { set, .. } => obj_set(set, seen),
            Effect::AddCounters { on, count, .. } => {
                obj_set(on, seen);
                value(count, seen);
            }
            Effect::Draw(p, n)
            | Effect::GainLife(p, n)
            | Effect::LoseLife(p, n)
            | Effect::Mill(p, n) => {
                player_set(p, seen);
                value(n, seen);
            }
            Effect::AddMana(_) | Effect::AddManaChoice { .. } | Effect::AddManaMore(_) => {}
            Effect::AddManaCounted { count, .. } => value(count, seen),
            Effect::CreateTokens(k) | Effect::CreateTokenAndAttach(k) => tokens(k, seen),
            Effect::CreateTokensTapped(k) => tokens(k, seen),
            Effect::Continuous(ce) => continuous(ce, seen),
            Effect::If {
                cond: c,
                then,
                otherwise,
            } => branches(c, then, otherwise, seen),
            Effect::May(v) => effects(v, seen),
            // CR 608.2d: one of the two lists happens, as a modal spell's mode does.
            Effect::ChooseOne(arms) => exclusive_lists(&arms[..], seen),
            Effect::Intervening(c) => cond(c, seen),
            Effect::Library(l) => library(l, seen),
            Effect::Modal(m) => exclusive_modes(&m.modes, seen),
            Effect::ModalPick(p) => {
                for (_, v) in &p.modal.modes {
                    effects(v, seen);
                }
            }
            Effect::Pay(p) => cost(&p.cost, seen),
            Effect::PayMust(p) => cost(&p.cost, seen),
            Effect::ForEachPlayer(x) => for_each_player(&x.body, seen),
            Effect::Discard(d) => match &**d {
                Discard::Cards { players, count, .. } => {
                    player_set(players, seen);
                    value(count, seen);
                }
            },
            Effect::BindValue(_, v) => value(v, seen),
            Effect::BecomeMonarch(p) => player_ref(*p, seen),
            Effect::Sacrifice { players, set, .. } | Effect::SacrificeN { players, set, .. } => {
                player_set(players, seen);
                obj_set(set, seen);
            }
            Effect::PlayCards(p) => obj_set(&p.set, seen),
            // CR 601.3: the card the permission allows to be cast; the cast
            // itself reads its own characteristics.
            Effect::MayCastThisTurn(o) => obj_ref(*o, seen),
            // CR 615.1: the sources whose damage the shield prevents.
            Effect::CreateShield(x) => filter(&x.sources, seen),
            // CR 118.9: the linked card is not a target of this instruction.
            Effect::PlayHidden { .. } => {}
            // CR 603.12: the reflexive trigger's body is the controller's own.
            Effect::Reflexive { body, .. } => effects(&body.effects, seen),
            // CR 610.3a (M1S-11, seam M1-IR2).
            Effect::ReturnAfter { objects, until } => return_after(objects, *until, seen),
            // CR 701.34a, 104.3e, 700.2b: these read no target.
            Effect::Proliferate(_) | Effect::LoseGame(_) | Effect::ModesUnchosen { .. } => {}
            // M1P-0b (seam M1P): the lanes refuse these in compile ([`m1p_effect`]).
            Effect::AddCombatAfterThis
            | Effect::CreateEmblem(_)
            | Effect::Fight { .. }
            | Effect::PutAttacking { .. }
            | Effect::DieExileThisTurn(_)
            | Effect::ReturnAtNextEndStep { .. }
            | Effect::PreventToObject(_) => m1p_effect(e, seen),
            Effect::SacrificeAny { .. }
            | Effect::PutFromHand { .. }
            | Effect::ChooseMove { .. } => planned(e, seen),
        }
    }
}

/// `DamageFrom`'s reads: its source (whose information a target source
/// keeps, CR 608.2h), recipient and amount.
fn damage_from(source: ObjRef, to: &Recipient, amount: &Value, seen: &mut Seen) {
    obj_ref(source, seen);
    if let ObjRef::Target(i) = source {
        note_info(i, seen);
    }
    recipient(to, seen);
    value(amount, seen);
}

/// The reads of an M1P seam effect (M1P-0b): what each names, though its
/// lane refuses it in compile until it lands.
fn m1p_effect(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::Fight { a, b } => {
            obj_ref(*a, seen);
            obj_ref(*b, seen);
        }
        Effect::PutAttacking { from } => filter(from, seen),
        Effect::DieExileThisTurn(s) | Effect::ReturnAtNextEndStep { set: s, .. } => {
            obj_set(s, seen);
        }
        Effect::PreventToObject(x) => obj_set(&x.set, seen),
        _ => {}
    }
}
