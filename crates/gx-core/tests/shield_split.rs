//! Contested finite prevention shield amount split (CR 615.7; 07 "Shields",
//! "Replace frame step"; issue #569):
//! - A contested finite (non-"next time", non-`SHIELD_ALL`) shield with
//!   `max_a = min(left, row_amount)` in `1..=255` lists `DECLINE | i` only when
//!   later applicable rows can absorb `left`, followed by `i | a << 16` for
//!   `a in max(1, left - later_total)..=max_a`, in strictly ascending order.
//! - Out-of-range amounts (`0`, `> m`), decline with amount bits, and any
//!   non-zero amount on a non-contested, `ONCE`, or `> 255` candidate are
//!   rejected with nothing written.
//! - A `ONCE` shield lists only plain apply and decline (no amount codes).
//! - A shield with `m > 255` offers no amount codes and applies greedily.

gx_alloc::install!();

use gx_core::act::{self, ActError, Acted, Proposal, observe::NoObserve};
use gx_core::control::replace as rframe;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, FrameKind, StoreRng, kind::Topic};
use gx_core::exec;
use gx_core::legal::{self, class, code};
use gx_core::replace::{Chosen, DECLINE, ReplError};
use gx_state::event::emit::shield_flag;
use gx_state::event::{EmitDerived, Event, EventKind as K, emit, facet};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

struct Log {
    rows: [Event; 64],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(r) = self.rows.get_mut(self.n) {
            *r = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

impl Log {
    fn of(&self, k: K) -> impl Iterator<Item = &Event> {
        self.rows[..self.n.min(64)]
            .iter()
            .filter(move |e| e.event_kind() == Some(k))
    }
}

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Log,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        let mut t = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Log {
                rows: [Event::ZERO; 64],
                n: 0,
            },
            next: 0,
        };
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &NoProgram, &mut *t.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut t.g, &mut t.d, &mut log, &mut env);
        cx.push(FrameKind::Melee, 0, &[]).unwrap();
        t
    }

    fn bf(&mut self, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(7u32 | (owner as u32) << 24);
        let r = emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn shield(&mut self, row: usize, recipient: u32, remaining: u16, flags: u8) {
        self.g.shields[row] = Shield {
            recipient,
            source: 0,
            remaining,
            flags,
            ..Shield::ZERO
        };
        self.g.shields_free[row / 32] &= !(1 << (row % 32));
        let mut dr = EmitDerived::regions(&mut *self.d);
        dr.bump(facet::SHIELDS);
    }

    fn act(&mut self, rows: &[Event]) -> Acted {
        let p = Proposal {
            events: rows,
            own: &[],
            payload: &[],
        };
        let armed = gx_alloc::check::arm();
        let r = act::act_observed::<Full, dyn FullLog, St, _>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut PullCx::new(&NoProgram, &mut *self.x),
            p,
            &mut NoObserve,
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r.unwrap()
    }

    fn legal_list(&mut self) -> (Vec<u32>, u32) {
        let mut out = [0u32; 16];
        let (n, disorder) = {
            let (mut src, mut log) = (StoreRng, ());
            let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                &mut self.g,
                &mut self.d,
                &mut log,
                &mut env,
            );
            let f = cx.top().unwrap();
            assert_eq!(f.kind, FrameKind::Replace);
            let (count, disorder) = {
                let mut sink = legal::Sink::all(&mut out);
                let armed = gx_alloc::check::arm();
                legal::enumerate(&mut cx, f, DecisionKind::Choose, &mut sink);
                assert_eq!(armed.disarm(), 0, "enumerate allocated");
                (sink.count(), sink.disorder())
            };
            // `nth` must agree with `fill` for every listed entry.
            for k in 0..count {
                assert_eq!(
                    legal::nth(&mut cx, f, DecisionKind::Choose, k),
                    Some(out[k as usize]),
                    "nth({k}) disagrees with enumerate"
                );
            }
            assert_eq!(legal::nth(&mut cx, f, DecisionKind::Choose, count), None);
            (count as usize, disorder)
        };
        (out[..n].to_vec(), disorder)
    }

    fn resume_code(&mut self, action: u32) -> Result<(), gx_core::control::StepError> {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let f = cx.top().unwrap();
        let d = Decision {
            seat: 1,
            answerer: 1,
            kind: DecisionKind::Choose,
            topic: Topic::Replacement,
            frame: f.at,
            count: 4,
            tag: 0,
        };
        let armed = gx_alloc::check::arm();
        let r = rframe::resume(&mut cx, f, d, action);
        assert_eq!(armed.disarm(), 0, "resume allocated");
        r
    }

    fn answer_chosen(&mut self, chosen: Chosen) -> Result<Acted, ActError> {
        let armed = gx_alloc::check::arm();
        let r = rframe::answer_chosen::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
            chosen,
        );
        assert_eq!(armed.disarm(), 0, "answer_chosen allocated");
        r
    }

    fn shield_free(&self, row: usize) -> bool {
        self.g.shields_free[row / 32] & (1 << (row % 32)) != 0
    }
}

fn dmg_seat(src: ObjRef, seat: u32, n: u32) -> Event {
    exec::damage(src.to_u32(), seat, n, true)
}

/// A contested finite shield of 3 against two 5-damage sources lists
/// `DECLINE | i` then `i | 1<<16, i | 2<<16, i | 3<<16` in strictly ascending
/// canonical order (`disorder == 0`); choosing amount 2 splits the shield
/// 2 + 1 across the two sources, choosing 3 spends all 3 on the first, and
/// declining leaves all 3 for the second (CR 615.7).
#[test]
fn contested_finite_shield_lists_and_splits_by_chosen_amount() {
    // Split 2 and 1.
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 3, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 5), dmg_seat(b, 1, 5)]),
        Acted::Suspended { .. }
    ));
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0, "canonical order: {listed:x?}");
    assert_eq!(
        listed,
        vec![
            code(class::CHOOSE, u32::from(DECLINE)),
            code(class::CHOOSE, 1 << 16),
            code(class::CHOOSE, 2 << 16),
            code(class::CHOOSE, 3 << 16),
        ]
    );
    let acted = t
        .answer_chosen(Chosen {
            entry: 0,
            amount: 2,
        })
        .expect("amount 2 accepted");
    assert!(matches!(acted, Acted::Done { .. }), "{acted:?}");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(uses, vec![(a.to_u32(), 2), (b.to_u32(), 1)]);
    let dealt: Vec<(u32, u32)> = t.log.of(K::DamageDealt).map(|e| (e.a, e.c())).collect();
    assert_eq!(dealt, vec![(a.to_u32(), 3), (b.to_u32(), 4)]);
    assert_eq!(t.g.seats[1].life, 13);
    assert!(t.shield_free(0));

    // Full amount 3 on first source leaves second at full 5.
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 3, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 5), dmg_seat(b, 1, 5)]),
        Acted::Suspended { .. }
    ));
    t.answer_chosen(Chosen {
        entry: 0,
        amount: 3,
    })
    .expect("amount 3 accepted");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(uses, vec![(a.to_u32(), 3)]);
    let dealt: Vec<(u32, u32)> = t.log.of(K::DamageDealt).map(|e| (e.a, e.c())).collect();
    assert_eq!(dealt, vec![(a.to_u32(), 2), (b.to_u32(), 5)]);
    assert_eq!(t.g.seats[1].life, 13);

    // Decline on first source leaves all 3 for second source.
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 3, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 5), dmg_seat(b, 1, 5)]),
        Acted::Suspended { .. }
    ));
    t.answer_chosen(Chosen {
        entry: DECLINE,
        amount: 0,
    })
    .expect("decline accepted");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(uses, vec![(b.to_u32(), 3)]);
    let dealt: Vec<(u32, u32)> = t.log.of(K::DamageDealt).map(|e| (e.a, e.c())).collect();
    assert_eq!(dealt, vec![(a.to_u32(), 5), (b.to_u32(), 2)]);
    assert_eq!(t.g.seats[1].life, 13);
}

/// Out-of-range amounts (`4 > 3`), plain apply (`amount = 0` on a splittable
/// shield), decline with amount bits, and amount bits on a non-split entry
/// are all rejected with nothing written.
#[test]
fn invalid_shield_split_amounts_are_rejected() {
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 3, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 5), dmg_seat(b, 1, 5)]),
        Acted::Suspended { .. }
    ));
    let snap = *t.g;

    // Amount 4 exceeds m = 3.
    assert_eq!(
        t.answer_chosen(Chosen {
            entry: 0,
            amount: 4,
        }),
        Err(ActError::Replace(ReplError::NotCandidate(0)))
    );
    assert!(*t.g == snap, "amount 4 wrote to store");

    // Plain apply (amount 0) is rejected while split amounts are offered.
    assert_eq!(
        t.answer_chosen(Chosen {
            entry: 0,
            amount: 0,
        }),
        Err(ActError::Replace(ReplError::NotCandidate(0)))
    );
    assert!(*t.g == snap, "amount 0 wrote to store");

    // Decline with non-zero amount bits is rejected.
    assert_eq!(
        t.answer_chosen(Chosen {
            entry: DECLINE,
            amount: 1,
        }),
        Err(ActError::Replace(ReplError::NotCandidate(DECLINE)))
    );
    assert!(*t.g == snap, "decline with amount wrote to store");

    // Same rejections through `resume`.
    for bad in [
        code(class::CHOOSE, 4 << 16),
        code(class::CHOOSE, 0),
        code(class::CHOOSE, u32::from(DECLINE) | (1 << 16)),
    ] {
        assert!(t.resume_code(bad).is_err(), "resume accepted {bad:#x}");
        assert!(*t.g == snap, "resume wrote on {bad:#x}");
    }
}

/// A "next time" (`ONCE`) shield lists only plain apply and decline (never
/// amount codes) and rejects any non-zero amount bits (CR 615.7, 615.8).
#[test]
fn once_shield_lists_only_apply_and_decline() {
    for remaining in [3u16, 0xFFFF] {
        let mut t = Game::new();
        let (a, b) = (t.bf(0), t.bf(0));
        t.shield(0, 1, remaining, shield_flag::ONCE);
        assert!(matches!(
            t.act(&[dmg_seat(a, 1, 5), dmg_seat(b, 1, 5)]),
            Acted::Suspended { .. }
        ));
        let (listed, disorder) = t.legal_list();
        assert_eq!(disorder, 0);
        assert_eq!(
            listed,
            vec![
                code(class::CHOOSE, 0),
                code(class::CHOOSE, u32::from(DECLINE)),
            ]
        );
        let snap = *t.g;
        assert!(t.resume_code(code(class::CHOOSE, 1 << 16)).is_err());
        assert!(*t.g == snap);
    }
}

/// Counted 8-bit limit: a finite shield of 300 against rows of 300 has
/// `m = 300 > 255`, so no amount codes are listed and apply falls back to
/// greedy prevention of the first row.
#[test]
fn shield_over_255_lists_no_amounts_and_applies_greedily() {
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 300, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 300), dmg_seat(b, 1, 300)]),
        Acted::Suspended { .. }
    ));
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![
            code(class::CHOOSE, 0),
            code(class::CHOOSE, u32::from(DECLINE)),
        ]
    );
    let snap = *t.g;
    assert!(t.resume_code(code(class::CHOOSE, 1 << 16)).is_err());
    assert!(*t.g == snap);
    // Greedy apply takes all 300 on the first row.
    t.answer_chosen(Chosen {
        entry: 0,
        amount: 0,
    })
    .expect("greedy apply accepted");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(uses, vec![(a.to_u32(), 300)]);
    let dealt: Vec<(u32, u32)> = t.log.of(K::DamageDealt).map(|e| (e.a, e.c())).collect();
    assert_eq!(dealt, vec![(b.to_u32(), 300)]);
}

/// A finite shield whose amount does not fit the 8-bit split and that cannot
/// be declined (`left` 500 against rows of 300 and 300: `min_floor` 200) has
/// one legal action, plain greedy apply, so it applies without posing a
/// decision (CR 615.7; #1629).
#[test]
fn forced_greedy_shield_applies_without_a_decision() {
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 500, 0);
    let acted = t.act(&[dmg_seat(a, 1, 300), dmg_seat(b, 1, 300)]);
    assert!(matches!(acted, Acted::Done { .. }), "{acted:?}");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(uses, vec![(a.to_u32(), 300), (b.to_u32(), 200)]);
}

/// Three sources (5, 5, 5) against a shield of 3: two consecutive choices
/// split 1 + 1 + 1, and a shield larger than the first row caps `m` at the
/// row's damage.
#[test]
fn three_sources_and_row_cap() {
    // Three sources: 1 + 1 + 1.
    let mut t = Game::new();
    let (a, b, c) = (t.bf(0), t.bf(0), t.bf(0));
    t.shield(0, 1, 3, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 5), dmg_seat(b, 1, 5), dmg_seat(c, 1, 5)]),
        Acted::Suspended { .. }
    ));
    assert!(matches!(
        t.answer_chosen(Chosen {
            entry: 0,
            amount: 1
        })
        .unwrap(),
        Acted::Suspended { .. }
    ));
    // Remaining is now 2: legal list offers decline, 1, 2.
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![
            code(class::CHOOSE, u32::from(DECLINE)),
            code(class::CHOOSE, 1 << 16),
            code(class::CHOOSE, 2 << 16),
        ]
    );
    assert!(matches!(
        t.answer_chosen(Chosen {
            entry: 0,
            amount: 1
        })
        .unwrap(),
        Acted::Done { .. }
    ));
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(
        uses,
        vec![(a.to_u32(), 1), (b.to_u32(), 1), (c.to_u32(), 1)]
    );

    // Shield of 3 against rows of 2 and 2: later_total = 2 < 3 so DECLINE is
    // forbidden and mandatory split bounds are 1..=2 (CR 615.7).
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 3, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 2), dmg_seat(b, 1, 2)]),
        Acted::Suspended { .. }
    ));
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![code(class::CHOOSE, 1 << 16), code(class::CHOOSE, 2 << 16)]
    );
    assert!(
        t.answer_chosen(Chosen {
            entry: DECLINE,
            amount: 0,
        })
        .is_err()
    );
    assert!(
        t.answer_chosen(Chosen {
            entry: 0,
            amount: 3
        })
        .is_err()
    );
}

/// Three sources whose total exceeds a finite shield contend even when every
/// pair fits in the shield (CR 615.7; #1374 item 1).
#[test]
fn three_sources_exceeding_shield_suspend_even_when_each_pair_fits() {
    // Shield of 4 against (A: 2, B: 2, C: 2): total 6 > 4, each pair 2 + 2 <= 4.
    let mut t = Game::new();
    let (a, b, c) = (t.bf(0), t.bf(0), t.bf(0));
    t.shield(0, 1, 4, 0);
    assert!(
        matches!(
            t.act(&[dmg_seat(a, 1, 2), dmg_seat(b, 1, 2), dmg_seat(c, 1, 2)]),
            Acted::Suspended { .. }
        ),
        "3 sources totaling 6 > 4 must suspend on row 0"
    );
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![
            code(class::CHOOSE, u32::from(DECLINE)),
            code(class::CHOOSE, 1 << 16),
            code(class::CHOOSE, 2 << 16),
        ]
    );
    let acted = t
        .answer_chosen(Chosen {
            entry: DECLINE,
            amount: 0,
        })
        .expect("decline accepted when later_total == left");
    assert!(matches!(acted, Acted::Done { .. }), "{acted:?}");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(uses, vec![(b.to_u32(), 2), (c.to_u32(), 2)]);
    let dealt: Vec<(u32, u32)> = t.log.of(K::DamageDealt).map(|e| (e.a, e.c())).collect();
    assert_eq!(dealt, vec![(a.to_u32(), 2)]);
    assert!(t.shield_free(0));

    // Shield of 5 against [A: 2, A: 2, B: 2]: total 6 > 5, each pair <= 5,
    // later_total = 4 < 5 so DECLINE is forbidden and splits are 1..=2.
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 5, 0);
    assert!(
        matches!(
            t.act(&[dmg_seat(a, 1, 2), dmg_seat(a, 1, 2), dmg_seat(b, 1, 2)]),
            Acted::Suspended { .. }
        ),
        "[A:2, A:2, B:2] totaling 6 > 5 must suspend on row 0"
    );
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![code(class::CHOOSE, 1 << 16), code(class::CHOOSE, 2 << 16)]
    );
    assert!(
        t.answer_chosen(Chosen {
            entry: DECLINE,
            amount: 0,
        })
        .is_err()
    );
    let acted = t
        .answer_chosen(Chosen {
            entry: 0,
            amount: 1,
        })
        .expect("amount 1 accepted");
    assert!(matches!(acted, Acted::Done { .. }), "{acted:?}");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(
        uses,
        vec![(a.to_u32(), 1), (a.to_u32(), 2), (b.to_u32(), 2)]
    );
    assert!(t.shield_free(0));
}

/// A mandatory finite prevention shield cannot be declined or under-spent
/// when later applicable damage cannot absorb the remaining shield (CR 615.7;
/// #1374 item 2).
#[test]
fn mandatory_finite_shield_enforces_min_floor_and_rejects_under_spend() {
    // Shield 3 vs (2, 2): later_total = 2 < 3, so DECLINE is forbidden; only 1..=2.
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 3, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 2), dmg_seat(b, 1, 2)]),
        Acted::Suspended { .. }
    ));
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![code(class::CHOOSE, 1 << 16), code(class::CHOOSE, 2 << 16)]
    );
    let snap = *t.g;
    assert_eq!(
        t.answer_chosen(Chosen {
            entry: DECLINE,
            amount: 0,
        }),
        Err(ActError::Replace(ReplError::NotCandidate(DECLINE)))
    );
    assert!(*t.g == snap, "decline wrote to store");

    // Shield 4 vs (3, 2): min_floor = 4 - 2 = 2, so only 2..=3 (no DECLINE, no 1).
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 4, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 3), dmg_seat(b, 1, 2)]),
        Acted::Suspended { .. }
    ));
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![code(class::CHOOSE, 2 << 16), code(class::CHOOSE, 3 << 16)]
    );
    let snap = *t.g;
    assert_eq!(
        t.answer_chosen(Chosen {
            entry: DECLINE,
            amount: 0,
        }),
        Err(ActError::Replace(ReplError::NotCandidate(DECLINE)))
    );
    assert_eq!(
        t.answer_chosen(Chosen {
            entry: 0,
            amount: 1,
        }),
        Err(ActError::Replace(ReplError::NotCandidate(0)))
    );
    assert!(*t.g == snap, "under-spend wrote to store");
    let acted = t
        .answer_chosen(Chosen {
            entry: 0,
            amount: 2,
        })
        .expect("amount 2 meets floor");
    assert!(matches!(acted, Acted::Done { .. }), "{acted:?}");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(uses, vec![(a.to_u32(), 2), (b.to_u32(), 2)]);
    assert!(t.shield_free(0));

    // Shield 2 vs (2, 2): later_total = 2 >= 2, so DECLINE is still offered alongside 1..=2.
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 2, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 2), dmg_seat(b, 1, 2)]),
        Acted::Suspended { .. }
    ));
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![
            code(class::CHOOSE, u32::from(DECLINE)),
            code(class::CHOOSE, 1 << 16),
            code(class::CHOOSE, 2 << 16),
        ]
    );

    // Greedy > 255 fallback: shield 300 vs (260, 200) cannot be declined
    // (later_total 200 < 300), so it applies at once with no decision (#1629).
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 300, 0);
    let acted = t.act(&[dmg_seat(a, 1, 260), dmg_seat(b, 1, 200)]);
    assert!(matches!(acted, Acted::Done { .. }), "{acted:?}");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(uses, vec![(a.to_u32(), 260), (b.to_u32(), 40)]);

    // Greedy > 255 fallback: shield 300 vs (260, 300) allows DECLINE (later_total 300 >= 300).
    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.shield(0, 1, 300, 0);
    assert!(matches!(
        t.act(&[dmg_seat(a, 1, 260), dmg_seat(b, 1, 300)]),
        Acted::Suspended { .. }
    ));
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![
            code(class::CHOOSE, 0),
            code(class::CHOOSE, u32::from(DECLINE)),
        ]
    );
    let acted = t
        .answer_chosen(Chosen {
            entry: DECLINE,
            amount: 0,
        })
        .expect("greedy decline accepted when later_total >= left");
    assert!(matches!(acted, Acted::Done { .. }), "{acted:?}");
    let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
    assert_eq!(uses, vec![(b.to_u32(), 300)]);
}

/// CR 614.9, 615.7, 615.12: unpreventable simultaneous damage still meets a
/// finite redirect shield, so the affected player chooses how to split it.
#[test]
fn finite_redirect_shield_splits_unpreventable_damage() {
    use gx_state::event::emit::DEALT_UNPREVENTABLE;
    use gx_view::repl_index::permanent;

    let mut t = Game::new();
    let (a, b) = (t.bf(0), t.bf(0));
    t.g.shields[0] = Shield {
        recipient: 1,
        source: 0,
        remaining: 2,
        rider: permanent::damage_to(permanent::DAMAGE_TO_CONTROLLER),
        bits_controller: 0,
        flags: 0,
        ..Shield::ZERO
    };
    t.g.shields_free[0] &= !1;
    EmitDerived::regions(&mut *t.d).bump(facet::SHIELDS);
    let d1 = dmg_seat(a, 1, 2).with_flags(DEALT_UNPREVENTABLE);
    let d2 = dmg_seat(b, 1, 2).with_flags(DEALT_UNPREVENTABLE);
    assert!(
        matches!(t.act(&[d1, d2]), Acted::Suspended { .. }),
        "finite redirect must offer a split choice even on unpreventable damage"
    );
    let (listed, disorder) = t.legal_list();
    assert_eq!(disorder, 0);
    assert_eq!(
        listed,
        vec![
            code(class::CHOOSE, u32::from(DECLINE)),
            code(class::CHOOSE, 1 << 16),
            code(class::CHOOSE, 2 << 16),
        ]
    );
}
