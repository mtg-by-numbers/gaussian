//! Tests of what a question answers that leaves something out ([`super::super::Partial`]).

use gx_state::event::mana;

use super::super::{Asked, Change};
use crate::judge::{Answer, Use, Why, Yield};

/// 1 life; "{T}: Add one mana. You gain 2 life." and "{T}, Pay 2 life: Add one mana."
fn two(generic: u8) -> Asked {
    let mut a = Asked::new();
    (a.q.life, a.held) = (1, 1);
    let mana = mana::word(mana::key(0, 4, mana::GENERIC), 1);
    for (gives, life) in [(2, 0), (0, 2)] {
        let u = Use {
            obj: a.obj(7 + life).unwrap(),
            tap: true,
            most: 1,
            gives,
            life,
            add: Yield {
                words: [mana, 0],
                ..Yield::default()
            },
            ..Use::default()
        };
        a.add_use(u).unwrap();
    }
    a.set_total([0, 0, 0, 0, 0, 0, 0, generic], 0);
    a
}

/// What pays in such a question may not pay in the game (CR 601.2h); what does not, does not.
#[test]
fn a_question_that_leaves_something_out_never_says_yes_and_its_no_stands() {
    let said = [
        (1, Answer::Yes, Answer::Unknown(Why::Partial)),
        (2, Answer::Unknown(Why::Gain), Answer::Unknown(Why::Partial)),
        (3, Answer::No, Answer::No),
    ];
    for (generic, whole, partial) in said {
        let (a, none) = (two(generic), Change::default());
        assert_eq!(a.says(&none), whole, "{generic}");
        assert_eq!(a.partial().says(&none), partial, "{generic}");
    }
}
