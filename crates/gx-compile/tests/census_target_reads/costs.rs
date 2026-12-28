//! The walk of [`super`] over a body's costs and library searches, in a file of
//! its own for the length cap.

use super::*;

pub(super) fn cost(c: &Cost, seen: &mut Seen) {
    for p in &c.parts {
        match p {
            CostPart::Mana(_)
            | CostPart::ManaChosenX(_)
            | CostPart::Blight(_)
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
            | CostPart::CollectEvidence(_) => {}
            // CR 118.3: counters on the source name no target.
            CostPart::PutCountersOnSource { .. } => {}
            CostPart::Sacrifice { set, .. }
            | CostPart::SacrificeX { set }
            | CostPart::SacrificeAll { set } => obj_set(set, seen),
            CostPart::Discard { filter: f, .. }
            | CostPart::DiscardX { filter: f }
            | CostPart::RemoveCountersFrom { filter: f, .. } => filter(f, seen),
            CostPart::PayLife(v) | CostPart::ManaCounted { x: v, .. } => value(v, seen),
            CostPart::RemoveCounters { from, .. } => obj_ref(*from, seen),
            CostPart::ManaCostOf(r) => obj_ref(*r, seen),
            CostPart::TapUntapped { set, .. }
            | CostPart::TapPower { set, .. }
            | CostPart::TapX { set }
            | CostPart::ExileX { set }
            | CostPart::Move { set, .. } => {
                obj_set(set, seen);
            }
            CostPart::ReduceGenericEach { filter: f, .. }
            | CostPart::ReduceGenericIf {
                opponent_controls: (_, f),
                ..
            } => filter(f, seen),
            CostPart::Loyalty(_) | CostPart::LoyaltyX => {}
            CostPart::OneOf(v) => {
                for x in v {
                    cost(x, seen);
                }
            }
            CostPart::Behold(f) | CostPart::RevealCards { filter: f, .. } => filter(f, seen),
        }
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
        Library::SearchPair { pair, .. } => match pair {
            Pair::OfEach(fs) => fs.iter().for_each(|f| filter(f, seen)),
            Pair::SharedLandType { filter: f, .. } => filter(f, seen),
        },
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
        Library::Shuffle(p) => player_set(p, seen),
        Library::Put {
            from, controller, ..
        } => {
            if let Chosen::Set(s) = from {
                obj_set(s, seen);
            }
            player_ref(*controller, seen);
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
        Library::RevealFound(_) | Library::Hideaway { .. } => {}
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
        Library::RevealAtRandom { player } => player_ref(*player, seen),
        Library::RevealPiles { player, .. } | Library::RevealPilesChosen { player, .. } => {
            player_ref(*player, seen)
        }
        Library::PutAttacking {
            from,
            controller,
            counters,
            at,
            ..
        } => {
            if let Chosen::Set(s) = from {
                obj_set(s, seen);
            }
            player_ref(*controller, seen);
            if let Some((_, count)) = counters {
                value(count, seen);
            }
            at.iter().for_each(|p| player_ref(*p, seen));
        }
        Library::ExilePlayable { player, n, .. }
        | Library::ExileTop { player, n }
        | Library::ExileTopFaceDown { player, n } => {
            player_ref(*player, seen);
            value(n, seen);
        }
        Library::ExileHeld {
            owner, n, player, ..
        } => {
            player_ref(*owner, seen);
            player_ref(*player, seen);
            value(n, seen);
        }
        Library::LookArrange {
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
        } => {
            player_ref(*player, seen);
            value(n, seen);
            filter(pick, seen);
        }
        Library::ExileUntil { player, stop, .. } => {
            player_ref(*player, seen);
            if let gx_ir::library::ExileStop::Found(f) = stop {
                filter(f, seen);
            }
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
        Library::SeparateSet(s) => {
            obj_set(&s.set, seen);
            s.chooser.iter().for_each(|p| player_ref(*p, seen));
        }
        Library::MayPlayUntil { card, .. } => super::obj_ref(*card, seen),
        Library::MayPlayLinked { .. } => {}
    }
}
