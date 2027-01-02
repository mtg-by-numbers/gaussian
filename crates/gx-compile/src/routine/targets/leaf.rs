//! `gx-compile::routine::targets::leaf`: the walk's readers of the smaller IR
//! families (a measure, a cost, a library instruction, an excess-damage
//! instruction, a token creation, a continuous effect, a modal pick, a
//! discard), each noting the targets it names (CR 115.1, 608.2h).

use super::{
    Seen, effects, filter, note_info, obj_ref, obj_set, player_ref, player_set, recipient, value,
};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::discard::Discard;
use gx_ir::filter::PlayerRef;
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::flow::Measure;
use gx_ir::library::{Chosen, Dest, ExileStop, Library, Pair};
use gx_ir::value::Value;

pub(super) fn measure(m: &Measure, seen: &mut Seen) {
    match m {
        Measure::Life | Measure::Speed => {}
        Measure::Count(f) => filter(f, seen),
    }
}

pub(super) fn cost(c: &Cost, seen: &mut Seen) {
    for p in &c.parts {
        match p {
            CostPart::Mana(_)
            | CostPart::ManaChosenX(_)
            | CostPart::ManaAnyNumberOfTimes(_)
            | CostPart::Tap
            | CostPart::Untap
            | CostPart::Exert
            | CostPart::TapHost
            | CostPart::DiscardHand
            | CostPart::RevealHand
            | CostPart::PayEnergy(_)
            | CostPart::PayEnergyAnyAmount
            | CostPart::PayEnergyOneOrMore
            | CostPart::CollectEvidence(_)
            | CostPart::CollectEvidenceX
            | CostPart::ManaUpToTimes(..)
            | CostPart::GetCounters { .. }
            | CostPart::Blight(_) => {}
            // Counters on the source name no target (CR 118.3).
            CostPart::PutCountersOnSource { .. } => {}
            CostPart::Announced { part, .. } | CostPart::Together { part, .. } => cost(
                &Cost {
                    parts: vec![(**part).clone()],
                },
                seen,
            ),
            CostPart::Sacrifice { set, .. } | CostPart::SacrificeAll { set } => obj_set(set, seen),
            CostPart::Discard { filter: f, .. }
            | CostPart::Helped { by: f, .. }
            | CostPart::RemoveCountersFrom { filter: f, .. }
            | CostPart::PutCountersOn { filter: f, .. } => filter(f, seen),
            CostPart::PayLife(v)
            | CostPart::PayEnergyValue(v)
            | CostPart::ManaCounted { x: v, .. } => value(v, seen),
            CostPart::RemoveCounters { from, .. } => obj_set(from, seen),
            // The object whose mana cost is paid (CR 118.6), and the one unattached (CR 701.3d).
            CostPart::ManaCostOf(r) | CostPart::Unattach(r) => obj_ref(*r, seen),
            // A tap of other permanents reads its set, so a target the set
            // names is a target the activation announces (CR 602.2b,
            // 702.122a).
            CostPart::TapUntapped { set, .. }
            | CostPart::TapPower { set, .. }
            | CostPart::UntapTapped { set, .. }
            | CostPart::MoveAll { set, .. }
            | CostPart::Move { set, .. } => {
                obj_set(set, seen);
            }
            CostPart::ManaChange { by, .. } => value(by, seen),
            // M1P-0b (seam M1P): costs of the loyalty and additional-cost lanes.
            CostPart::Loyalty(_) | CostPart::LoyaltyX | CostPart::LeastX(_) | CostPart::XOf(_) => {}
            CostPart::OneOf(v) => {
                for x in v {
                    cost(x, seen);
                }
            }
            CostPart::Behold(f, _)
            | CostPart::OwnOrWarped(f)
            | CostPart::RevealCards { filter: f, .. } => filter(f, seen),
        }
    }
}

/// The filters a pair reads.
fn pair_filters(p: &Pair) -> &[gx_ir::filter::Filter] {
    match p {
        Pair::OfEach(fs) => fs,
        Pair::SharedLandType { filter, .. } => core::slice::from_ref(filter),
    }
}

/// The seats, filters and count a pair or counted search reads.
fn pair_reads(l: &Library, seen: &mut Seen) {
    match l {
        Library::SearchPair {
            searcher,
            owner,
            pair,
            ..
        } => {
            player_ref(*searcher, seen);
            player_ref(*owner, seen);
            pair_filters(pair).iter().for_each(|f| filter(f, seen));
        }
        Library::SearchUpTo {
            searcher,
            owner,
            filter: f,
            max,
            ..
        } => {
            player_ref(*searcher, seen);
            player_ref(*owner, seen);
            filter(f, seen);
            value(max, seen);
        }
        Library::SearchZones(z) => {
            player_ref(z.searcher, seen);
            player_ref(z.owner, seen);
            z.filters.iter().for_each(|f| filter(f, seen));
        }
        _ => {}
    }
}

/// The players, the filter and the count a reveal of a set of cards names (CR 701.20a).
fn reveal_reads(l: &Library, seen: &mut Seen) {
    match l {
        Library::RevealMatching {
            player,
            filter: f,
            count,
        } => {
            player_ref(*player, seen);
            filter(f, seen);
            value(count, seen);
        }
        Library::RevealTops { players, n } => {
            player_set(players, seen);
            value(n, seen);
        }
        Library::RevealAtRandom { player, n, .. } => {
            player_ref(*player, seen);
            value(n, seen);
        }
        _ => {}
    }
}

pub(super) fn library(l: &Library, seen: &mut Seen) {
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
        Library::SearchPair { .. } | Library::SearchUpTo { .. } | Library::SearchZones(_) => {
            pair_reads(l, seen)
        }
        Library::Shuffle(p) | Library::ShuffleIfSearched(p) => player_set(p, seen),
        Library::Put { .. } | Library::PutAttacking { .. } => put_reads(l, seen),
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
        Library::RevealUntil { .. }
        | Library::RevealUntilRest { .. }
        | Library::ExileUntil { .. } => until_reads(l, seen),
        Library::RevealFound(_) => {}
        Library::RevealMatching { .. }
        | Library::RevealTops { .. }
        | Library::RevealAtRandom { .. } => reveal_reads(l, seen),
        // CR 702.75a: `n` and `link` are numbers, so no target is named.
        Library::Hideaway { .. } => {}
        // M1P-0b (seam M1P): the lanes refuse these in compile; the walk reads the
        // players, values and filters they name.
        Library::ExilePlayable {
            owner: player, n, ..
        }
        | Library::ExileTop { player, n }
        | Library::ExileTopFaceDown { player, n } => {
            player_ref(*player, seen);
            value(n, seen);
        }
        Library::LookArrange { .. } | Library::RevealArrange { .. } | Library::LookOther { .. } => {
            arrange_reads(l, seen)
        }
        Library::RevealArrangeCounters {
            player,
            n,
            pick,
            count,
            ..
        } => {
            player_ref(*player, seen);
            value(n, seen);
            value(count, seen);
            filter(pick, seen);
        }
        Library::PutFoundOnTop(_) | Library::SplitFound { .. } => {}
        Library::MayPlayUntil { card, .. } => obj_ref(*card, seen),
        Library::MayPlayLinked { .. } => {}
    }
}

/// The player whose library is taken from until a card is found, the filter that card passes and
/// the limit of a free cast (CR 608.2h).
fn until_reads(l: &Library, seen: &mut Seen) {
    match l {
        Library::RevealUntil {
            player, filter: f, ..
        } => {
            player_ref(*player, seen);
            filter(f, seen);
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
        Library::ExileUntil { player, stop, .. } => {
            player_ref(*player, seen);
            if let ExileStop::Found(f) | ExileStop::FoundMany(f, _) = stop {
                filter(f, seen);
            }
            if let ExileStop::FoundMany(_, n) = stop {
                value(n, seen);
            }
        }
        _ => {}
    }
}

/// The player whose library is read, the number of cards and the cards that may
/// be taken of a look or a reveal whose cards go to two places.
fn arrange_reads(l: &Library, seen: &mut Seen) {
    if let Library::LookArrange {
        player, n, pick, ..
    }
    | Library::RevealArrange {
        player, n, pick, ..
    }
    | Library::LookOther {
        library: player,
        n,
        pick,
        ..
    } = l
    {
        player_ref(*player, seen);
        value(n, seen);
        filter(pick, seen);
    }
}

fn put_reads(l: &Library, seen: &mut Seen) {
    let (from, controller, returned, counters, at) = match l {
        Library::Put {
            from,
            to,
            controller,
            ..
        } => (
            from,
            *controller,
            matches!(
                *to,
                Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_)
            ),
            None,
            None,
        ),
        Library::PutAttacking {
            from,
            controller,
            counters,
            at,
            ..
        } => (from, *controller, true, counters.as_ref(), *at),
        _ => return,
    };
    if let Chosen::Set(s) = from {
        obj_set(s, seen);
    }
    player_ref(controller, seen);
    counters.iter().for_each(|(_, n)| value(n, seen));
    at.iter().for_each(|p| player_ref(*p, seen));
    if let Chosen::Set(ObjSet::One(ObjRef::Target(i))) = from
        && *i < 8
    {
        seen.moved_any |= 1 << *i;
        if returned {
            seen.returned |= 1 << *i;
        }
    }
}

/// The source and the damaged object of an excess-damage instruction are both
/// objects whose information the routine reads (CR 120.4a, 608.2h).
pub(super) fn damage_excess(source: &ObjRef, to: &ObjRef, amount: &Value, seen: &mut Seen) {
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

/// CR 111.1, 115.1: token abilities are compiled on the token face, never in
/// the enclosing routine's register frame; the count and the creator are read.
pub(super) fn tokens(k: &gx_ir::tokens::CreateTokens, seen: &mut Seen) {
    player_ref(k.who, seen);
    value(&k.count, seen);
}

/// Bit masks of targets whose controller the body changes with a continuous
/// effect, and whose controller it names (CR 608.2c, 608.2h).
#[derive(Default)]
pub(in crate::routine) struct Ctl {
    pub(in crate::routine) controlled: u8,
    pub(in crate::routine) read: u8,
    /// Those a filter names ("creatures its controller controls").
    pub(in crate::routine) filter: u8,
}

/// Notes that `p` names the controller of target `i`.
pub(super) fn read_controller(p: PlayerRef, i: u8, seen: &mut Seen) {
    seen.ctl.read |= u8::from(i < 8 && matches!(p, PlayerRef::ControllerOf(_))) << (i & 7);
}

/// The object that is copied (CR 707.2): an operand. A target that an instruction before moved is
/// copied as it last existed, which is information about it (CR 608.2h).
pub(super) fn copied(o: ObjRef, seen: &mut Seen) {
    obj_ref(o, seen);
    if let ObjRef::Target(i @ 0..8) = o
        && seen.moved_any & (1 << i) != 0
    {
        note_info(i, seen);
    }
}

/// A continuous effect's recipients and its computed pumps.
pub(super) fn continuous(ce: &gx_ir::continuous::Continuous, seen: &mut Seen) {
    for c in &ce.changes {
        match c {
            gx_ir::change::Change::CopyOf(ObjRef::Paid(k @ 0..8), _) => {
                super::seam::held_paid(*k, true, seen);
            }
            gx_ir::change::Change::CopyOf(of, _) => copied(*of, seen),
            _ => {}
        }
    }
    recipient(&ce.on, seen);
    if ce
        .changes
        .iter()
        .any(|c| matches!(c, gx_ir::change::Change::Control))
    {
        match &ce.on {
            gx_ir::effect::Recipient::Target(i)
            | gx_ir::effect::Recipient::Objects(ObjSet::One(ObjRef::Target(i)))
                if *i < 8 =>
            {
                seen.ctl.controlled |= 1 << *i;
            }
            _ => {}
        }
    }
    for ch in &ce.changes {
        match ch {
            gx_ir::change::Change::PumpExpr { power, toughness } => {
                value(power, seen);
                value(toughness, seen);
            }
            gx_ir::change::Change::SetBasePtExpr { power, toughness } => {
                power.iter().chain(toughness).for_each(|v| value(v, seen));
            }
            _ => {}
        }
        if let gx_ir::change::Change::Rule(r) = ch {
            match &**r {
                gx_ir::rule::Rule::MustBlockObject(o) => {
                    obj_ref(*o, seen);
                    if *o == ObjRef::EventSubject {
                        seen.event_group = true;
                    }
                }
                gx_ir::rule::Rule::MustAttackPlayer(p) => player_ref(*p, seen),
                _ => {}
            }
        }
    }
}

/// Every mode a modal-pick effect may pick reads its own targets (CR 700.2).
pub(super) fn modal_pick(p: &gx_ir::modal::ModalPick, seen: &mut Seen) {
    for (_, v) in &p.modal.modes {
        effects(v, seen);
    }
}

/// The players a discard names, and its count.
pub(super) fn discard(d: &Discard, seen: &mut Seen) {
    match d {
        Discard::Cards { players, count, .. } => {
            player_set(players, seen);
            value(count, seen);
        }
        Discard::AnyNumber => {}
        Discard::Objects(s) => obj_set(s, seen),
        Discard::Picked {
            player, filter: f, ..
        } => {
            player_ref(*player, seen);
            filter(f, seen);
        }
        Discard::AllBut { player, keep } => {
            player_ref(*player, seen);
            value(keep, seen);
        }
        Discard::ChosenFromShown {
            chooser,
            from,
            shown,
            filter: f,
            count,
            ..
        } => {
            player_ref(*chooser, seen);
            player_ref(*from, seen);
            shown.iter().for_each(|n| value(n, seen));
            filter(f, seen);
            value(count, seen);
        }
        Discard::ChosenFromHand {
            chooser,
            from,
            filter: f,
            ..
        } => {
            player_ref(*chooser, seen);
            player_ref(*from, seen);
            filter(f, seen);
        }
    }
}
