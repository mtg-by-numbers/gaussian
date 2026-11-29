//! After a rollback over a probe, the decision record is restored and
//! re-reading it gives a valid tag: the search loop needs no `step` to
//! re-pose it (04 "Rollback and the decision tag"; 03 "Undo marks", D6, D11).
//! The re-read decision equals the one `step` re-poses, except the tag the
//! rollback's `CONTROL` bump moved, and applying through it reaches the same
//! decision as applying on a world that never probed.

gx_alloc::install!();

use gx_bench::transition::n4::World;
use gx_core::control::{Decision, Outcome};
use gx_state::event::{Event, open_mark, rollback};
use gx_state::journal::Undo;

type St = gx_bench::transition::n4::St;

fn same_pose(a: &Decision, b: &Decision) -> bool {
    (a.seat, a.answerer, a.kind as u8, a.frame, a.count)
        == (b.seat, b.answerer, b.kind as u8, b.frame, b.count)
}

fn decision_of(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        _ => panic!("expected a decision"),
    }
}

#[test]
fn rollback_then_reread_is_a_valid_decision() {
    let (mut w, mut d) = World::at_cast().expect("at cast");
    let (mut fresh, d0) = World::at_cast().expect("at cast");
    let mut keeps = [Event::ZERO; 4];
    let armed = gx_alloc::check::arm();
    let probes = d.count.min(4);
    assert!(probes > 0, "the cast decision has actions");
    for i in 0..probes {
        let h = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
        w.apply::<Undo>(&d, i).expect("probe");
        rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[])
            .expect("rollback");
        let re = w
            .with::<Undo, _>(|cx| cx.decision())
            .expect("read")
            .expect("a decision after rollback");
        assert!(
            same_pose(&re, &d),
            "probe {i}: the restored record is the posed one"
        );
        assert_ne!(re.tag, d.tag, "probe {i}: rollback bumps CONTROL (D11)");
        assert!(
            w.apply::<Undo>(&d, i).is_err(),
            "probe {i}: the pre-mark tag is stale"
        );
        d = re;
    }
    // The stale applies changed nothing: answer through the last re-read.
    let a = decision_of(w.apply::<Undo>(&d, 0).expect("apply via the re-read tag"));
    let b = decision_of(
        fresh
            .apply::<Undo>(&d0, 0)
            .expect("apply on a world that never probed"),
    );
    assert!(
        same_pose(&a, &b),
        "re-read and fresh reach the same decision"
    );
    assert_eq!(
        armed.disarm(),
        0,
        "mark, probe, rollback and re-read allocate nothing (D2)"
    );
}
