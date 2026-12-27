//! The program's watched filters (#4400, CR 603.4, 608.2h, 700.4): two cards
//! that watch the same filter share one tally id after linking
//! (`gx_bench::real::watches`), two routines whose local id 0 names different
//! filters keep their own, a trigger row's condition and a routine's loop caps
//! move with it, an id the routine's list lacks and more than the most watches fail
//! the build. Hand-built rows, no card data.

gx_alloc::install!();

use gx_bench::real::watches::link;
use gx_compile::layout::{Row, TriggerRow};
use gx_compile::routine::assemble_text;
use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::tally::{self, Watch, edge};
use gx_prog::spell::{self};

fn watch(edge: u8, subtype: u32) -> Watch {
    let mut filter = Filter::ANY;
    filter.clauses[0].want = u128::from(subtype);
    Watch { edge, filter }
}

fn ops(local: u16) -> Vec<Op> {
    assemble_text(&format!("GET_TALLY r0, ctx.controller, #{local}\nRET")).expect("assembles")
}

/// The tally id of the one `GET_TALLY` of `ops`.
fn read(ops: &[Op]) -> u16 {
    let ins = ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .find(|i| i.op == Opcode::GetTally)
        .expect("a tally read");
    let Some(Arg::Imm(id)) = ins.args.get(2).copied() else {
        panic!("immediate operand")
    };
    id
}

fn row(k: usize, w: Watch) -> Row {
    Row {
        ops: ops(tally::watch_local(k)),
        watches: vec![w],
        ..Row::default()
    }
}

#[test]
fn two_cards_with_the_same_watch_share_an_id() {
    let (a, b) = (watch(edge::DIED, 7), watch(edge::ENTERED, 7));
    let mut rows = vec![row(0, a), row(0, b)];
    let mut backs = vec![row(0, a)];
    let t = link(&mut rows, &mut backs).expect("links");
    assert_eq!(t.all(), &[a, b], "the repeated watch is one entry");
    let want = [tally::WATCH_FROM, tally::WATCH_FROM + 1, tally::WATCH_FROM];
    let got = [read(&rows[0].ops), read(&rows[1].ops), read(&backs[0].ops)];
    assert_eq!(got, want, "equal watches share an id across rows and back faces");
    assert!(rows[0].watches.is_empty());
}

#[test]
fn a_trigger_row_and_its_caps_move_with_the_id() {
    let (a, b) = (watch(edge::DIED, 7), watch(edge::DIED, 9));
    let mut first = row(0, a);
    let local = tally::watch_local(0);
    let mut tr = TriggerRow {
        ops: ops(local),
        watches: vec![b],
        cond: spell::turn_history(local, gx_prog::filter::cmp::GE, 1),
        ..TriggerRow::default()
    };
    tr.tally.row(&tr.cond);
    first.triggers.push(tr);
    let mut rows = vec![row(0, a), first];
    link(&mut rows, &mut []).expect("links");
    let tr = &rows[1].triggers[0];
    let id = tally::WATCH_FROM + 1;
    assert_eq!(read(&tr.ops), id);
    assert_eq!(tr.cond.tally_id(), Some(id), "the row names the program's id");
    assert_eq!(tr.tally.of(usize::from(id)), 2, "the cap moved with it");
    assert_eq!(tr.tally.of(usize::from(tally::WATCH_FROM)), 0);
}

#[test]
fn an_id_missing_from_its_list_fails_the_build() {
    let mut r = row(0, watch(edge::DIED, 1));
    r.ops = ops(tally::watch_local(1));
    assert!(link(&mut [r], &mut []).is_err());
}

#[test]
fn more_than_the_most_watches_fail_the_build_with_a_clear_text() {
    let ok: Vec<Row> = (0..tally::MAX_WATCHES as u32)
        .map(|s| row(0, watch(edge::DIED, s)))
        .collect();
    assert_eq!(link(&mut ok.clone(), &mut []).expect("the most fit").all().len(), tally::MAX_WATCHES);
    let mut over = ok;
    over.push(row(0, watch(edge::DIED, 99)));
    let err = link(&mut over, &mut []).err().expect("one more does not");
    let want = format!("more than {} distinct watched filters", tally::MAX_WATCHES);
    assert!(err.contains(&want), "{err}");
}

/// An attacker's mark has twelve flags for the watches whose answer may change between two attacks
/// of a turn (CR 508.1a): a thirteenth is refused by name, and the same filters of another edge fit.
#[test]
fn a_thirteenth_changing_attack_watch_fails_the_build_with_a_clear_text() {
    let most = tally::MAX_CHANGING_ATTACKS as u32;
    let rows = |edge: u8, n: u32| -> Vec<Row> {
        let asks = |s: u32| {
            let mut w = watch(edge, s);
            (w.filter.n, w.filter.clauses[0].mask) = (1, u128::MAX);
            row(0, w)
        };
        (0..n).map(asks).collect()
    };
    let fit = link(&mut rows(edge::ATTACKED, most), &mut []).expect("twelve fit");
    assert!(fit.all().iter().all(tally::changing_attack));
    let err = link(&mut rows(edge::ATTACKED, most + 1), &mut []).err().expect("one more does not");
    assert!(err.contains("more than 12 watched filters of attackers"), "{err}");
    link(&mut rows(edge::DIED, most + 1), &mut []).expect("another edge has no such cap");
}

/// #4402: a held permission's window names its watch (routine-local index plus
/// one) in the window's watch field; the link rewrites it to the program's and
/// leaves every other field of the window alone.
#[test]
fn an_impulse_window_moves_its_watch_field() {
    use gx_prog::spell::impulse_bits::window;
    let (a, b) = (watch(edge::ATTACKED, 7), watch(edge::ATTACKED, 9));
    let flags = window::UNTIL.put(3) | window::CAST_ONLY.put(1) | window::FACE_DOWN.put(1);
    let imp = |k: u16, watches: Vec<_>| {
        let text = format!(
            "IMPULSE_EXILE ctx.controller, #1, #{}\nRET",
            flags | window::WATCH.put(k + 1)
        );
        Row { ops: assemble_text(&text).expect("assembles"), watches, ..Row::default() }
    };
    let mut rows = vec![row(0, a), imp(0, vec![a, b]), imp(1, vec![a, b]), imp(0, vec![b, a])];
    link(&mut rows, &mut []).expect("links");
    let win = |r: &Row| {
        let ins = r.ops.iter().filter_map(|o| Instr::decode(*o).ok()).find(|i| i.op == Opcode::ImpulseExile);
        match ins.and_then(|i| i.args.get(2).copied()) {
            Some(Arg::Imm(w)) => w,
            other => panic!("window operand: {other:?}"),
        }
    };
    // Program order is a, b: watch 0 is a, watch 1 is b.
    assert_eq!(window::WATCH.get(win(&rows[1])), 1);
    assert_eq!(window::WATCH.get(win(&rows[2])), 2);
    assert_eq!(window::WATCH.get(win(&rows[3])), 2, "local watch 0 of this routine is b");
    for r in &rows[1..] {
        assert_eq!(win(r) & !window::WATCH.mask(), flags, "the other fields stay");
    }
}

/// An activation condition's leg (`tally::ACT_HISTORY`, CR 602.5b: "activate
/// only if you attacked with two or more creatures this turn") names its
/// ability's watch by the local id; the link gives it the program's id, keeps
/// its comparison and leaves the leg's constant alone. A leg naming a watch
/// its list lacks fails the build.
#[test]
fn an_activation_leg_moves_with_its_watch() {
    use gx_compile::layout::AbilityRow;
    let (a, b) = (watch(edge::DIED, 7), watch(edge::ATTACKED, 0));
    let leg = |local: u16| spell::Leg {
        kind: spell::leg::REQUIRES_CONTROL,
        n: tally::ACT_HISTORY | 2,
        filter: tally::history_filter(local, gx_prog::filter::cmp::GE),
    };
    let ab = |legs, watches| AbilityRow {
        legs,
        watches,
        ..AbilityRow::default()
    };
    let mut first = row(0, a);
    first.abilities.push(ab(vec![leg(tally::watch_local(0))], vec![b]));
    let mut rows = vec![first];
    link(&mut rows, &mut []).expect("links");
    let l = &rows[0].abilities[0].legs[0];
    let want = (tally::WATCH_FROM + 1, gx_prog::filter::cmp::GE);
    assert_eq!(tally::history_of(&l.filter), Some(want), "the program's id");
    assert_eq!(l.n, tally::ACT_HISTORY | 2);
    let mut lost = row(0, a);
    lost.abilities.push(ab(vec![leg(tally::watch_local(1))], vec![b]));
    assert!(link(&mut [lost], &mut []).is_err());
}
