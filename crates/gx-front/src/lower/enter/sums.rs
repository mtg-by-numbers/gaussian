//! `gx-front::lower::enter::sums`: an entry counter amount that is the sum of
//! two counts (CR 122.6, 614.1c, 614.12): "for each other Zombie you control
//! and each Zombie card in your graveyard".
//!
//! `Add` of two `CountObjects`, each over the cards of a graveyard the entering
//! permanent's controller owns or over the permanents of a battlefield set,
//! lowers to `Expr::Add` of the two `Value::Count`s, each as `enter::amount`
//! reads it alone. Any other sum refuses `shape:enter counter amount`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::{Refusal, filter, shape};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value as Num;

/// Whether `n` is the sum of two counts, each of the cards of a graveyard its
/// controller owns or of the permanents of a battlefield set (CR 122.6).
fn sums_counts(n: &Num) -> bool {
    let Num::Expr(e) = n else {
        return false;
    };
    let Expr::Add(a, b) = &**e else {
        return false;
    };
    let one = |x: &Num| matches!(x, Num::Count(_)) && (counts_own_yard(x) || on_battlefield(x));
    one(a) && one(b)
}

/// The amount `v`, an `Add`: the sum of two counts, else a refusal.
pub(super) fn amount(v: &Value) -> Result<Num, Refusal> {
    match filter::number(v) {
        Ok(n @ Num::Expr(_)) if sums_counts(&n) => Ok(n),
        _ => Err(shape("enter counter amount")),
    }
}

/// Whether `n` counts the cards of the entering permanent's controller's own
/// graveyard.
fn counts_own_yard(n: &Num) -> bool {
    matches!(
        n,
        Num::Count(s) if matches!(
            &**s,
            ObjSet::Zone {
                zone: Zone::Graveyard,
                players: Some(PlayerSet::One(PlayerRef::You)),
                ..
            }
        )
    )
}

/// Whether `n` counts the permanents of a battlefield set, or is the greatest
/// power, the total toughness, the total mana value or the counters of a kind among them
/// (CR 122.1, 122.6, 614.12, 208.1, 202.3).
fn on_battlefield(n: &Num) -> bool {
    let bf = |s: &ObjSet| {
        matches!(
            s,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            }
        )
    };
    match n {
        Num::Count(s) => bf(s),
        Num::Expr(e) => matches!(
            &**e,
            Expr::Most(Prop::Power, s) | Expr::Sum(Prop::Toughness | Prop::ManaValue, s)
            | Expr::CountersIn(Some(_), s) if bf(s)
        ),
        _ => false,
    }
}

/// Whether `n` counts the cards of graveyards or hands: the entering
/// permanent's controller's own, its opponents' or every player's (CR 122.6,
/// 614.12), or adds up their mana values (CR 202.3). Exile is left out: a card face down there has no characteristics.
fn counts_cards(n: &Num) -> bool {
    let cards = |s: &ObjSet| {
        matches!(
            s,
            ObjSet::Zone {
                zone: Zone::Graveyard | Zone::Hand,
                players: None
                    | Some(
                        PlayerSet::All
                            | PlayerSet::One(PlayerRef::You)
                            | PlayerSet::Opponents(PlayerRef::You)
                    ),
                ..
            }
        )
    };
    match n {
        Num::Count(s) => cards(s),
        Num::Expr(e) => matches!(&**e, Expr::Sum(Prop::ManaValue, s) if cards(s)),
        _ => false,
    }
}

/// `n`, with every seat's tally of this turn less your own, which is how a history of the opponents
/// is lowered, as the one tally of the opponents an entry reads (CR 102.3, 614.1c).
pub(in crate::lower) fn opponents(n: Num) -> Num {
    if let Num::Expr(e) = &n
        && let Expr::Sub(Num::Expr(all), Num::Expr(own)) = &**e
        && let Expr::TurnHistory(PlayerSet::All, h) = **all
        && **own == Expr::TurnHistory(PlayerSet::One(PlayerRef::You), h)
    {
        let theirs = PlayerSet::Opponents(PlayerRef::You);
        return Num::Expr(Box::new(Expr::TurnHistory(theirs, h)));
    }
    n
}

/// Whether an entry reads the number `n` as the permanent enters (CR 614.1c, 614.12): objects or
/// cards in a zone, or a fact of its own spell (CR 601.2h, 702.33d, 702.51c), of the turn (CR
/// 700.4, 702.54b) or of the game (CR 119.1, 903.8). A tally only some programs keep is not among them.
pub(super) fn held(n: &Num) -> bool {
    let Num::Expr(e) = n else {
        return matches!(n, Num::Kicks) || counts_cards(n) || on_battlefield(n);
    };
    match &**e {
        Expr::ConvokeCount(ObjRef::Source)
        | Expr::ManaSpent(ObjRef::Source, _)
        | Expr::ManaSpentFrom(ObjRef::Source, _)
        | Expr::ManaSpentColours(ObjRef::Source)
        | Expr::ManaSpentMaxColour(ObjRef::Source)
        | Expr::CommanderCasts(PlayerRef::You)
        | Expr::Life(PlayerRef::You)
        | Expr::TurnHistory(PlayerSet::All, History::CreaturesDied)
        | Expr::TurnHistory(
            PlayerSet::Opponents(PlayerRef::You),
            History::LifeLost | History::DamageTaken,
        )
        | Expr::TurnHistory(
            PlayerSet::One(PlayerRef::You),
            History::LifeGained
            | History::LifeLost
            | History::DamageTaken
            | History::NonlandEntered
            | History::Draws
            | History::LeftBattlefield
            | History::CreatureLeftBattlefield
            | History::CreatureDiedControlled
            | History::CreatureEntered
            | History::SpellsCast
            | History::NoncreatureSpellsCast
            | History::InstantSorcerySpellsCast
            | History::Sacrifices
            | History::Crimes
            | History::LandsPlayed,
        ) => true,
        _ => counts_cards(n) || on_battlefield(n),
    }
}
