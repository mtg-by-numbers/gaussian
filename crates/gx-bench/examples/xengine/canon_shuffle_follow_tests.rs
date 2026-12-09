//! The partner's order of a post-deal library shuffle, applied at gaussian's
//! chance check in place of its own draw (`--shuffles`, CR 701.24a;
//! `crate::canon_shuffle_follow`).

use gx_bench::transition::n4::St;
use gx_state::event::{EmitStore, Event, SourceFlag, emit};
use gx_state::journal::Full;

use super::CanonKind;
use super::arrange_tests::{library, with_session};
use crate::canon_chance::ChanceLog;
use crate::canon_shuffle_follow::{ShuffleScript, armed, install};

/// Seat 1's library by card, top first, before and after gaussian shuffles it
/// (an `Rng` row the fold draws itself) under a script that, with `follow`,
/// holds the partner's order for that shuffle (the library reversed); and the
/// session's trace.
fn shuffled(follow: bool) -> (Vec<u16>, Vec<u16>, String) {
    with_session(CanonKind::Fixed, 7, |sess, _o| {
        let seat = 1u8;
        let lib = library(sess, seat);
        let cards = |g: &mut St| -> Vec<u16> {
            let r = EmitStore::regions(g);
            lib.iter().map(|&s| r.slots[usize::from(s)].card).collect()
        };
        let before = cards(sess.g);
        let n = lib.len();
        let perm: Vec<String> = (0..n).rev().map(|i| i.to_string()).collect();
        let line = format!("R\t0\t{}\t{seat}\t{n}\t{}", sess.k, perm.join(","));
        install(follow.then(|| ShuffleScript::parse(&line).expect("script")));
        sess.out.chance.clear();
        sess.out.chance.follow = armed(0);
        let libs = sess.library_slots();
        sess.out.chance.set_baseline(libs);
        let ev = Event::shuffle(0, seat, 0, SourceFlag::Rng);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &ev, &[])
            .expect("shuffle");
        sess.check_chance();
        install(None);
        (before, cards(sess.g), sess.out.trace.clone())
    })
}

#[test]
fn a_supplied_order_replaces_the_own_draw_at_the_chance_point() {
    let (before, own, _) = shuffled(false);
    let (again, after, trace) = shuffled(true);
    assert_eq!(before, again, "the same deal");
    assert!(
        before.len() > 2 && own != before,
        "gaussian's own draw moved the cards"
    );
    let reversed: Vec<u16> = before.iter().rev().copied().collect();
    assert_eq!(
        after, reversed,
        "the partner's order, applied to the library as the shuffle found it"
    );
    // gaussian's own `R` record now gives the order the library ended in.
    let r = trace
        .lines()
        .find(|l| l.starts_with("R\t"))
        .expect("an R record");
    let n = before.len();
    let perm: Vec<String> = (0..n).rev().map(|i| i.to_string()).collect();
    assert!(
        r.starts_with(&format!("R\t0\t0\t1\t{n}\t{}", perm.join(","))),
        "{r}"
    );
    assert!(!trace.lines().any(|l| l.starts_with("X\t")), "{trace}");
}
