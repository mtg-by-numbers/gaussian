//! `gx-compile::layout::parts::craft_leg`: craft's material cost (CR 702.167a,
//! 118.3, 602.2b, 406.2): exile `n` objects, each a permanent the activator
//! controls or a card in their graveyard, that pass one filter. The set is the
//! front end's two-arm union; the battlefield arm may add "not the source",
//! which the payment never offers. Any other set is not this leg.

use gx_ir::effect::Destination;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_prog::spell;

use crate::filter::{self, Refusal, Site, Subtypes};

/// The craft leg of a move cost, or `None` when the set is not that union to
/// exile (CR 702.167a, 406.2): `n` objects of the activator's battlefield or
/// graveyard, one filter for both.
pub(crate) fn of(
    set: &ObjSet,
    count: u8,
    to: Destination,
    st: &Subtypes,
) -> Option<Result<spell::Leg, Refusal>> {
    let me = Some(PlayerSet::One(PlayerRef::You));
    let ObjSet::Union(v) = set else {
        return None;
    };
    let [
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: bf_who,
            filter: bf,
        },
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players: gy_who,
            filter: gy,
        },
    ] = v.as_slice()
    else {
        return None;
    };
    if to != Destination::Exile || *bf_who != me || *gy_who != me {
        return None;
    }
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    if count == 0 || (bf != gy && *bf != Filter::AllOf(vec![gy.clone(), other])) {
        return Some(Err("engine:cost move craft".into()));
    }
    Some(
        filter::compile_with(gy, Site::Cost, st, filter::fills::COST).map(|filter| spell::Leg {
            kind: gx_prog::spell_legs::CRAFT_EXILE,
            n: u16::from(count),
            filter,
        }),
    )
}
