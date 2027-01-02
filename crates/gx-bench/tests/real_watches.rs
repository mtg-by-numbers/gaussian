//! The program's watched filters (#4400, CR 603.4, 608.2h, 700.4): two cards
//! that watch the same filter share one tally id after linking
//! (`gx_bench::real::watches`), two routines whose local id 0 names different
//! filters keep their own, a trigger row's condition and a routine's loop caps
//! move with it, an id the routine's list lacks and more than the most watches fail
//! the build. Hand-built rows, no card data.

gx_alloc::install!();

use gx_bench::real::watches::link;
use gx_compile::layout::{AbilityRow, Row, TriggerRow};
use gx_compile::routine::assemble_text;
use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::tally::{self, Watch, edge};
use gx_prog::spell::{self};

fn watch(edge: u8, subtype: u32) -> Watch {
    let mut filter = Filter::ANY;
    filter.clauses[0].want = u128::from(subtype);
    Watch { edge, filter, batches: false, span: 0 }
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

/// CR 500.1: a watch of earlier turns links to a kept row over the count of one turn, a fixed tally
/// or a watch, which two cards share; the count is then compared, and a fifth row is refused.
#[test]
fn a_watch_of_earlier_turns_links_to_a_kept_row() {
    use gx_prog::spell::tally::{KEPT_FROM, Kept, MAX_KEPT, span};
    let over = |edge: u8, subtype: u32, span: u8| Watch {
        span,
        ..watch(edge, subtype)
    };
    let life = over(edge::tally(1), 0, span::LAST_TURN);
    let died = over(edge::DIED, 7, span::SINCE_OWN_TURN);
    let mut rows = vec![
        row(0, life),
        row(0, died),
        row(0, life),
        row(0, watch(edge::DIED, 7)),
    ];
    let t = link(&mut rows, &mut []).expect("links");
    let kept = |span, of| Kept { span, of };
    let want = [
        kept(span::LAST_TURN, 1),
        kept(span::SINCE_OWN_TURN, tally::WATCH_FROM),
    ];
    assert_eq!(t.kept(), &want);
    assert_eq!(t.all(), &[watch(edge::DIED, 7)], "one count of the turn");
    let got: Vec<u16> = rows.iter().map(|r| read(&r.ops)).collect();
    assert_eq!(
        got,
        [KEPT_FROM, KEPT_FROM + 1, KEPT_FROM, tally::WATCH_FROM]
    );
    let each = |n: usize| -> Vec<Row> {
        (0..n as u16)
            .map(|id| row(0, over(edge::tally(id), 0, span::LAST_TURN)))
            .collect()
    };
    link(&mut each(MAX_KEPT), &mut []).expect("the most fit");
    let err = link(&mut each(MAX_KEPT + 1), &mut []).err();
    let err = err.expect("one more does not");
    assert!(err.contains("more than 4 different things kept"), "{err}");
}

/// What a row holds after the turns of a round (CR 500.1): the last turn's count, whoever took it,
/// and whether it happened since the seat's own turn.
#[test]
fn a_kept_row_follows_the_turns() {
    use gx_prog::spell::tally::{Kept, span};
    let run = |span, turns: &[(u16, bool)]| -> Vec<u16> {
        let mut held = 0;
        let next = |&(now, own): &(u16, bool)| {
            held = Kept { span, of: 0 }.next(held, now, own);
            held
        };
        turns.iter().map(next).collect()
    };
    let turns = [
        (3, true),
        (2, false),
        (0, false),
        (0, false),
        (0, true),
        (0, false),
    ];
    assert_eq!(run(span::LAST_TURN, &turns), [3, 2, 0, 0, 0, 0]);
    assert_eq!(run(span::SINCE_OWN_TURN, &turns), [0, 1, 1, 1, 0, 0]);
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

/// The mark of a permanent has thirteen flags for the watches of another's entry: a fourteenth is
/// refused by name, and the same filters of another edge fit.
#[test]
fn a_fourteenth_watch_of_anothers_entry_fails_the_build_with_a_clear_text() {
    let most = tally::MAX_ANOTHER as u32;
    let rows = |edge: u8, n: u32| -> Vec<Row> { (0..n).map(|s| row(0, watch(edge, s))).collect() };
    link(&mut rows(edge::ANOTHER_ENTERED, most), &mut []).expect("thirteen fit");
    let over = link(&mut rows(edge::ANOTHER_ENTERED, most + 1), &mut []);
    let err = over.err().expect("one more does not");
    assert!(err.contains("more than 13 watched filters of another"), "{err}");
    link(&mut rows(edge::ENTERED, most + 1), &mut []).expect("another edge has no such cap");
}

/// A permanent has four marks for the damage it was dealt this turn: a fifth sum in one game is refused
/// by name, two cards that ask for the same one share it, and the same filters of another edge fit.
#[test]
fn a_fifth_sum_of_a_permanents_damage_fails_the_build_with_a_clear_text() {
    let most = tally::MAX_SUMS as u32;
    let rows = |edge: u8, n: u32| -> Vec<Row> { (0..n).map(|s| row(0, watch(edge, s))).collect() };
    let mut twice = rows(edge::DEALT_TO, most);
    twice.extend(rows(edge::DEALT_TO, most));
    let fit = link(&mut twice, &mut []).expect("four fit");
    let marks: Vec<_> = (0..4).map(|k| tally::sum_of(fit.all(), tally::WATCH_FROM + k)).collect();
    assert_eq!(marks, [Some(0), Some(1), Some(2), Some(3)]);
    let err = link(&mut rows(edge::DEALT_TO, most + 1), &mut []).err().expect("one more does not");
    assert!(err.contains("more than 4 sums of the damage dealt to or by one object"), "{err}");
    link(&mut rows(edge::DIED, most + 1), &mut []).expect("another edge has no such cap");
    // The sums kept on the sources take the same marks.
    let mut mixed = rows(edge::DEALT_TO, 2);
    mixed.extend(rows(edge::DEALT_BY, 1));
    mixed.extend(rows(edge::COMBAT_DEALT_BY, 1));
    let fit = link(&mut mixed.clone(), &mut []).expect("four fit");
    assert_eq!(tally::sum_of(fit.all(), tally::WATCH_FROM + 3), Some(3));
    mixed.extend(rows(edge::DEALT_BY, 2));
    let err = link(&mut mixed, &mut []).err().expect("a fifth does not");
    assert!(err.contains("more than 4 sums of the damage dealt to or by one object"), "{err}");
}

/// #4402: the condition of a permission a routine gives names its watch (routine-local); the link
/// rewrites it to the program's, in a spell, an ability and a trigger alike.
#[test]
fn a_permissions_condition_moves_its_watch() {
    use gx_prog::side::Permit;
    use gx_prog::spell::{tally::{WATCH_FROM, watch_local}, turn_history};
    let (a, b) = (watch(edge::ATTACKED, 7), watch(edge::ATTACKED, 9));
    let permits = |k| {
        let cond = turn_history(watch_local(k), gx_prog::filter::cmp::GE, 1);
        vec![Permit::PLAIN, Permit { cond, ..Permit::PLAIN }]
    };
    let spell = Row { permits: permits(1), watches: vec![a, b], ..Row::default() };
    let ability = AbilityRow { permits: permits(1), watches: vec![b, a], ..AbilityRow::default() };
    let trigger = TriggerRow { permits: permits(0), watches: vec![b], ..TriggerRow::default() };
    let mixed = Row { abilities: vec![ability], triggers: vec![trigger], ..Row::default() };
    let mut rows = vec![row(0, a), spell, mixed];
    link(&mut rows, &mut []).expect("links");
    // Program order is a, b.
    let ids = [&rows[1].permits, &rows[2].abilities[0].permits, &rows[2].triggers[0].permits]
        .map(|p| (p[0].cond.tally_id(), p[1].cond.tally_id()));
    let (a, b) = (Some(WATCH_FROM), Some(WATCH_FROM + 1));
    assert_eq!(ids, [(None, b), (None, a), (None, b)]);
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
