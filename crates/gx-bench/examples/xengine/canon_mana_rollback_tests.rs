//! The rolled-back-answer guards of the canonical mana driver (D-XPAR1): an
//! unpayable window, a re-posed identical priority decision, and the greedy
//! payment's colour choice. The harnesses live in `canon_mana_tests.rs`.

use super::*;

/// How many `ExceptionClass::Unencodable` records in `trace` carry `detail`.
fn unencodable_records(trace: &str, detail: &str) -> usize {
    trace
        .lines()
        .filter(|line| {
            matches!(
                parse_line(line),
                Ok(Record::Exception(e))
                    if e.class == ExceptionClass::Unencodable && e.detail.starts_with(detail)
            )
        })
        .count()
}

/// Drives the mana windows the session is posed until it stops, the game ends,
/// or a priority decision arrives (the cast's payment is over by then); returns
/// how many decisions were answered.
fn drive_windows(sess: &mut CanonSession<'_, EdgeBook>, mut o: Outcome, cap: u32) -> u32 {
    let mut n = 0u32;
    while let Outcome::Decision(d) = o {
        if sess.stopped || n >= cap || d.kind == DecisionKind::Priority {
            break;
        }
        n += 1;
        o = sess.handle_decision(d).expect("decision");
    }
    n
}

/// Destroys the seat-0 permanents the harness created, so the mana window has
/// no source left to offer.
fn destroy_board(sess: &mut CanonSession<'_, EdgeBook>, board: &EdgeBoard) {
    for &slot in &board.slots {
        let inc = EmitStore::regions(sess.g).slots[usize::from(slot)].incarnation;
        let obj = gx_state::store::ObjRef {
            slot,
            incarnation: inc,
        };
        let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
        let b = cx.batch().expect("batch");
        let to = pack_dest(zone::graveyard(0), Pos::Bottom);
        let ev = Event::zone_move(b, obj.to_u32(), to, Cause::Destroy);
        cx.emit_with(&ev, &[]).expect("destroy");
    }
}

/// The window's stuck answer is taken when it opens (bit 7 of the cast frame's
/// reserve byte), and the board above was emptied behind the engine's back, with
/// no step: this sets the bit as opening the emptied window would.
fn reopen_stuck(sess: &mut CanonSession<'_, EdgeBook>) {
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
    let f = cx.top().expect("the cast frame");
    let at =
        f.at as usize + std::mem::offset_of!(gx_state::store::d05_cast_resolve::CastFrame, reserve);
    let b = cx.read(at, 1);
    cx.set(at, 1, b | 0x80).expect("set");
}

/// Poses `dec` the way the driver's priority handler does, so the session
/// records the answer a rolled-back cast is compared against, without applying
/// it (the caller applies the action it wants).
fn pose_priority(sess: &mut CanonSession<'_, EdgeBook>, dec: Decision) {
    let mut buf = [0u32; 1024];
    let n = sess.list_codes(&dec, &mut buf);
    sess.cands.clear();
    for (i, &c) in buf[..n].iter().enumerate() {
        if let Some(code) = sess.encode_priority_code(c).expect("priority code") {
            sess.cands.push(crate::canon_adapter::Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
    }
    sess.pose_canon(dec.answerer, gx_oracle::canon::kind::PRIORITY, 0)
        .expect("pose the priority decision");
}

/// Whether a spell or ability is on the stack.
fn stack_busy(sess: &mut CanonSession<'_, EdgeBook>) -> bool {
    let r = EmitStore::regions(sess.g);
    !zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
}

#[test]
fn unpayable_mana_window_stops_once_with_mana_plan_unpayable() {
    // A {G} spell whose locked total no offered source can reach: the window
    // lists `DONE` with the abandon operand, so the payment can only fail and
    // roll back (CR 601.2g, 601.2h, 732.1). The driver says so once and stops
    // rather than answering the same window until the decision cap.
    let (stopped, trace, answered, fallbacks) = with_edge_cast(
        CARD_G_BOLT,
        &[(300, CARD_GLADE), (301, CARD_GLADE)],
        false,
        true,
        |_, _, _| {},
        |sess, o, board| {
            destroy_board(sess, board);
            reopen_stuck(sess);
            let answered = drive_windows(sess, o, 200);
            let trace = std::mem::take(&mut sess.out.trace);
            let fallbacks = unencodable_records(&trace, "mana plan fallback");
            (sess.stopped, trace, answered, fallbacks)
        },
    );
    assert!(
        stopped,
        "a window nothing can pay must stop the game ({answered} decisions answered)"
    );
    assert_eq!(
        unencodable_records(&trace, "mana plan unpayable"),
        1,
        "expected exactly one unpayable record in:\n{trace}"
    );
    assert_eq!(
        fallbacks, 0,
        "an unpayable window is not a paying fallback:\n{trace}"
    );
}

/// The board and window of the test above, but the policy chose a colour in this payment before nothing
/// was left to pay with (CR 605.4a): the play is taken back (CR 734.1), the game goes on, and the
/// play is not offered again this turn (`canon.rs` grain rule 2). Without that choice the driver stops.
#[test]
fn a_play_lost_by_a_chosen_colour_is_given_up_for_the_turn() {
    use gx_oracle::canon::{act, kind, pack, unpack};
    let play = |chosen: bool| {
        with_edge_cast(
            CARD_G_BOLT,
            &[(300, CARD_GLADE), (301, CARD_GLADE)],
            false,
            true,
            |_, dec, _| assert_eq!(dec.kind, DecisionKind::Priority),
            |sess, o, board| {
                destroy_board(sess, board);
                reopen_stuck(sess);
                let r = EmitStore::regions(sess.g);
                let top = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))[0];
                let source = sess.refs.ref_of(sess.g, top).expect("the spell's ref");
                let cast = pack(act::CAST, source, 0, 0, 0);
                sess.gave.answered(0, kind::PRIORITY, cast);
                sess.gave.pays();
                if chosen {
                    sess.gave
                        .answered(0, kind::CHOOSE, pack(act::MODE, 0, 0, 3, 0));
                }
                // The board was emptied behind the engine's back: the window is asked anew.
                let Outcome::Decision(d) = o else {
                    panic!("no mana window");
                };
                let d = sess.pose_again(d);
                drive_windows(sess, Outcome::Decision(d), 200);
                let busy = stack_busy(sess);
                let native_idx = 0;
                sess.cands.clear();
                for code in [pack(act::PASS, 0, 0, 0, 0), cast] {
                    let native_code = 0;
                    sess.cands.push(crate::canon_adapter::Cand {
                        code,
                        native_idx,
                        native_code,
                    });
                }
                sess.drop_given_up(0);
                let left = sess.cands.iter().any(|c| unpack(c.code).act == act::CAST);
                (sess.stopped, busy, left)
            },
        )
    };
    assert_eq!(
        play(true),
        (false, false, false),
        "(stopped, still on the stack, offered again)"
    );
    assert_eq!(
        play(false),
        (true, true, true),
        "(stopped, still on the stack, offered again)"
    );
}

#[test]
fn reposed_cast_after_a_greedy_fallback_stops_once() {
    // 26 lands exceed the planner's 24-source cap (a counter on each: a source
    // with counters is like no other, so none is spare), so the window takes the
    // greedy fallback. A rolled-back cast (601.2h) leaves the state at its mark,
    // which poses the identical priority decision again; the driver must stop
    // instead of re-answering it until the decision cap.
    let board: Vec<(u32, u16)> = (0..26u32).map(|k| (300 + k, CARD_GLADE)).collect();
    let saved = std::cell::RefCell::new(Saved::default());
    let (stopped, trace, answered) = with_edge_cast(
        CARD_G_BOLT,
        &board,
        false,
        true,
        |sess, dec, board| {
            let slots = board.slots.iter();
            slots.for_each(|&slot| put_counters(sess, slot, 9, 1));
            let mut s = saved.borrow_mut();
            s.prio = Some(dec);
            s.state = Some((Box::new(*sess.g), Box::new(*sess.d), Box::new(*sess.x)));
            pose_priority(sess, dec);
        },
        |sess, o, _| {
            let (prio, (g, d, x)) = {
                let mut s = saved.borrow_mut();
                (
                    s.prio.take().expect("the priority decision"),
                    s.state.take().expect("state"),
                )
            };
            // The window takes the greedy fallback and taps once.
            let answered = drive_windows(sess, o, 1);
            assert_eq!(answered, 1, "expected the mana window to be answered");
            // The payment fails, so the engine rolls the cast back to its mark
            // (601.2a, 734.1) and poses the identical priority decision again.
            *sess.g = *g;
            *sess.d = *d;
            *sess.x = *x;
            let outcome = sess.handle_priority(prio).expect("the re-posed answer");
            let answered = drive_windows(sess, outcome, 200);
            (sess.stopped, std::mem::take(&mut sess.out.trace), answered)
        },
    );
    assert!(
        stopped,
        "a re-posed rolled-back cast must stop the game ({answered} decisions answered)"
    );
    assert_eq!(
        unencodable_records(&trace, "mana plan unpayable"),
        1,
        "expected exactly one unpayable record in:\n{trace}"
    );
}

/// The pre-cast state and priority decision a re-pose needs.
#[derive(Default)]
struct Saved {
    prio: Option<Decision>,
    state: Option<(Box<St>, Box<Dv>, Box<Scratch>)>,
}

#[test]
fn a_branched_source_pays_in_the_colour_it_adds_now() {
    // A {R}{G} spell with one {G} land and one land whose single ability
    // branches between a red and a green arm. The arms guarantee no one unit
    // (CR 605.3a), so the plan reads what the source adds on this board, off a
    // copy of the game, and pays without the greedy fallback.
    let (stopped, trace, cast, tapped, fallbacks) = with_edge_cast(
        CARD_RG_BOLT,
        &[(300, CARD_SPLIT), (301, CARD_GLADE)],
        false,
        true,
        |_, _, _| {},
        |sess, o, board| {
            drive_windows(sess, o, 200);
            let r = EmitStore::regions(sess.g);
            let tapped: Vec<bool> = board
                .slots
                .iter()
                .map(|&sl| r.slots[usize::from(sl)].status & status::TAPPED != 0)
                .collect();
            let trace = std::mem::take(&mut sess.out.trace);
            let fallbacks = unencodable_records(&trace, "mana plan fallback");
            (sess.stopped, trace, stack_busy(sess), tapped, fallbacks)
        },
    );
    assert!(!stopped, "the plan must pay, not stop:\n{trace}");
    assert!(
        cast,
        "expected the cast to commit and sit on the stack:\n{trace}"
    );
    assert_eq!(
        unencodable_records(&trace, "mana plan unpayable"),
        0,
        "a payable window is not unpayable:\n{trace}"
    );
    assert_eq!(
        fallbacks, 0,
        "the plan reads the arm the board takes:\n{trace}"
    );
    assert!(
        tapped[0] && tapped[1],
        "expected the split land and the {{G}} land tapped, got {tapped:?}"
    );
}
