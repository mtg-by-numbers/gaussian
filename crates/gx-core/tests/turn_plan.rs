//! The turn plan walk (`turn::plan_next`) over inserted steps and phases:
//! paired extra phases keep their order (CR 500.8), a step added inside an
//! inserted phase runs right after its step (500.9), nothing queued after a
//! skipped or dropped step runs (500.11, 508.8), and skip bits reach
//! inserted steps and phases too (500.11); see
//! docs/hld/04-control-stack.md "Turn sequencing". The walk is pure and
//! allocates nothing.

gx_alloc::install!();

use gx_core::control::step::{PHASE, id, phase, phase_of, steps_of};
use gx_core::control::turn::{ENTRY, LAST_NONE, Next, PSTEP, Plan, Pos, over, plan_next, skip};
use gx_state::event::plan_entry::{self, Edit};

const COMBAT: u8 = PHASE | phase::COMBAT;
const MAIN2: u8 = PHASE | phase::MAIN2;

fn plan(entries: &[(u8, u8)]) -> Plan {
    let mut inserted = [0u8; 16];
    for (i, &(e, after)) in entries.iter().enumerate() {
        inserted[2 * i] = e;
        inserted[2 * i + 1] = after;
    }
    Plan {
        skips: 0,
        n_ins: entries.len() as u8,
        inserted,
        no_first_draw: false,
        attackers: false,
    }
}

/// Who ran a pushed step: `None` for the base plan, else the entry.
fn owner(last: u8) -> Option<u8> {
    if last & PSTEP != 0 {
        Some((last >> 4) & 7)
    } else if last & ENTRY != 0 {
        Some(last & 7)
    } else {
        None
    }
}

/// Walks a whole turn: (step, owner) per push; a skip clears its bit and is
/// recorded as `(0xF0 | bit, None)`. `hook` may change the plan after each
/// push.
fn walk(p: &mut Plan, mut hook: impl FnMut(&mut Plan, u8)) -> Vec<(u8, Option<u8>)> {
    let mut pos = Pos {
        base: 0,
        last: LAST_NONE,
        done: 0,
        prog: 0,
    };
    let mut out = Vec::with_capacity(64);
    let armed = gx_alloc::check::arm();
    for _ in 0..64 {
        match plan_next(&mut pos, p) {
            Next::Push(s) => {
                out.push((s, owner(pos.last)));
                hook(p, s);
            }
            Next::Skip(bit) => {
                let shift = 3 * bit;
                let cur = (p.skips >> shift) & 7;
                p.skips = (p.skips & !(7 << shift)) | (cur.saturating_sub(1) << shift);
                out.push((0xF0 | bit, None));
            }
            Next::Split(edit) => pos = change(p, edit, pos),
            Next::End => break,
        }
    }
    assert_eq!(armed.disarm(), 0);
    out
}

/// Changes the plan by a split or a drop, as the `Turn` frame does.
fn change(p: &mut Plan, edit: Edit, pos: Pos) -> Pos {
    p.n_ins = plan_entry::apply(&mut p.inserted, p.n_ins, edit).expect("room");
    match edit {
        Edit::Split { e, k } => pos.split(e, k),
        Edit::Drop(m) => pos.without(m),
        Edit::Add { .. } => pos,
    }
}

const C: [u8; 3] = [id::BEGIN_COMBAT, id::ATTACKERS, id::END_COMBAT];

fn base(steps: &[u8]) -> Vec<(u8, Option<u8>)> {
    steps.iter().map(|&s| (s, None)).collect()
}

fn by(e: u8, steps: &[u8]) -> Vec<(u8, Option<u8>)> {
    steps.iter().map(|&s| (s, Some(e))).collect()
}

/// Two "an additional combat phase followed by an additional main phase"
/// effects in the first main phase: the newest pair runs first, each main
/// phase right after its own combat (CR 500.8), then the base combat.
#[test]
fn paired_extra_phases_keep_their_order() {
    let mut p = plan(&[
        (COMBAT, id::MAIN1),
        (MAIN2, COMBAT),
        (COMBAT, id::MAIN1),
        (MAIN2, COMBAT),
    ]);
    let got = walk(&mut p, |_, _| {});
    let mut want = base(&[id::UNTAP, id::UPKEEP, id::DRAW, id::MAIN1]);
    want.extend(by(2, &C));
    want.extend(by(3, &[id::MAIN2]));
    want.extend(by(0, &C));
    want.extend(by(1, &[id::MAIN2]));
    want.extend(base(&C));
    want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
    assert_eq!(got, want);
}

/// A step added during an inserted combat phase, after its declare
/// attackers step, runs right after that step and the phase goes on
/// (CR 500.9); it is not dropped.
#[test]
fn a_step_added_inside_an_inserted_phase_runs_after_its_step() {
    let mut p = plan(&[(COMBAT, id::MAIN1)]);
    let got = walk(&mut p, |p, s| {
        if s == id::ATTACKERS && p.n_ins == 1 {
            p.inserted[2] = id::END_COMBAT;
            p.inserted[3] = id::ATTACKERS;
            p.n_ins = 2;
        }
    });
    let mut want = base(&[id::UNTAP, id::UPKEEP, id::DRAW, id::MAIN1]);
    want.extend(by(0, &[id::BEGIN_COMBAT, id::ATTACKERS]));
    want.extend(by(1, &[id::END_COMBAT]));
    want.extend(by(0, &[id::END_COMBAT]));
    want.extend(base(&C));
    want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
    assert_eq!(got, want);
}

/// A skipped draw step did not exist (CR 500.11): the upkeep queued after
/// it does not run. With no attackers the blockers and damage steps are
/// dropped (508.8), and a step queued after combat damage does not run.
#[test]
fn nothing_queued_after_a_step_that_did_not_happen_runs() {
    let mut p = plan(&[(id::UPKEEP, id::DRAW), (id::MAIN2, id::DAMAGE)]);
    p.skips = 1 << (3 * skip::DRAW);
    let got = walk(&mut p, |_, _| {});
    let mut want = base(&[id::UNTAP, id::UPKEEP]);
    want.push((0xF0 | skip::DRAW, None));
    want.extend(base(&[id::MAIN1]));
    want.extend(base(&C));
    want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
    assert_eq!(got, want);
}

/// "Skip your next upkeep" set during the upkeep drops the next upkeep even
/// when it is an inserted one, and "skip your next combat phase" drops an
/// inserted combat phase before the base one (CR 500.11).
#[test]
fn skip_bits_reach_inserted_steps_and_phases() {
    let mut p = plan(&[(id::UPKEEP, id::DRAW), (COMBAT, id::MAIN1)]);
    let got = walk(&mut p, |p, s| {
        if s == id::UPKEEP && p.skips == 0 && p.n_ins == 2 {
            p.skips = (1 << (3 * skip::UPKEEP)) | (1 << (3 * skip::COMBAT));
            p.n_ins = 2;
        }
    });
    let mut want = base(&[id::UNTAP, id::UPKEEP, id::DRAW]);
    want.push((0xF0 | skip::UPKEEP, None));
    want.extend(base(&[id::MAIN1]));
    want.push((0xF0 | skip::COMBAT, None));
    want.extend(base(&C));
    want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
    assert_eq!(got, want);
}

/// A phase whose last step does not happen is over all the same: the combat
/// added after the beginning phase runs, what was queued after the draw step
/// does not (CR 500.8, 500.11), be the step skipped or the first draw step of a
/// game of two (CR 103.8a).
#[test]
fn a_phase_without_its_last_step_ends() {
    let entries = [(COMBAT, PHASE), (id::UPKEEP, id::DRAW)];
    for first_draw in [false, true] {
        let mut p = plan(&entries);
        p.no_first_draw = first_draw;
        p.skips = if first_draw { 0 } else { 1 << (3 * skip::DRAW) };
        let got = walk(&mut p, |_, _| ());
        let mut want = base(&[id::UNTAP, id::UPKEEP]);
        if !first_draw {
            want.push((0xF0 | skip::DRAW, None));
        }
        want.extend(by(0, &C));
        want.extend(base(&[id::MAIN1]));
        want.extend(base(&C));
        want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
        assert_eq!(got, want);
    }
}

/// Appends an entry while the turn runs, as `AddStep` does.
fn add(p: &mut Plan, e: u8, after: u8) {
    let i = 2 * usize::from(p.n_ins);
    (p.inserted[i], p.inserted[i + 1]) = (e, after);
    p.n_ins += 1;
}

const FIGHT: [u8; 6] = [
    id::BEGIN_COMBAT,
    id::ATTACKERS,
    id::BLOCKERS,
    id::DAMAGE,
    id::DAMAGE,
    id::END_COMBAT,
];

/// Every combat of the turn with a first striker: its first combat damage step
/// adds the second one (CR 510.4), and `attack` adds at declare attackers.
fn fights(p: &mut Plan, mut attack: impl FnMut(&mut Plan, u32)) -> Vec<u8> {
    p.attackers = true;
    let (mut combats, mut dealt) = (0, 0);
    let got = walk(p, |p, s| match s {
        id::BEGIN_COMBAT => (combats, dealt) = (combats + 1, 0),
        id::ATTACKERS => attack(p, combats),
        id::DAMAGE => {
            dealt += 1;
            if dealt == 1 {
                add(p, id::DAMAGE, id::DAMAGE);
            }
        }
        _ => {}
    });
    got.into_iter().map(|(s, _)| s).collect()
}

fn turn(middle: &[&[u8]]) -> Vec<u8> {
    let mut want = vec![id::UNTAP, id::UPKEEP, id::DRAW, id::MAIN1];
    want.extend(middle.concat());
    want.extend([id::MAIN2, id::END, id::CLEANUP]);
    want
}

/// The second combat damage step runs in the combat that adds it (CR 510.4),
/// whatever combats wait: one or two added in the first combat, and one more
/// added in an added one (CR 500.8).
#[test]
fn the_second_damage_step_stays_in_its_combat_while_combats_wait() {
    let got = fights(&mut plan(&[]), |p, n| {
        if n == 1 {
            add(p, COMBAT, COMBAT);
            add(p, COMBAT, COMBAT);
        }
        if n == 2 {
            add(p, COMBAT, COMBAT);
        }
    });
    assert_eq!(got, turn(&[&FIGHT, &FIGHT, &FIGHT, &FIGHT]));
}

/// The same after an added combat that is over (added in the first main phase):
/// neither it nor its second damage step takes the later combat's.
#[test]
fn a_combat_that_is_over_takes_no_step_of_a_later_one() {
    let got = fights(&mut plan(&[(COMBAT, id::MAIN1)]), |_, _| {});
    assert_eq!(got, turn(&[&FIGHT, &FIGHT]));
}

/// A "combat, then main" pair added in a combat with a first striker keeps
/// its order, the newest pair first, behind that combat's own second step.
#[test]
fn a_pair_added_in_a_first_strike_combat_keeps_its_order() {
    let got = fights(&mut plan(&[]), |p, n| {
        if n == 1 {
            for _ in 0..2 {
                add(p, COMBAT, COMBAT);
                add(p, MAIN2, COMBAT);
            }
        }
    });
    let main = [id::MAIN2];
    assert_eq!(got, turn(&[&FIGHT, &FIGHT, &main, &FIGHT, &main]));
}

/// A skip takes one of two added combats and nothing else: the main phase added
/// with it still comes, as the turn's own does (CR 500.11, 505.1a), and the
/// other pair runs whole.
#[test]
fn a_skip_takes_one_added_combat_and_leaves_the_other() {
    let entries = [(COMBAT, COMBAT), (MAIN2, COMBAT), (COMBAT, COMBAT), (MAIN2, COMBAT)];
    let mut p = plan(&entries);
    let mut set = false;
    let got = walk(&mut p, |p, s| {
        if s == id::ATTACKERS && !set {
            set = true;
            p.skips = 1 << (3 * skip::COMBAT);
        }
    });
    let mut want = base(&[id::UNTAP, id::UPKEEP, id::DRAW, id::MAIN1]);
    want.extend(base(&C));
    want.push((0xF0 | skip::COMBAT, None));
    want.extend(by(3, &[id::MAIN2]));
    want.extend(by(0, &C));
    want.extend(by(1, &[id::MAIN2]));
    want.extend(base(&[id::MAIN2, id::END, id::CLEANUP]));
    assert_eq!(got, want);
}

/// In the second main phase the pairs follow one another as in the first, the
/// newest first, and a lone combat added after a pair comes before it: no added
/// combat waits for the main phase of an older pair (CR 500.8).
#[test]
fn combats_added_in_the_second_main_phase_do_not_wait_for_an_older_pair() {
    let first = base(&[id::UNTAP, id::UPKEEP, id::DRAW, id::MAIN1]);
    let end = base(&[id::END, id::CLEANUP]);
    let pair = [(COMBAT, MAIN2), (MAIN2, COMBAT)];
    for more in [&pair[..1], &pair[..]] {
        let mut p = plan(&[&pair[..], more].concat());
        let got = walk(&mut p, |_, _| {});
        let mut want = first.clone();
        want.extend(base(&C));
        want.extend(base(&[id::MAIN2]));
        want.extend(by(2, &C));
        if more.len() == 2 {
            want.extend(by(3, &[id::MAIN2]));
        }
        want.extend(by(0, &C));
        want.extend(by(1, &[id::MAIN2]));
        want.extend(end.iter().copied());
        assert_eq!(got, want, "{more:?}");
    }
}

/// An upkeep, an end step and a beginning phase added after what is running
/// come right after it while an added combat waits (CR 500.8, 500.9).
#[test]
fn other_added_steps_do_not_wait_for_an_added_combat() {
    let beginning = PHASE | phase::BEGINNING;
    let mut p = plan(&[]);
    let mut seen = 0;
    let got = walk(&mut p, |p, s| {
        seen += 1;
        match (s, seen) {
            (id::UPKEEP, 2) => {
                add(p, COMBAT, id::MAIN1);
                add(p, id::UPKEEP, id::UPKEEP);
                add(p, beginning, beginning);
            }
            (id::END, _) if p.n_ins == 3 => add(p, id::END, id::END),
            _ => {}
        }
    });
    let mut want = base(&[id::UNTAP, id::UPKEEP]);
    want.extend(by(1, &[id::UPKEEP]));
    want.extend(base(&[id::DRAW]));
    want.extend(by(2, &[id::UNTAP, id::UPKEEP, id::DRAW]));
    want.extend(base(&[id::MAIN1]));
    want.extend(by(0, &C));
    want.extend(base(&C));
    want.extend(base(&[id::MAIN2, id::END]));
    want.extend(by(3, &[id::END]));
    want.extend(base(&[id::CLEANUP]));
    assert_eq!(got, want);
}

/// An added phase or pair, by its id, what it follows and the phase after it.
type Added = (u8, u8, u8);

/// The rule itself (CR 500.8 to 500.10), with no bound on what waits: after
/// what is over, everything that waits to follow it runs, the newest first,
/// each with what follows it in turn. `add` says what each step adds.
struct Model<F> {
    waiting: Vec<(u32, Added)>,
    added: u32,
    ran: Vec<u8>,
    add: F,
}

impl<F: FnMut(usize, u8) -> Vec<Added>> Model<F> {
    /// One phase of the ids `steps`, then what follows it.
    fn phase(&mut self, ph: u8, steps: &[u8]) {
        for &s in steps {
            self.ran.push(s);
            for a in (self.add)(self.ran.len(), ph) {
                self.added += 1;
                self.waiting.push((self.added, a));
            }
        }
        self.after(ph);
    }

    fn after(&mut self, ph: u8) {
        while let Some(i) = (0..self.waiting.len()).rev().find(|&i| self.waiting[i].1.1 == ph) {
            let (_, (id, _, then)) = self.waiting.remove(i);
            // The second of a pair follows the first before anything older.
            if then != 0 {
                self.waiting.insert(i, (0, (then, id, 0)));
            }
            self.phase(id, if id == COMBAT { &C } else { &[id::MAIN2] });
        }
    }
}

/// What step number `n` of a turn adds in phase `ph`, for a seed: nothing, one
/// or more combats, alone or with a main phase.
fn additions(seed: u64, n: usize, ph: u8, left: &mut u32) -> Vec<Added> {
    let mut x = seed ^ (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    let k = if x.is_multiple_of(3) { (x >> 8) % 6 } else { 0 };
    let mut out = Vec::new();
    for i in 0..k.min(u64::from(*left)) {
        let pair = !seed.is_multiple_of(3) && ph != COMBAT && (x >> (16 + i / 3)) & 1 == 1;
        out.push((COMBAT, ph, if pair { MAIN2 } else { 0 }));
        *left -= 1;
    }
    out
}

/// The walk of a turn to which each step may add phases, with the entries that
/// are over taken out from the fourth on; `None` when the plan has no room.
fn bounded(seed: u64) -> Option<(Vec<u8>, u32, u8)> {
    let mut p = plan(&[]);
    let mut pos = Pos {
        base: 0,
        last: LAST_NONE,
        done: 0,
        prog: 0,
    };
    let (mut ran, mut left, mut most) = (Vec::new(), 24, 0);
    loop {
        if p.n_ins >= 4 {
            let edit = Edit::Drop(over(&pos, &p));
            pos = change(&mut p, edit, pos);
        }
        let s = loop {
            match plan_next(&mut pos, &p) {
                Next::Push(s) => break s,
                Next::Split(edit) => {
                    p.n_ins = plan_entry::apply(&mut p.inserted, p.n_ins, edit).ok()?;
                    let Edit::Split { e, k } = edit else { panic!() };
                    pos = pos.split(e, k);
                }
                Next::Skip(_) => panic!("no skips"),
                Next::End => return Some((ran, 24 - left, most)),
            }
        };
        ran.push(s);
        let ph = match owner(pos.last) {
            Some(e) => plan_entry::get(&p.inserted, e).0,
            None => PHASE | phase_of(s),
        };
        let from = p.n_ins;
        for (id, after, then) in additions(seed, ran.len(), ph, &mut left) {
            let newest = (0..p.n_ins).rev().find(|e| pos.done & (1 << e) == 0);
            let join = newest.map_or(0, |e| plan_entry::joined(e, p.n_ins));
            let edit = Edit::Add {
                id,
                after,
                then,
                join,
            };
            p.n_ins = plan_entry::apply(&mut p.inserted, p.n_ins, edit).ok()?;
        }
        most = most.max(p.n_ins).max(from);
        assert!(ran.len() < 400, "seed {seed}");
    }
}

/// The plan of eight entries runs a turn as the rule does, whatever its steps
/// add: up to 24 phases or pairs, equal ones one entry with a number and used
/// ones taken out. A turn that would need a ninth entry is not judged; few do.
#[test]
fn the_bounded_plan_runs_the_turn_the_rule_gives() {
    let (mut full, mut long) = (0, 0);
    for seed in 0..4000u64 {
        let Some((got, added, _)) = bounded(seed) else {
            full += 1;
            continue;
        };
        let mut left = 24;
        let mut m = Model {
            waiting: Vec::new(),
            added: 0,
            ran: Vec::new(),
            add: |n, ph| additions(seed, n, ph, &mut left),
        };
        for ph in 0..5u8 {
            let (first, last) = steps_of(ph);
            let steps: Vec<u8> = (first..=last)
                .filter(|s| !matches!(*s, id::BLOCKERS | id::DAMAGE))
                .collect();
            m.phase(PHASE | ph, &steps);
        }
        assert_eq!(got, m.ran, "seed {seed}");
        long += u32::from(added > 8);
    }
    assert!(long > 500, "{long} turns with more than eight added");
    assert!(full <= 160, "{full} turns without room");
}
