//! `gx-view::trig_index::classes`: the zone-move classes a program trigger
//! hears (03 "Bucket keys"; CR 603.6, 603.6c).

use gx_prog::spell::On;
use gx_prog::static_cond::zone_bit::BATTLEFIELD;
use gx_state::zone::ZoneClass;

/// The zone-move classes of a move into exile, a hand, or a library from `from` (CR 406.1, 603.6c, 603.10a).
fn into_zone_classes(on: On, from: u8) -> u16 {
    const fn b(c: ZoneClass) -> u16 {
        1 << c as u16
    }
    let (leave, to) = match on {
        On::ToExile(_) => (ZoneClass::LeaveExile, ZoneClass::ToExile),
        // Engine point (CR 603.6): a to-hand row hears only leaves-the-battlefield.
        On::ToHand(_) if gx_state::mutant::on("to-hand-hears-leave-only") => {
            return b(ZoneClass::LeaveHand);
        }
        On::ToHand(_) => (ZoneClass::LeaveHand, ZoneClass::ToHand),
        // Engine point (CR 603.6c): a to-library row hears only leaves-the-battlefield.
        _ if gx_state::mutant::on("to-library-hears-leave-only") => {
            return b(ZoneClass::LeaveLibrary);
        }
        _ => (ZoneClass::LeaveLibrary, ZoneClass::ToLibrary),
    };
    let of = |zones: u8, class: ZoneClass| if from & zones != 0 { b(class) } else { 0 };
    of(BATTLEFIELD, leave) | of(!BATTLEFIELD, to)
}

/// The zone-move classes of a program trigger's zone change (03 "Bucket
/// keys"): "leaves the battlefield" is every class out of it (CR 603.6c).
pub fn zone_classes(on: On) -> u16 {
    const fn b(c: ZoneClass) -> u16 {
        1 << c as u16
    }
    match on {
        // Engine point (CR 603.6): wrong, an enters row hears a permanent dying.
        On::Enter if gx_state::mutant::on("enter-read-as-die") => b(ZoneClass::Die),
        On::Enter | On::CreatesToken => b(ZoneClass::Enter),
        // CR 305.1, 614.6: a play whose land is put elsewhere instead is heard too. `gx-core` asks
        // the class `Other` for it beside the move's own, so that no other row of a move to a
        // graveyard or exile is tested for a land play.
        On::PlaysLand | On::PlaysLandFrom(_) => b(ZoneClass::Enter) | b(ZoneClass::Other),
        On::Die => b(ZoneClass::Die),
        // CR 701.21a: a sacrifice leaves the battlefield for any zone; `gx-core`'s
        // subject test keeps only the moves whose cause is a sacrifice.
        On::Leave | On::Unattached | On::Sacrifice => {
            b(ZoneClass::Die)
                | b(ZoneClass::LeaveExile)
                | b(ZoneClass::LeaveHand)
                | b(ZoneClass::LeaveLibrary)
                | b(ZoneClass::LeaveOther)
        }
        // CR 700.4: every class out of the battlefield but the one into a graveyard.
        On::LeaveAlive => {
            let alive = b(ZoneClass::LeaveExile)
                | b(ZoneClass::LeaveHand)
                | b(ZoneClass::LeaveLibrary)
                | b(ZoneClass::LeaveOther);
            // Engine point: a permanent that dies is heard too.
            if gx_state::mutant::on("leave-alive-hears-a-death") {
                return alive | b(ZoneClass::Die);
            }
            alive
        }
        // CR 406.1, 603.6c, 603.10a: the zones it may leave; `gx-core` tells those off the battlefield apart.
        On::ToExile(from) | On::ToHand(from) | On::ToLibrary(from) => into_zone_classes(on, from),
        On::LeaveToHand => b(ZoneClass::LeaveHand),
        // CR 903.9b, 603.10a: a permanent moving from the battlefield to the command zone.
        On::LeaveToCommand => {
            // Engine point (CR 903.9b): hears `ToCommand` instead of `LeaveOther`.
            if gx_state::mutant::on("leave-to-command-hears-to-command-only") {
                return b(ZoneClass::ToCommand);
            }
            b(ZoneClass::LeaveOther)
        }
        On::ToGraveyard => {
            // Engine point: a card put into a graveyard from a library or a
            // hand is not heard, only one from the battlefield.
            if gx_state::mutant::on("to-graveyard-misses-mill") {
                return b(ZoneClass::Die);
            }
            b(ZoneClass::Die) | b(ZoneClass::ToGraveyard)
        }
        // CR 701.6a: a countered spell goes to the zone its counter names.
        On::Countered => {
            // Engine point: only the graveyard is heard.
            if gx_state::mutant::on("countered-graveyard-only") {
                return b(ZoneClass::ToGraveyard);
            }
            b(ZoneClass::ToGraveyard)
                | b(ZoneClass::ToExile)
                | b(ZoneClass::ToHand)
                | b(ZoneClass::ToLibrary)
        }
        // CR 701.17a, 701.17c: a milled card goes to a graveyard, or where a replacement sends
        // it; `gx-core`'s subject test keeps only the moves whose cause is a mill.
        On::Mills => {
            // Engine point (CR 701.17c): only a card that reaches a graveyard is heard.
            if gx_state::mutant::on("mill-replaced-not-heard") {
                return b(ZoneClass::ToGraveyard);
            }
            b(ZoneClass::ToGraveyard)
                | b(ZoneClass::ToExile)
                | b(ZoneClass::ToHand)
                | b(ZoneClass::ToLibrary)
                | b(ZoneClass::Enter)
        }
        // CR 701.9a, 701.9c, 702.29c: a discard (a cycled card too) is a move from a
        // hand, to a graveyard or, when a replacement redirects it, to exile, a
        // library, a hand or the battlefield; `gx-core`'s subject test keeps only the moves whose
        // cause is a discard.
        On::Discard => {
            // Engine point (CR 701.9c): only a move to a graveyard is heard.
            if gx_state::mutant::on("discard-replaced-not-heard") {
                return b(ZoneClass::ToGraveyard);
            }
            b(ZoneClass::ToGraveyard)
                | b(ZoneClass::ToExile)
                | b(ZoneClass::ToHand)
                | b(ZoneClass::ToLibrary)
                | b(ZoneClass::ToStack)
                | b(ZoneClass::ToCommand)
                | b(ZoneClass::Enter)
        }
        // CR 603.10a: a card leaves a graveyard for any other zone; `gx-core`'s
        // subject test keeps only the moves whose source zone is a graveyard.
        On::LeaveGraveyard => {
            b(ZoneClass::Enter)
                | b(ZoneClass::ToExile)
                | b(ZoneClass::ToHand)
                | b(ZoneClass::ToLibrary)
                | b(ZoneClass::ToStack)
                | b(ZoneClass::ToCommand)
        }
        _ => 0,
    }
}
