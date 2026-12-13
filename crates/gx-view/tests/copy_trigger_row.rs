//! A trigger on a spell copy (CR 707.10, 603.2) is keyed to the `CopyStack`
//! kind and a cast trigger to `CastCommitted`: a program with only a cast row
//! never hears a copy, and the copy row never hears a cast.

gx_alloc::install!();

use gx_prog::spell::{On, Spell, Trigger, seat};
use gx_state::event::EventKind;
use gx_view::trig_index::program_entry;

fn kind(on: On) -> u8 {
    let t = Trigger {
        on,
        seat: seat::YOU,
        this: 0,
        filter: gx_prog::filter::Filter::ANY,
        effect: Spell::EMPTY,
    };
    program_entry(&t, 1).0.kind
}

#[test]
fn the_copy_row_hears_copy_stack_and_the_cast_row_hears_no_copy() {
    assert_eq!(kind(On::CopiesSpell), EventKind::CopyStack as u8);
    assert_eq!(kind(On::Cast), EventKind::CastCommitted as u8);
}
