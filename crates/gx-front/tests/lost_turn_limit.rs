//! A once-each-turn permission whose "during your turn" the parse lost is
//! refused, not offered on every turn (CR 601.3; #6742). Real cards, cited by
//! Oracle id. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::lower;
use gx_front::ogram;

/// A free cast from the hand whose turn the parse lost.
const LOST: &str = "1a44261a-2b6a-45dc-91a4-b2eb219ba6fb";
/// A once-each-turn graveyard cast whose turn the parse keeps as a condition.
const KEPT: &str = "1b62e88f-d544-4c01-a5a2-1c185a3c9c1e";

#[test]
fn a_lost_turn_limit_refuses_the_card() {
    let Some(dir) = ogram::default_dir() else {
        println!("lost_turn_limit: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut seen = 0;
    rel.faces(|f, _| {
        if f.oracle_id == LOST {
            seen += 1;
            let rs = lower::judge(&schema, f).expect_err("the lost limit refuses");
            assert_eq!(rs, ["Status::lost-turn-limit"]);
        } else if f.oracle_id == KEPT {
            seen += 1;
            assert_eq!(f.status, "unique");
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 2, "both cards are in the release");
}
