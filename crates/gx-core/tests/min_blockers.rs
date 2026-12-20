//! Tests for `Kind::MinBlockers` (CR 509.1b, 702.111a): 0/1/2/3/4 blockers,
//! `MaxBlockers`, `BeBlockedRequire`, menace, block taxes, and zero-alloc `can_skip`.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_compile::layout::types as ty;
use gx_core::control::combat::{self, SlotSet};
use gx_prog::combat::{Check, Kind};
use gx_prog::spell::Ability;
use gx_view::ce::part::{Face, Program};
use gx_view::chars::kw;

const EMPTY: SlotSet = [0; _];
const MIN3: u16 = 201;
const MIN3_MAX2_MUST: u16 = 202;
const MIN3_MENACE: u16 = 203;
const MIN3_MUST: u16 = 204;

const fn chk(kind: Kind, n: u8) -> Check {
    let mut pips = [0u8; 8];
    pips[0] = n;
    Check {
        kind,
        pips,
        ..Check::NONE
    }
}
const C_MIN3: [Check; 1] = [chk(Kind::MinBlockers, 3)];
const C_MIN3_MAX2_MUST: [Check; 3] = [
    C_MIN3[0],
    chk(Kind::MaxBlockers, 2),
    chk(Kind::BeBlockedRequire, 0),
];
const C_MIN3_MUST: [Check; 2] = [C_MIN3[0], chk(Kind::BeBlockedRequire, 0)];

#[derive(Default)]
struct MinBook(Book);

impl Program for MinBook {
    fn face(&self, c: u16, f: u8) -> Face {
        if !(MIN3..=MIN3_MUST).contains(&c) {
            return self.0.face(c, f);
        }
        Face {
            types: ty::CREATURE,
            power: 6,
            toughness: 5,
            keywords: if c == MIN3_MENACE { kw::MENACE } else { 0 },
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn has_combat_checks(&self) -> bool {
        true
    }
    fn combat_checks(&self, c: u16, f: u8) -> &[Check] {
        match c {
            MIN3 | MIN3_MENACE => &C_MIN3,
            MIN3_MAX2_MUST => &C_MIN3_MAX2_MUST,
            MIN3_MUST => &C_MIN3_MUST,
            _ => self.0.combat_checks(c, f),
        }
    }
    fn ability(&self, c: u16, f: u8, i: u8) -> Option<Ability<'_>> {
        self.0.ability(c, f, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.0.ability_by_routine(r)
    }
}

type MW = W<Undo, (), MinBook>;

fn setup(
    seed: u64,
    atts: &[u16],
    blks: &[u16],
    lands: usize,
) -> (MW, Vec<ObjRef>, Vec<ObjRef>, Decision) {
    let mut w = MW::start(seed);
    let (a, def) = (w.active(), next_seat(w.active()));
    (0..lands).for_each(|_| {
        w.create(SPRING_G, def);
    });
    let ao: Vec<_> = atts.iter().map(|&c| w.create(c, a)).collect();
    let bo: Vec<_> = blks.iter().map(|&c| w.create(c, def)).collect();
    let atk: Vec<_> = ao.iter().map(|&o| (o, def)).collect();
    let o = w.declare_attackers(&atk);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else {
        panic!("expected DeclareBlockers");
    };
    (w, ao, bo, d)
}

fn pairs(w: &MW) -> usize {
    u16::from_le_bytes([w.g.combat[6], w.g.combat[7]]) as usize
}

fn check_alloc<R>(
    w: &mut MW,
    d: &Decision,
    f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>, gx_core::control::FrameRef) -> R,
) -> R {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
    let fr = cx.frame(d.frame).unwrap();
    let armed = gx_alloc::check::arm();
    let r = f(&mut cx, fr);
    assert_eq!(armed.disarm(), 0, "combat call allocated");
    r
}

fn pick_dec(w: &mut MW, d: &Decision, c: u32) -> Decision {
    let Outcome::Decision(n) = w.pick(d, c) else {
        panic!("decision");
    };
    n
}

fn reject_done(w: &mut MW, d: &Decision) {
    let done = code(class::DONE, 0);
    assert!(!w.codes(d).contains(&done));
    let r = check_alloc(w, d, |cx, fr| combat::block::resume(cx, fr, *d, done));
    assert_eq!(r, Err(StepError::OutOfRange));
}

fn can_skip(w: &mut MW, d: &Decision, o: ObjRef) -> bool {
    check_alloc(w, d, |cx, fr| {
        combat::can_skip(cx, fr, d.kind, o.slot, &EMPTY).unwrap()
    })
}

#[test]
fn min_blockers_three_counts_and_menace_floor() {
    let done = code(class::DONE, 0);
    for &(seed, att, n) in &[(4101u64, MIN3, 1), (4102, MIN3, 2), (4120, MIN3_MENACE, 2)] {
        let (mut w, ao, bo, d) = setup(seed, &[att, BEAR], &vec![BEAR; n], 0);
        let list = w.codes(&d);
        assert!(list.contains(&done));
        assert!(bo.iter().all(|&b| !list.contains(&w.block_code(b, ao[0]))));
        assert!(bo.iter().all(|&b| list.contains(&w.block_code(b, ao[1]))));
    }
    for &(seed, att) in &[(4103u64, MIN3), (4121, MIN3_MENACE)] {
        let (mut w, ao, bo, d0) = setup(seed, &[att], &[BEAR; 3], 0);
        assert!(w.codes(&d0).contains(&done));
        let (c0, c1, c2) = (
            w.block_code(bo[0], ao[0]),
            w.block_code(bo[1], ao[0]),
            w.block_code(bo[2], ao[0]),
        );
        let d1 = pick_dec(&mut w, &d0, c0);
        reject_done(&mut w, &d1);
        let d2 = pick_dec(&mut w, &d1, c1);
        reject_done(&mut w, &d2);
        assert_ne!(
            pick_dec(&mut w, &d2, c2).kind,
            DecisionKind::DeclareBlockers
        );
        assert_eq!(pairs(&w), 3);
    }
    for fourth in [false, true] {
        let (mut w, ao, bo, mut d) = setup(4104 + u64::from(fourth), &[MIN3], &[BEAR; 4], 0);
        for &b in &bo[..3] {
            let bc = w.block_code(b, ao[0]);
            d = pick_dec(&mut w, &d, bc);
        }
        let c4 = w.block_code(bo[3], ao[0]);
        assert!(w.codes(&d).contains(&done) && w.codes(&d).contains(&c4));
        let pick = if fourth { c4 } else { done };
        assert_ne!(
            pick_dec(&mut w, &d, pick).kind,
            DecisionKind::DeclareBlockers
        );
        assert_eq!(pairs(&w), if fourth { 4 } else { 3 });
    }
}

#[test]
fn min_blockers_max_cap_solver_exclude_and_tax() {
    let done = code(class::DONE, 0);
    // MinBlockers(3) + MaxBlockers(2) + MustBeBlocked is unblockable even with 3 blockers.
    let (mut w, ao, bo, d) = setup(4110, &[MIN3_MAX2_MUST, BEAR], &[BEAR; 3], 0);
    let list = w.codes(&d);
    assert!(list.contains(&done) && list.contains(&w.block_code(bo[0], ao[1])));
    assert!(bo.iter().all(|&b| !list.contains(&w.block_code(b, ao[0]))));

    // MinBlockers(3) + MustBeBlocked with 3 blockers: none may be skipped.
    let (mut w, ao, bo, d0) = setup(4130, &[MIN3_MUST], &[BEAR; 3], 0);
    assert!(!w.codes(&d0).contains(&done) && !can_skip(&mut w, &d0, bo[0]));
    let (c0, c1, c2) = (
        w.block_code(bo[0], ao[0]),
        w.block_code(bo[1], ao[0]),
        w.block_code(bo[2], ao[0]),
    );
    let d1 = pick_dec(&mut w, &d0, c0);
    assert!(!can_skip(&mut w, &d1, bo[1]) && !can_skip(&mut w, &d1, bo[2]));
    let d2 = pick_dec(&mut w, &d1, c1);
    assert!(!can_skip(&mut w, &d2, bo[2]));
    assert_ne!(
        pick_dec(&mut w, &d2, c2).kind,
        DecisionKind::DeclareBlockers
    );

    // 3 blockers vs MinBlockers(3) + two MustBeBlocked: MinBlockers(3) cannot be offered.
    let (mut w, ao, bo, d) = setup(4131, &[MIN3, MUST_PLAIN, MUST_PLAIN], &[BEAR; 3], 0);
    let list = w.codes(&d);
    assert!(bo.iter().all(|&b| !list.contains(&w.block_code(b, ao[0]))));
    assert!(list.contains(&w.block_code(bo[0], ao[1])));
    assert!(list.contains(&w.block_code(bo[0], ao[2])));

    // MinBlockers(3) with 3 taxed blockers ({1} each): 2 mana refuses, 3 mana allows.
    for lands in [2usize, 3] {
        let (mut w, ao, bo, d) = setup(4140 + lands as u64, &[MIN3, BEAR], &[TOLL_GUARD; 3], lands);
        let list = w.codes(&d);
        assert!(
            bo.iter()
                .all(|&b| list.contains(&w.block_code(b, ao[0])) == (lands == 3))
        );
        assert!(list.contains(&w.block_code(bo[0], ao[1])));
    }
}
