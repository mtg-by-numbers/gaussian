//! Harness tests for the three optional / "unless" payment shapes (CR 118.12,
//! 118.12a, 608.2d, 107.3; #6017), writing D rows through `CanonSession`.

use gx_compile::routine::pay::{PAY_PAYER, PAY_PHASE, PAY_SCALE};
use gx_core::control::{DecisionKind, Outcome};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, kind, options_hash, pack};
use gx_oracle::trace::{Record, parse_line};
use gx_prog::filter::Filter;
use gx_prog::op::{choose_objs, d02_ir_program_filters::Op};
use gx_prog::spell::{Leg, leg};
use gx_state::event::{EmitStore, emit::mana};

use super::super::create_permanent;
use super::{DivBook, options_of, with_session};
use crate::canon_adapter::{CanonKind, SeatPolicy};

const PAY_ANY: u16 = 1 << 12;
type Row = (u8, u8, Vec<u64>, u16);

fn spell_book(text: &str) -> DivBook {
    let mut b = DivBook::build(0, true);
    b.free = true;
    b.ops = vec![Op::ZERO; 16];
    let n = gx_prog::op::assemble(text, &mut b.ops).expect("assemble");
    b.ops.truncate(n);
    b
}

fn run_pay_spell(book: &DivBook, seed: u64, red: [u8; 2], perm: bool) -> (Vec<Row>, [i32; 2]) {
    with_session(book, |sess, mut o| {
        sess.seed = seed;
        for (s, p) in sess.pols.iter_mut().enumerate() {
            *p = SeatPolicy::new(CanonKind::Random, seed, s as u8);
        }
        let r = EmitStore::regions(sess.g);
        let sl = gx_state::zone::segment(r.order, r.zones, r.index, gx_state::zone::hand(0))[0];
        (r.slots[usize::from(sl)].card, r.slots[usize::from(sl)].face) = (4, 0);
        if perm {
            create_permanent(sess, 1, 1, 300);
            sess.refs.sync_created(sess.g);
        }
        let (mut buf, mut cast) = ([0u32; 1024], false);
        while let Outcome::Decision(d) = o {
            if d.kind != DecisionKind::Priority {
                o = sess.handle_decision(d).expect("decision");
                assert!(!sess.stopped, "stopped: {}", sess.out.trace);
                continue;
            }
            let r = EmitStore::regions(sess.g);
            if cast
                && gx_state::zone::segment(r.order, r.zones, r.index, gx_state::zone::stack(r.n))
                    .is_empty()
            {
                break;
            }
            let main1 = !cast && (d.seat, r.header.seat_fields[2], r.turn_plan.cursor) == (0, 0, 3);
            if main1 {
                for (s, &amt) in red.iter().enumerate().filter(|&(_, &a)| a > 0) {
                    let w = mana::word(mana::key(0, 3, mana::GENERIC), amt);
                    EmitStore::regions(sess.g).seats[s].mana_pool[0..4]
                        .copy_from_slice(&w.to_le_bytes());
                }
            }
            let n = sess.list_codes(&d, &mut buf);
            let idx = if main1 {
                cast = true;
                buf[..n]
                    .iter()
                    .position(|&c| matches!(decode(c), Action::Cast { slot, .. } if slot == sl))
                    .expect("cast")
            } else {
                buf[..n]
                    .iter()
                    .position(|&c| decode(c) == Action::Pass)
                    .unwrap_or(0)
            };
            o = sess.apply_native(&d, idx as u16).expect("step");
        }
        let trace = sess.out.trace.clone();
        let rows = trace
            .lines()
            .filter_map(|l| match parse_line(l) {
                Ok(Record::Decision(r)) if r.kind != kind::PRIORITY && r.purpose == 0 => {
                    Some((r.seat, r.kind, options_of(&trace, r.k), r.chosen))
                }
                _ => None,
            })
            .collect();
        let r = EmitStore::regions(sess.g);
        (rows, [r.seats[0].life, r.seats[1].life])
    })
}

/// Shape (a), CR 118.12, 701.21a: fixed-object "unless" sacrifice poses `UNLESS`
/// (`PAY`/`DECLINE`, `cc76df80533aa7ec`); `PAY_MAY` poses `CHOOSE` `YES`/`NO`.
#[test]
fn fixed_object_unless_and_may_sacrifice_shapes() {
    let mut b = spell_book(
        "LOAD r1, #1\nADD r2, r1, k0\nCHOOSE_OBJS r3, #1, r2\n\
         MOVE_SET s0, #3, #2\nCOUNT_SET r0, s0, #0\nJUMP_IF r0, #7\nLOSE_LIFE r1, #2\nRET",
    );
    b.consts = vec![choose_objs::pack(0, 1, choose_objs::PAY_UNLESS)];
    let mut fw = vec![0u32; Filter::ANY.words()];
    Filter::ANY.encode(&mut fw);
    b.consts.extend(fw);
    let mut seen = [false; 2];
    for seed in 1..20 {
        let (rows, life) = run_pay_spell(&b, seed, [0, 0], true);
        assert_eq!((rows.len(), rows[0].0, rows[0].1), (1, 1, kind::UNLESS));
        assert_eq!(options_hash(&rows[0].2), 0xcc76_df80_533a_a7ec);
        assert_eq!(life[1], if rows[0].3 == 0 { 40 } else { 38 });
        seen[usize::from(rows[0].3)] = true;
    }
    assert_eq!(seen, [true, true]);
    b.consts[0] = choose_objs::pack(0, 1, choose_objs::PAY_MAY);
    let (rows, _) = run_pay_spell(&b, 1, [0, 0], true);
    assert_eq!((rows.len(), rows[0].0, rows[0].1), (1, 1, kind::CHOOSE));
    assert_eq!(options_hash(&rows[0].2), 0x65aa_243c_8024_86f2);
}

/// Shape (b), CR 107.3f, 608.2d: "you may pay {X}. If you do" poses `CHOOSE`
/// `YES`/`NO` (`65aa243c802486f2`), then `CHOOSE` `NUMBER` `0..=max`.
#[test]
fn optional_pay_x_poses_yes_no_then_number() {
    let (ask, pay) = (
        PAY_SCALE | PAY_ANY | (1 << 8),
        PAY_PHASE | PAY_SCALE | (1 << 8),
    );
    let mut b = spell_book(&format!(
        "PAY_COST r0, #{ask}, #0\nLE r0, #1, r1\nPAY_COST r0, #{pay}, #0\n\
         SUB r2, r1, r0\nJUMP_IF_NOT r0, #6\nGAIN_LIFE ctx.controller, r2\nRET"
    ));
    b.legs = vec![Leg {
        kind: leg::X_MANA,
        n: 1,
        filter: Filter::ANY,
    }];
    let (mut saw_no, mut saw_yes) = (false, false);
    for seed in 1..40 {
        let (rows, life) = run_pay_spell(&b, seed, [3, 0], false);
        assert_eq!(
            (rows[0].0, rows[0].1, options_hash(&rows[0].2)),
            (0, kind::CHOOSE, 0x65aa_243c_8024_86f2)
        );
        if rows[0].3 == 1 {
            assert_eq!((rows.len(), life[0]), (1, 40));
            saw_no = true;
        } else {
            let want: Vec<u64> = (0..=3).map(|v| pack(act::NUMBER, 0, 0, v, 0)).collect();
            assert_eq!(
                (rows.len(), rows[1].1, &rows[1].2, life[0]),
                (2, kind::CHOOSE, &want, 40 + i32::from(rows[1].3))
            );
            saw_yes = true;
        }
    }
    assert!(saw_no && saw_yes);
}

/// Shape (c), CR 608.2d, 118.12: a resolving spell's single "[that player] may
/// pay [mana]. If the player does" poses `YES`/`NO`; two-way `OneOf` stays `MODE`.
#[test]
fn spell_single_pay_by_another_is_yes_no_and_two_way_stays_modes() {
    let (ask, pay) = (PAY_PAYER | (1 << 8), PAY_PHASE | PAY_PAYER | (1 << 8));
    let mut b = spell_book(&format!(
        "LOAD r1, #1\nPAY_COST r0, #{ask}, #0\nPAY_COST r0, #{pay}, #0\n\
         JUMP_IF_NOT r0, #5\nGAIN_LIFE r1, #3\nRET"
    ));
    b.cost_pips[3] = 2;
    let mut seen = [false; 2];
    for seed in 1..20 {
        let (rows, life) = run_pay_spell(&b, seed, [0, 2], false);
        assert_eq!((rows.len(), rows[0].0, rows[0].1), (1, 1, kind::CHOOSE));
        assert_eq!(options_hash(&rows[0].2), 0x65aa_243c_8024_86f2);
        assert_eq!(life[1], if rows[0].3 == 0 { 43 } else { 40 });
        seen[usize::from(rows[0].3)] = true;
    }
    assert_eq!(seen, [true, true]);
    let mut two = spell_book(
        "PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nJUMP_IF r0, #5\nPAY_COST r0, #1, #0\nPAY_COST r0, #17, #0\nRET",
    );
    two.two_ways = true;
    let (rows, _) = run_pay_spell(&two, 1, [0, 0], false);
    assert_eq!(
        (rows[0].0, rows[0].1, options_hash(&rows[0].2)),
        (0, kind::CHOOSE, 0x3b83_7bf5_1a6d_8bda)
    );
}
