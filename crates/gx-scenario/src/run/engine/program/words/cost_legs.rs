//! `gx-scenario::run::engine::program::words::cost_legs`: an activated ability's
//! cost parts compiled for the engine (docs/hld/16-scenarios.md, "Card
//! table"), split out of `program::words`.

use super::super::cr2_costs;
use super::{Ids, Mutation, words_filter};
use crate::dsl::{Activated, FilterWords, LegWord};
use gx_prog::filter::Filter;
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;

/// A leg of `n` objects the filter picks, as the engine reads it (CR 701.21a,
/// 701.9a, 602.2b, 702.122a).
fn object_leg(
    kind: u8,
    n: u16,
    fw: &FilterWords,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Leg, String> {
    Ok(Leg {
        kind,
        n,
        filter: words_filter(fw, 0, ids, m)?,
    })
}

/// A counter cost leg (CR 118.3, 602.2b, 122.6): `n` is the amount in bits 0
/// to 7 and the counter kind in bits 8 to 15.
fn counter_leg(kind: u8, id: u8, n: u8) -> Leg {
    Leg {
        kind,
        n: u16::from(n) | u16::from(id) << 8,
        filter: Filter::ANY,
    }
}

/// The leg of a cost that puts counters on the source or removes some (CR 118.3, 602.2b, 122.6): they
/// ride in `n` (amount in bits 0 to 7, kind in bits 8 to 15), as the leg reads them.
fn own_counters(l: &LegWord, m: Mutation) -> Leg {
    match l {
        LegWord::AddCountersSelf(id, n) => counter_leg(leg::ADD_COUNTERS_SELF, *id, *n),
        LegWord::RemoveCountersSelf(id, n) if m == Mutation::RemoveCounterFree => {
            counter_leg(leg::ADD_COUNTERS_SELF, *id, *n)
        }
        LegWord::RemoveCountersSelf(id, n) => counter_leg(leg::REMOVE_COUNTERS_SELF, *id, *n),
        LegWord::RemoveAllCounters(id) => counter_leg(
            spell_legs::REMOVE_COUNTERS_SELF_X,
            *id,
            spell_legs::ALL_COUNTERS,
        ),
        _ => plain_leg(0, 0),
    }
}

/// A cost leg that moves the ability's own source to its owner's hand
/// (`hand`) or to exile (CR 118.3, 602.2b, 400.3, 406.2): one object, no
/// filter, no `Choose` decision. No other object can stand in for it.
fn self_move_leg(hand: bool, m: Mutation) -> Leg {
    // The `MoveSelfCostStaysPut` wrong engine leaves the source where it is.
    if m == Mutation::MoveSelfCostStaysPut {
        return Leg {
            kind: leg::REQUIRES_CONTROL,
            n: 0,
            filter: Filter::ANY,
        };
    }
    Leg {
        kind: if hand {
            spell_legs::MOVE_SELF
        } else {
            spell_legs::MOVE_SELF_EXILE
        },
        n: 1,
        filter: Filter::ANY,
    }
}

/// A cost leg that returns permanents to hand (`hand`) or exiles them; the
/// destination-swapped wrong engine reads the other kind (CR 400.3, 406.2).
fn move_leg(
    hand: bool,
    n: u16,
    fw: &FilterWords,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Leg, String> {
    let kind = if hand != (m == Mutation::MoveCostDestinationSwapped) {
        leg::MOVE
    } else {
        leg::MOVE_EXILE
    };
    object_leg(kind, n, fw, ids, m)
}

/// Whether the wrong engine `m` drops the leg of cost word `l`: a life
/// payment, a loyalty cost or restriction, "once each turn", or an "activate
/// only if you control ..." restriction, each named by its own mutation.
fn dropped(l: &LegWord, m: Mutation) -> bool {
    match l {
        LegWord::Life(_) | LegWord::LifeIdentity | LegWord::LifeHalf => m == Mutation::LifeFree,
        LegWord::LoyaltyAdd(_) | LegWord::LoyaltyRemove(_) => matches!(
            m,
            Mutation::LoyaltyCostDropped
                | Mutation::LoyaltyRestrictionsDropped
                | Mutation::OncePerTurnDropped
        ),
        LegWord::OncePerTurn | LegWord::OnceEver => m == Mutation::OncePerTurnDropped,
        LegWord::MaxPerTurn(_) | LegWord::MaxPerTurnCount(_) => matches!(
            m,
            Mutation::OncePerTurnDropped | Mutation::RestrictionDropped
        ),
        LegWord::RequiresControl(..) | LegWord::RequiresTotal(..) => {
            m == Mutation::RestrictionDropped
        }
        // CR 601.2h: the chosen leg no longer counts toward the hand check.
        LegWord::Discard(..) => m == Mutation::DiscardLegsSeparate,
        _ => false,
    }
}

/// An activated ability's cost parts, as the mutation reads them.
pub(in super::super) fn legs(
    a: &Activated,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Vec<Leg>, String> {
    if m == Mutation::CostLegsDropped {
        return Ok(Vec::new());
    }
    let mut out: Vec<Leg> = a
        .costs
        .iter()
        .filter(|l| !dropped(l, m))
        .map(|l| match l {
            LegWord::SacrificeThis => Ok(Leg {
                kind: leg::SACRIFICE_SELF,
                n: 1,
                filter: Filter::ANY,
            }),
            LegWord::Sacrifice(n, fw) => object_leg(leg::SACRIFICE, *n, fw, ids, m),
            LegWord::SacrificeX(fw) => object_leg(spell_legs::SACRIFICE_X, 1, fw, ids, m),
            LegWord::RecordPaid(k, p) => Ok(cr2_costs::record_leg(*k, *p)),
            LegWord::Discard(n, fw) => object_leg(leg::DISCARD, *n, fw, ids, m),
            LegWord::DiscardRandom(n, fw) => random_leg(*n, fw, ids, m),
            LegWord::SacrificeAnotherAsX(fw) => {
                object_leg(leg::SACRIFICE_OTHER_POWER, 1, fw, ids, m)
            }
            LegWord::SacrificeAsX(k, fw) => object_leg(m.recording_leg(*k), 1, fw, ids, m),
            LegWord::Tap(n, fw) => object_leg(leg::TAP_UNTAPPED, *n, fw, ids, m),
            LegWord::TapX(fw) => object_leg(spell_legs::TAP_UNTAPPED_X, 1, fw, ids, m),
            LegWord::TapPower(n, fw) => object_leg(leg::TAP_POWER, *n, fw, ids, m),
            LegWord::MoveToHand(n, fw) | LegWord::MoveToExile(n, fw) => {
                move_leg(matches!(l, LegWord::MoveToHand(..)), *n, fw, ids, m)
            }
            LegWord::UntapThis => Ok(cr2_costs::untap_leg()),
            LegWord::DiscardHand => Ok(Leg {
                kind: spell_legs::DISCARD_HAND,
                n: 1,
                filter: Filter::ANY,
            }),
            LegWord::ExileFromGraveyard(..) | LegWord::ReturnFromGraveyard(..) => {
                cr2_costs::yard_leg(l, ids, m)
            }
            LegWord::MoveThisToHand | LegWord::MoveThisToExile => {
                Ok(self_move_leg(matches!(l, LegWord::MoveThisToHand), m))
            }
            LegWord::AddCountersSelf(..)
            | LegWord::RemoveCountersSelf(..)
            | LegWord::RemoveAllCounters(_) => Ok(own_counters(l, m)),
            LegWord::Life(0) if m == Mutation::ZeroLifePaymentRefused => {
                Ok(plain_leg(leg::LIFE, u16::MAX))
            }
            LegWord::Life(n) => Ok(plain_leg(leg::LIFE, *n)),
            LegWord::Energy(n) => Ok(plain_leg(spell_legs::PAY_ENERGY, u16::from(*n))),
            LegWord::LifeIdentity => Ok(plain_leg(leg::LIFE_IDENTITY, 0)),
            LegWord::LifeHalf => Ok(plain_leg(gx_prog::spell_legs::LIFE_HALF, 0)),
            LegWord::LoyaltyAdd(n) => Ok(plain_leg(leg::LOYALTY_ADD, *n)),
            LegWord::LoyaltyRemove(_) if m == Mutation::LoyaltyNegativeFree => {
                Ok(plain_leg(leg::LOYALTY_ADD, 0))
            }
            LegWord::LoyaltyRemove(n) => Ok(plain_leg(leg::LOYALTY_REMOVE, *n)),
            LegWord::OncePerTurn => Ok(plain_leg(leg::ONCE_PER_TURN, 1)),
            LegWord::MaxPerTurn(n) => Ok(plain_leg(gx_prog::spell_legs::MAX_PER_TURN, *n)),
            LegWord::MaxPerTurnCount(fw) => cr2_costs::requires_total(
                gx_prog::spell_legs::MAX_PER_TURN,
                gx_prog::spell_legs::MAX_PER_COUNT,
                fw,
                ids,
                m,
            ),
            LegWord::OnceEver => Ok(plain_leg(gx_prog::spell_legs::ONCE_EVER, 1)),
            LegWord::RequiresControl(n, fw) => cr2_costs::requires(false, *n, fw, ids, m),
            LegWord::RequiresSameName(n, fw) => cr2_costs::requires(true, *n, fw, ids, m),
            LegWord::RequiresTotal(kind, n, fw) => cr2_costs::requires_total(*kind, *n, fw, ids, m),
            LegWord::ReduceEach(per, fw) => cr2_costs::reduce_each(*per, fw, ids, m),
            LegWord::ReduceIf(n, k, fw) => cr2_costs::reduce_if(*n, *k, fw, ids, m),
        })
        .collect::<Result<Vec<_>, String>>()?;
    if a.instant {
        out.push(plain_leg(leg::INSTANT_ONLY, 0));
    }
    Ok(out)
}

fn plain_leg(kind: u8, n: u16) -> Leg {
    Leg {
        kind,
        n,
        filter: Filter::ANY,
    }
}

/// `cost discard-random N` (CR 701.9b), a chosen discard under
/// `RandomDiscardChosen` (the player picks: 701.9b broken).
fn random_leg(n: u16, fw: &FilterWords, ids: &mut Ids, m: Mutation) -> Result<Leg, String> {
    let kind = if m == Mutation::RandomDiscardChosen {
        leg::DISCARD
    } else {
        leg::DISCARD_RANDOM
    };
    object_leg(kind, n, fw, ids, m)
}
