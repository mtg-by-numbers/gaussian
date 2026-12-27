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
use gx_ir::arith::Expr;
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Prop, Zone};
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
pub(super) fn counts_own_yard(n: &Num) -> bool {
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

/// Whether `n` counts the permanents of a battlefield set, or is the
/// greatest power among them (CR 122.6, 614.12, 208.1).
pub(super) fn on_battlefield(n: &Num) -> bool {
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
        Num::Expr(e) => matches!(&**e, Expr::Most(Prop::Power, s) if bf(s)),
        _ => false,
    }
}

/// Whether `n` counts the cards of graveyards or hands: the entering
/// permanent's controller's own, its opponents' or every player's (CR 122.6,
/// 614.12). Exile is left out: a card face down there has no characteristics.
pub(super) fn counts_cards(n: &Num) -> bool {
    matches!(
        n,
        Num::Count(s) if matches!(
            &**s,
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
    )
}
