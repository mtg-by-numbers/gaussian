//! Exact sequential per-creature combat codec tests for `gx-server::spellbench`
//! (CR 508.1d, 509.1b-d, 702.111b; docs/hld/28-rl-interface-spec.md).

gx_alloc::install!();

use gx_core::control::{self, Ctx, DecisionKind, Env, Outcome, StoreRng, game};
use gx_policy::mode::PlayMode;
use gx_prog::combat::{Check, Kind};
use gx_prog::filter::{Clause, Filter as FFilter, sig};
use gx_prog::subtype_kinds::ty;
use gx_server::spellbench::{Session, StepError};
use gx_server::wire::{self, Value};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n2::Scratch;
use gx_state::store::n2::{self, Derived, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op as PartOp, Part, Program, Static, layer};
use gx_view::chars::{ch_flag, kw};

const V2: PlayMode = PlayMode::SPELLBENCH_V2;
const MAN: PlayMode = PlayMode::MANUAL;
const GROVE_ID: u16 = 1;
const SCOUT: u16 = 2;
const MENACE: u16 = 3;
const MENACE_MUST: u16 = 4;
const MUST_PLAIN: u16 = 5;
const FLY_BIRD: u16 = 6;
const FLY_LURE: u16 = 7;
const SOLO_MENACE: u16 = 8;
const MUST_ATK: u16 = 9;
const DECK: [u16; 12] = [GROVE_ID; 12];
const NAMES: [&str; 10] = [
    "Unit", "Field", "Scout", "Prowler", "Brute", "Bait", "Hawk", "Beacon", "Lone", "Charger",
];

const fn chk(kind: Kind, by: FFilter, cap: u8) -> Check {
    Check {
        kind,
        by,
        pips: [cap, 0, 0, 0, 0, 0, 0, 0],
        ..Check::NONE
    }
}
const FLY_BLK: FFilter = {
    let bits = (ty::CREATURE as u128) | ((kw::FLYING as u128) << sig::KEYWORDS);
    let mut f = FFilter::ANY;
    f.clauses[0] = Clause {
        mask: bits,
        want: bits,
        patch: 0,
    };
    f.n = 1;
    f
};
const CHK_BE_BLK: [Check; 1] = [chk(Kind::BeBlockedRequire, FFilter::ANY, 0)];
const CHK_FLY_LURE: [Check; 1] = [chk(Kind::LureRequire, FLY_BLK, 0)];
const CHK_SOLO: [Check; 2] = [
    chk(Kind::BeBlockedRequire, FFilter::ANY, 0),
    chk(Kind::MaxBlockers, FFilter::ANY, 1),
];
const MUST_STATIC: [Static; 1] = [Static {
    routine: 0x2010,
    parts: 1,
    zones: 0,
}];

struct CombatProg;
impl Program for CombatProg {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        if c == GROVE_ID {
            f.types = ty::LAND;
        } else {
            let k = match c {
                MENACE | MENACE_MUST | SOLO_MENACE => kw::MENACE,
                FLY_BIRD => kw::FLYING,
                _ => 0,
            };
            (f.types, f.power, f.toughness, f.keywords) = (ty::CREATURE, 2, 2, k);
        }
        f
    }
    fn statics(&self, c: u16, _: u8) -> &[Static] {
        if c == MUST_ATK { &MUST_STATIC } else { &[] }
    }
    fn part(&self, r: u16, p: u8) -> Option<Part> {
        let arg = u64::from(ch_flag::MUST_ATTACK >> ch_flag::RULE_SHIFT);
        let mut pt = Part {
            ext: 0,
            layer: layer::RULES,
            op: PartOp::Rule,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        };
        (r == 0x2010 && p == 0).then(|| {
            pt.arg = arg;
            pt
        })
    }
    fn has_rules(&self) -> bool {
        true
    }
    fn has_combat_checks(&self) -> bool {
        true
    }
    fn combat_checks(&self, c: u16, _: u8) -> &[Check] {
        match c {
            MENACE_MUST | MUST_PLAIN => &CHK_BE_BLK,
            FLY_LURE => &CHK_FLY_LURE,
            SOLO_MENACE => &CHK_SOLO,
            _ => &[],
        }
    }
}

fn snap(s: &mut Session<CombatProg>) -> (String, Value) {
    let mut out = gx_server::json::Out::new();
    s.write_frame_json(&mut out, |id| {
        *NAMES.get(usize::from(id)).unwrap_or(&"Unit")
    });
    let t = out.finish();
    let v = wire::read(&t).unwrap();
    (t, v)
}
fn at<'a>(mut v: &'a Value, ks: &[&str]) -> &'a Value {
    for k in ks {
        v = v.get(k).unwrap();
    }
    v
}
fn kind_of(v: &Value) -> Option<&str> {
    v.get("decision")?.get("kind")?.str()
}
fn acts(v: &Value) -> &[Value] {
    at(v, &["decision", "actions"]).arr().unwrap()
}
fn find_ty(v: &Value, ty: &str) -> Option<usize> {
    let a = acts(v)
        .iter()
        .find(|x| x.get("type").and_then(Value::str) == Some(ty))?;
    Some(a.get("id")?.uint()? as usize)
}
fn step_of(v: &Value) -> &str {
    at(v, &["state", "step"]).str().unwrap()
}
fn life_of(v: &Value, seat: u8) -> i64 {
    let p = &at(v, &["state", "players"]).arr().unwrap()[usize::from(seat)];
    p.get("life").unwrap().int().unwrap()
}

fn setup(seed: u64, mode: PlayMode, atks: &[u16], blks: &[u16]) -> (Session<CombatProg>, u8) {
    let (mut g, mut d, mut x) = (Store::EMPTY, Derived::ZERO, Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(seed));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &CombatProg, &mut x);
    let mut cx = Ctx::<NoJournal, (), Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    let s0 = game::Setup {
        decks: &[&DECK, &DECK],
        life: 20,
        format: 0,
    };
    let o0 = game::Options {
        autopay: mode.engine_autopay(),
    };
    game::start_with(&mut cx, &s0, o0).unwrap();
    let mut out = control::step::<NoJournal, _, _, _>(cx.g, cx.d, cx.log, cx.env).unwrap();
    while let Outcome::Decision(dec) = out {
        if dec.kind == DecisionKind::Priority {
            break;
        }
        out = control::apply::<NoJournal, _, _, _>(cx.g, cx.d, cx.log, cx.env, dec.tag, 0).unwrap();
    }
    let (active, mut slot) = (control::step::active(&mut g), 100u32);
    let (def, dest) = (1 - active, pack_dest(zone::battlefield(n2::N), Pos::Bottom));
    for &(owner, cards) in &[(active, atks), (def, blks)] {
        for &c in cards {
            let ev = Event::zone_move(0, slot, dest, Cause::Create)
                .with_b(u32::from(c) | (u32::from(owner) << 24));
            let r = emit::<NoJournal, (), Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
            g.slots[usize::from(r.slot)].set_controller(owner);
            g.slots[usize::from(r.slot)].status &= !status::SICK;
            slot += 1;
        }
    }
    let mut s = Session::from_store(CombatProg, g, None, seed, mode).unwrap();
    while {
        let (_, v) = snap(&mut s);
        kind_of(&v) == Some("priority") && step_of(&v) != "postcombat_main"
    } {
        let (_, v) = snap(&mut s);
        s.step(find_ty(&v, "pass").unwrap()).unwrap();
    }
    (s, def)
}

fn to_post(s: &mut Session<CombatProg>) -> Value {
    for _ in 0..64 {
        let (_, v) = snap(s);
        if step_of(&v) == "postcombat_main" || s.frame().done {
            return v;
        }
        s.step(find_ty(&v, "pass").unwrap_or(0)).unwrap();
    }
    panic!("no postcombat_main")
}

fn atk_all(s: &mut Session<CombatProg>) {
    for _ in 0..32 {
        let (_, v) = snap(s);
        if kind_of(&v) == Some("declare_attack") {
            s.step(find_ty(&v, "declare_attack").unwrap()).unwrap();
        } else if kind_of(&v) == Some("priority") && step_of(&v) == "declare_attackers" {
            s.step(find_ty(&v, "pass").unwrap()).unwrap();
        } else {
            break;
        }
    }
}

#[test]
fn sequential_declare_attack_and_invalid_action() {
    let (mut s, def) = setup(101, V2, &[SCOUT, SCOUT], &[]);
    let (j0, v0) = snap(&mut s);
    let n = acts(&v0).len();
    assert_eq!(
        (kind_of(&v0), s.frame().action_count),
        (Some("declare_attack"), n)
    );
    let h0 = at(&acts(&v0)[0], &["object_id"]).str().unwrap().to_owned();
    assert_eq!(at(&acts(&v0)[1], &["object_id"]).str(), Some(h0.as_str()));
    assert_eq!(
        (s.step(n), snap(&mut s).0),
        (Err(StepError::InvalidAction(n)), j0)
    );
    s.step(find_ty(&v0, "skip_attack").unwrap()).unwrap();
    let (j1, v1) = snap(&mut s);
    assert_eq!(kind_of(&v1), Some("declare_attack"));
    assert_ne!(at(&acts(&v1)[0], &["object_id"]).str(), Some(h0.as_str()));
    assert_eq!(
        (s.step(99), snap(&mut s).0),
        (Err(StepError::InvalidAction(99)), j1)
    );
    s.step(find_ty(&v1, "declare_attack").unwrap()).unwrap();
    assert_eq!(life_of(&to_post(&mut s), def), 18);

    let (mut s2, def2) = setup(102, V2, &[SCOUT, SCOUT], &[]);
    for _ in 0..2 {
        let (_, v) = snap(&mut s2);
        s2.step(find_ty(&v, "skip_attack").unwrap()).unwrap();
    }
    assert_eq!(life_of(&to_post(&mut s2), def2), 20);
}

#[test]
fn menace_two_blockers_skip_and_forced_partner() {
    let (mut s, def) = setup(201, V2, &[MENACE], &[SCOUT, SCOUT]);
    atk_all(&mut s);
    let (_, v) = snap(&mut s);
    assert_eq!(kind_of(&v), Some("declare_block"));
    s.step(find_ty(&v, "skip_block").unwrap()).unwrap();
    assert_ne!(kind_of(&snap(&mut s).1), Some("declare_block"));
    assert_eq!(life_of(&to_post(&mut s), def), 18);

    let (mut s, def) = setup(202, V2, &[MENACE], &[SCOUT, SCOUT]);
    atk_all(&mut s);
    let (before, (_, v)) = (s.frame().elide_counts.forced_single, snap(&mut s));
    s.step(find_ty(&v, "declare_block").unwrap()).unwrap();
    assert!(s.frame().elide_counts.forced_single > before);
    assert_eq!(life_of(&to_post(&mut s), def), 20);

    let (mut s, def) = setup(203, MAN, &[MENACE], &[SCOUT, SCOUT]);
    atk_all(&mut s);
    let (_, v1) = snap(&mut s);
    s.step(find_ty(&v1, "declare_block").unwrap()).unwrap();
    let (_, v2) = snap(&mut s);
    assert_eq!(
        (kind_of(&v2), s.frame().action_count),
        (Some("declare_block"), 1)
    );
    assert!(find_ty(&v2, "skip_block").is_none());
    s.step(0).unwrap();
    assert_eq!(life_of(&to_post(&mut s), def), 20);
}

fn dfs(seed: u64, atks: &[u16], blks: &[u16], path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    let (mut s, _) = setup(seed, MAN, atks, blks);
    atk_all(&mut s);
    for &a in path.iter() {
        s.step(a).expect("offered choice must succeed");
    }
    let (_, v) = snap(&mut s);
    if kind_of(&v) != Some("declare_block") {
        let bf = at(&v, &["state", "zones", "battlefield"]).arr().unwrap();
        let aids: Vec<&str> = bf
            .iter()
            .filter(|o| o.get("attacking").is_some_and(|x| !x.is_null()))
            .map(|o| at(o, &["id"]).str().unwrap())
            .collect();
        let mut counts = vec![0usize; atks.len()];
        for o in bf {
            for b in at(o, &["blocking"]).arr().unwrap() {
                if let Some(i) = aids.iter().position(|&id| id == b.str().unwrap()) {
                    counts[i] += 1;
                }
            }
        }
        return out.push(counts);
    }
    let n = s.frame().action_count;
    assert!(n > 0 && n == acts(&v).len());
    for a in 0..n {
        path.push(a);
        dfs(seed, atks, blks, path, out);
        path.pop();
    }
}

#[test]
fn exhaustive_lure_and_menace_three_blockers_no_dead_ends() {
    let (mut l1, mut l2) = (Vec::new(), Vec::new());
    dfs(
        301,
        &[FLY_LURE, MENACE],
        &[FLY_BIRD, SCOUT, SCOUT],
        &mut Vec::new(),
        &mut l1,
    );
    assert!(!l1.is_empty() && l1.iter().all(|c| c[0] >= 1 && (c[1] == 0 || c[1] == 2)));
    dfs(
        302,
        &[MENACE_MUST, MUST_PLAIN],
        &[SCOUT, SCOUT, SCOUT],
        &mut Vec::new(),
        &mut l2,
    );
    assert!(!l2.is_empty() && l2.iter().all(|c| c.as_slice() == [2, 1]));
}

#[test]
fn max_blockers_one_menace_and_must_attack() {
    let (mut s, _) = setup(401, MAN, &[SOLO_MENACE, SCOUT], &[SCOUT, SCOUT]);
    atk_all(&mut s);
    let (_, v) = snap(&mut s);
    assert_eq!(kind_of(&v), Some("declare_block"));
    let bf = at(&v, &["state", "zones", "battlefield"]).arr().unwrap();
    let lone = bf
        .iter()
        .find(|o| at(o, &["name"]).str() == Some("Lone"))
        .unwrap();
    let lid = at(lone, &["id"]).str().unwrap();
    assert!(
        acts(&v)
            .iter()
            .all(|a| a.get("target_id").and_then(Value::str) != Some(lid))
    );

    let (mut s, def) = setup(402, V2, &[SOLO_MENACE], &[SCOUT, SCOUT]);
    atk_all(&mut s);
    assert_ne!(kind_of(&snap(&mut s).1), Some("declare_block"));
    assert_eq!(life_of(&to_post(&mut s), def), 18);

    let (mut s, def) = setup(403, MAN, &[MUST_ATK], &[]);
    let (_, v) = snap(&mut s);
    assert_eq!(
        (kind_of(&v), s.frame().action_count),
        (Some("declare_attack"), 1)
    );
    assert!(find_ty(&v, "skip_attack").is_none());
    s.step(0).unwrap();
    assert_eq!(life_of(&to_post(&mut s), def), 18);

    let (mut s, def) = setup(404, V2, &[MUST_ATK], &[]);
    assert!(s.frame().elide_counts.forced_single > 0);
    assert_eq!(life_of(&to_post(&mut s), def), 18);
}
