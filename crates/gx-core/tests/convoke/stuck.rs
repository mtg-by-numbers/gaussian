//! The payment window's stuck answer in the cast frame's reserve byte (CR 601.2g, 601.2h, 734.1).

use super::*;

/// The window's stuck answer is computed once, when the window opens (bit 7
/// of the cast frame's reserve byte), and listing and the ABANDON answer read
/// it: the fast path is taken (listing writes nothing and still lists
/// ABANDON), and the slow path runs again when the window's input changes (the
/// bit is clear while the total is payable and set once it is not).
#[test]
fn the_window_keeps_its_stuck_answer_in_the_reserve_byte() {
    use gx_state::store::d05_cast_resolve::CastFrame;
    let at = core::mem::offset_of!(CastFrame, reserve);
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hymn = w.add_card(0, zone::hand(0), HYMN); // {2}{W} convoke
    let pale = w.add_card(0, bf, W_TWICE);
    w.g.slots[usize::from(pale)].status &= !status::SICK;
    w.add_card(0, bf, MOSS);
    let other = w.add_card(0, bf, PALE);

    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(hymn, 0, 0)));
    let abandon = code(class::DONE, cast::ABANDON);
    let byte = |w: &mut World, d: Decision| {
        w.with_cx(|cx| {
            let f = cx.frame(d.frame).unwrap();
            cx.read(f.at as usize + at, 1)
        })
    };

    let win1 = w.step_dec();
    assert_eq!(byte(&mut w, win1) & 0x80, 0, "payable: not stuck");
    assert!(!w.list(win1).contains(&abandon));
    let l1 = w.step_with(win1, CV_OPEN);
    // No listed answer loses the payment, so what pays the rest is tapped by hand.
    let l2 = w.step_with(l1, pick(other));
    w.tap_by_hand(pale);
    let win2 = w.step_with(l2, code(class::DONE, 0));
    assert_eq!(byte(&mut w, win2) & 0x80, 0x80, "the window opened stuck");
    let before = byte(&mut w, win2);
    assert!(w.list(win2).contains(&abandon));
    assert!(w.list(win2).contains(&abandon), "listing again");
    assert_eq!(byte(&mut w, win2), before, "listing writes nothing");
    w.apply_code(win2, abandon);
    assert_eq!(w.step_dec().kind, DecisionKind::Priority);
}
