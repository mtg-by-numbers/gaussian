//! `gx-compile::layout::parts::craft_leg`: a cost that exiles `n` objects, each a
//! permanent the payer controls or a card of one more zone of theirs, that pass one
//! filter (CR 118.3, 602.2b, 406.2): the graveyard for craft's materials (CR 702.167a),
//! the hand for "behold a [quality] and exile it" (CR 701.4a). The set is the
//! front end's two-arm union; the battlefield arm may add "not the source",
//! which the payment never offers. Any other set is not this leg.

use gx_ir::effect::Destination;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_prog::spell;

use crate::filter::{self, Refusal, Site, Subtypes};

/// The leg of a move cost whose set is that union, to exile (CR 406.2), or `None`: `n` objects of
/// the payer's battlefield or of the other zone, one filter for both.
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
            zone: other,
            players: gy_who,
            filter: gy,
        },
    ] = v.as_slice()
    else {
        return None;
    };
    let kind = match other {
        Zone::Graveyard => gx_prog::spell_legs::CRAFT_EXILE,
        Zone::Hand => gx_prog::spell_legs::BEHOLD_EXILE,
        _ => return None,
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
            kind,
            n: u16::from(count),
            filter,
        }),
    )
}
