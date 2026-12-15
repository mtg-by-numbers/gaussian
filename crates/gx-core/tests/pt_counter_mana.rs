//! Non-±1/±1 P/T counters (`Counter::Pt`, CR 122.1a, 613.4c) and
//! `ADD_COUNTERS_SELF` as a mana-ability cost leg (CR 605.1a, 602.5b, 704.5f).
//!
//! Invented cards only: "Stub Barrier" (`{1}{G}`, `0/5` Creature with Defender,
//! "Put a -0/-1 counter on this creature: Add {G}. Activate only once each
//! turn.") lowered through `gx-front` and compiled through `gx-compile`, plus
//! "Stub Boon" (`{G}` Instant, no-op). Every engine run is armed with zero
//! allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_core::control::activate::operand;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, class_of, code};
use gx_front::ir::effect::Counter;
use gx_front::json;
use gx_front::lower;
use gx_front::lower::lanes::m1_l25;
use gx_front::ogram::FaceRec;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing, leg};
use gx_state::event::{Event, EventKind, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};
use gx_view::sba_cand::counter as view_ctr;

type St = n4::Store;
type Dv = n4::Derived;

const GREEN: usize = 4;
const BOON: u16 = 1;
const BARRIER: u16 = 2;
const BOON_ROUTINE: u16 = 10;
const BARRIER_ROUTINE: u16 = 20;
const MINUS_ZERO_MINUS_ONE: u8 = 0x76;

const BARRIER_JSON: &str = r#"{
  "characteristics": {
    "card_types": ["Creature"],
    "color_indicator": [],
    "defense": null,
    "loyalty": null,
    "mana_cost": [{"Generic": 1}, {"Color": "Green"}],
    "power_toughness": [0, 5],
    "subtypes": [],
    "supertypes": []
  },
  "name": "Stub Barrier",
  "schema_version": 240,
  "abilities": [
    {"kind": "Keyword", "args": {"kind": "Defender"}},
    {
      "kind": "Activated",
      "args": {
        "announcement": {"modes": null, "targets": []},
        "body": {
          "instructions": [
            {
              "kind": "Effect",
              "args": {
                "operation": {
                  "kind": "AddMana",
                  "args": {
                    "mana": {
                      "Amount": {
                        "amount": {"kind": "Constant", "args": 1},
                        "color": "Green"
                      }
                    },
                    "players": {"kind": "One", "args": {"kind": "AbilityController"}},
                    "restriction": null
                  }
                },
                "result": 4294967295
              }
            }
          ]
        },
        "cost": {
          "parts": [
            {
              "PutCounters": [
                {
                  "amount": {"kind": "Constant", "args": 1},
                  "kind": {"PowerToughness": [0, -1]},
                  "recipients": {
                    "kind": "Objects",
                    "args": {"kind": "One", "args": {"kind": "Source"}}
                  },
                  "selection": null
                }
              ]
            }
          ]
        },
        "limits": {
          "activators": null,
          "condition": null,
          "keyword": null,
          "modifiers": [],
          "once": false,
          "once_each_turn": true,
          "sorcery": false
        },
        "origin": "Ordinary"
      }
    }
  ]
}"#;

fn compile_barrier() -> Row {
    let rec = FaceRec {
        oracle_id: "stub-barrier".into(),
        name: "Stub Barrier".into(),
        face_index: 0,
        layout: "normal".into(),
        pool: true,
        status: "unique".into(),
        readings: 1,
        card: json::parse(BARRIER_JSON.as_bytes()).expect("parse stub json"),
        printed_pt: "Known".into(),
        meld: None,
    };
    let card = lower::lower(&rec).expect("stub barrier lowers");
    layout::compile(&card, &Subtypes::default()).expect("stub barrier compiles")
}

struct Book {
    barrier: Row,
    barrier_consts: Vec<u32>,
    boon_ops: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let mut boon_ops = [Op::ZERO; 2];
        assemble("RET", &mut boon_ops).unwrap();
        let barrier = compile_barrier();
        let barrier_consts = barrier.abilities[0]
            .adds
            .iter()
            .map(|&(ty, amt)| mana::word(mana::key(0, ty, mana::GENERIC), amt))
            .collect();
        Self {
            barrier,
            barrier_consts,
            boon_ops,
        }
    }

    fn boon_spell(&self) -> Spell<'_> {
        let mut cost: Pips = [0; 8];
        cost[GREEN] = 1;
        Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.boon_ops,
            regs: 1,
            routine: BOON_ROUTINE,
            ..Spell::EMPTY
        }
    }

    fn barrier_ability(&self) -> Ability<'_> {
        let ab = &self.barrier.abilities[0];
        Ability {
            any_player: false,
            cost: ab.cost,
            tap: ab.tap,
            mana: ab.mana,
            effect: Spell {
                ops: &ab.ops,
                consts: &self.barrier_consts,
                timing: if ab.sorcery {
                    Timing::Sorcery
                } else {
                    Timing::Instant
                },
                regs: ab.regs,
                routine: BARRIER_ROUTINE,
                ..Spell::EMPTY
            },
            costs: &ab.legs,
            identity: ab.identity,
            zone: ab.zone,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            BARRIER => Face {
                types: self.barrier.types,
                supertypes: self.barrier.supertypes,
                colours: self.barrier.colours,
                keywords: self.barrier.keywords,
                power: self.barrier.power,
                toughness: self.barrier.toughness,
                name: u32::from(BARRIER),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == BOON).then(|| self.boon_spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == BOON_ROUTINE).then(|| self.boon_spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == BARRIER && i == 0).then(|| self.barrier_ability())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == BARRIER_ROUTINE).then(|| self.barrier_ability())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(pre_counters: u32) -> (Self, u16) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        let deck = [BOON; 20];
        let decks = [&deck[..]; 4];
        w.g.set_rng(&Xoshiro256::from_seed(17));
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let slot = {
            let mut cx =
                Ctx::<Undo, (), St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
            let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 500, bf, Cause::Create).with_b(u32::from(BARRIER));
            let obj = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[usize::from(obj.slot)].set_controller(0);
            if pre_counters > 0 {
                let b2 = cx.batch().unwrap();
                let word = u32::from(MINUS_ZERO_MINUS_ONE) | (pre_counters << 8);
                let add = Event::new(EventKind::AddCounters, b2)
                    .with_a(obj.to_u32())
                    .with_c(word);
                cx.emit_with(&add, &[]).unwrap();
            }
            obj.slot
        };
        (w, slot)
    }

    fn pull_chars(&mut self) {
        gx_view::derive::pull(
            &*self.g,
            &mut *self.d,
            &self.book,
            &mut *self.x,
            ViewId::Chars,
        )
        .unwrap();
    }

    fn pt(&mut self, slot: u16) -> (i16, i16) {
        self.pull_chars();
        let e = chars::get(&self.d.view(), usize::from(slot)).expect("chars entry");
        (e.power, e.toughness)
    }

    fn pt_counters(&self, slot: u16) -> u32 {
        view_ctr::counters_in(
            &self.g.counter_spill,
            &self.g.slots[usize::from(slot)],
            MINUS_ZERO_MINUS_ONE,
        )
    }

    fn green_pool(&mut self, seat: u8) -> u16 {
        let pool = gx_core::mana::pool(&mut *self.g, seat);
        let key = mana::key(0, GREEN as u8, mana::GENERIC);
        pool.iter()
            .filter(|&&c| mana::count(c) > 0 && mana::key_of(c) == key)
            .map(|&c| mana::count(c))
            .sum()
    }

    fn zone(&self, slot: u16) -> u8 {
        self.g.slots[usize::from(slot)].zone
    }

    fn turn(&self) -> u32 {
        self.g.turn_plan.turn_no
    }

    fn step_to_decision(&mut self) -> Decision {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut log, &mut env).unwrap()
        {
            Outcome::Decision(d) => d,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn code_at(&mut self, d: &Decision, idx: u16) -> u32 {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<Undo, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        legal::nth(&mut cx, f, d.kind, u32::from(idx)).unwrap()
    }

    fn find_code(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code_at(d, i) == want)
    }

    fn find_class(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code_at(d, i)) == cls)
    }

    fn apply_idx(&mut self, d: &Decision, idx: u16) -> Decision {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<Undo, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut log,
            &mut env,
            d.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision after apply, got {other:?}"),
        }
    }

    /// Passes through mulligans and stops on the first priority decision for `seat`
    /// in a turn `>= min_turn`.
    fn next_priority(&mut self, mut d: Decision, seat: u8, min_turn: u32) -> Decision {
        for _ in 0..2000 {
            if d.kind == DecisionKind::Priority && d.seat == seat && self.turn() >= min_turn {
                return d;
            }
            let pick = self
                .find_class(&d, class::PASS)
                .or_else(|| self.find_class(&d, class::KEEP))
                .unwrap_or(0);
            d = self.apply_idx(&d, pick);
        }
        panic!("priority for seat {seat} at turn >= {min_turn} not reached");
    }
}

/// Every non-±1/±1 P/T counter code agrees across `gx-front`, `gx-compile`,
/// and `gx-view` (CR 122.1a, 613.4c).
#[test]
fn pt_counter_codes_agree_across_crates() {
    for &(name, id, dp, dt) in view_ctr::PT_COUNTERS {
        assert_eq!(
            lower::counter::pt_code(i64::from(dp), i64::from(dt)),
            Some(id),
            "{name}"
        );
        let c = Counter::Pt(id);
        assert_eq!(m1_l25::counter_id(c), id, "{name}");
        assert_eq!(gx_compile::routine::counter::of(c), Ok(id), "{name}");
        assert_eq!(view_ctr::pt_delta(id), Some((dp, dt)), "{name}");
    }
    assert_eq!(lower::counter::pt_code(3, 3), None);
    assert!(gx_compile::routine::counter::of(Counter::Pt(0x00)).is_err());
    assert!(gx_compile::routine::counter::of(Counter::Pt(0x7F)).is_err());
}

/// CR 122.1a, 602.5b, 605.1a, 704.5f: the lowered + compiled `0/5` Defender
/// produces `{G}` during priority, drops toughness `5 -> 4 -> 3 -> 2 -> 1 -> 0`
/// across five turns, enforces once-per-turn, and dies to SBA at 0 toughness.
#[test]
fn priority_once_per_turn_and_sba_death() {
    let row = compile_barrier();
    assert_eq!((row.power, row.toughness), (0, 5));
    assert_eq!(row.abilities.len(), 1);
    let ab = &row.abilities[0];
    assert!(ab.mana, "should compile as a mana ability (CR 605.1a)");
    assert!(!ab.tap, "cost does not include tap");
    assert!(
        ab.legs.iter().any(|l| {
            l.kind == leg::ADD_COUNTERS_SELF && l.n == (1 | u16::from(MINUS_ZERO_MINUS_ONE) << 8)
        }),
        "ADD_COUNTERS_SELF leg for -0/-1: {:?}",
        ab.legs
    );
    assert!(
        ab.legs.iter().any(|l| l.kind == leg::ONCE_PER_TURN),
        "ONCE_PER_TURN leg: {:?}",
        ab.legs
    );

    let (mut w, slot) = World::new(0);
    assert_eq!(w.pt(slot), (0, 5));
    assert_eq!(w.pt_counters(slot), 0);

    let armed = gx_alloc::check::arm();
    let d0 = w.step_to_decision();
    let mut d = w.next_priority(d0, 0, 1);
    let mana_code = code(class::MANA, operand(slot, 0));

    for step_idx in 1..=5u32 {
        let turn = w.turn();
        let mana_idx = w
            .find_code(&d, mana_code)
            .unwrap_or_else(|| panic!("turn {turn}: mana ability must be listed"));
        d = w.apply_idx(&d, mana_idx);
        assert_eq!(d.kind, DecisionKind::Priority);
        assert_eq!(d.seat, 0);
        assert_eq!(w.green_pool(0), 1, "turn {turn}: added {{G}}");

        assert!(
            w.find_code(&d, mana_code).is_none(),
            "turn {turn}: once-per-turn cap must block second activation"
        );

        if step_idx < 5 {
            assert_eq!(w.pt_counters(slot), step_idx);
            assert_eq!(w.zone(slot), zone::battlefield(4));
            assert_eq!(w.pt(slot), (0, 5 - step_idx as i16));
            // Advance to the next turn so the once-per-turn limit resets (CR 602.5b).
            d = w.next_priority(d, 0, turn + 1);
        } else {
            // 5th -0/-1 counter lowered toughness to 0 -> died to SBA (CR 704.5f)
            // and counters ceased to exist on zone change (CR 122.2).
            assert_eq!(
                w.zone(slot),
                zone::graveyard(0),
                "0/0 creature must die to SBA immediately after mana ability"
            );
            assert_eq!(w.pt_counters(slot), 0);
        }
    }
    assert_eq!(armed.disarm(), 0);
}

/// CR 605.1a, 601.2g, 602.5b, 704.5f: `ADD_COUNTERS_SELF` counts in mana
/// potential so a `{G}` spell is legal with no lands, can be paid in the mana
/// window, enforces once-per-turn after payment, and kills the `0/1` creature
/// via SBA once the spell is on the stack.
#[test]
fn mana_payment_window_and_sba_after_cast() {
    let (mut w, slot) = World::new(0);
    let armed = gx_alloc::check::arm();
    let d0 = w.step_to_decision();
    let d = w.next_priority(d0, 0, 1);

    let cast_idx = w
        .find_class(&d, class::CAST)
        .expect("{G} spell must be castable via ADD_COUNTERS_SELF mana potential");

    let d_mana = w.apply_idx(&d, cast_idx);
    assert_eq!(d_mana.kind, DecisionKind::Choose);
    assert_eq!(d_mana.topic, Topic::Mana);
    assert_eq!(d_mana.seat, 0);

    let mana_code = code(class::MANA, operand(slot, 0));
    let mana_idx = w
        .find_code(&d_mana, mana_code)
        .expect("mana ability must be offered in payment window");

    let d_after = w.apply_idx(&d_mana, mana_idx);
    assert_eq!(d_after.kind, DecisionKind::Priority);
    assert_eq!(w.pt_counters(slot), 1);
    assert_eq!(w.pt(slot), (0, 4));
    assert_eq!(w.green_pool(0), 0, "{{G}} was spent to cast the spell");

    // Once-per-turn holds: neither the mana ability nor a second {G} spell is offered.
    assert!(w.find_code(&d_after, mana_code).is_none());
    assert!(
        w.find_class(&d_after, class::CAST).is_none(),
        "second {{G}} spell must not be castable once the per-turn limit is spent"
    );
    assert_eq!(armed.disarm(), 0);

    // Pre-loaded with 4 -0/-1 counters (0/1): activating in the mana window to
    // cast {G} drops toughness to 0 and sends it to the graveyard via SBA.
    let (mut w2, slot2) = World::new(4);
    assert_eq!(w2.pt(slot2), (0, 1));
    let armed2 = gx_alloc::check::arm();
    let d0 = w2.step_to_decision();
    let d = w2.next_priority(d0, 0, 1);
    let cast_idx = w2.find_class(&d, class::CAST).expect("castable at 0/1");
    let d_mana = w2.apply_idx(&d, cast_idx);
    assert_eq!(d_mana.kind, DecisionKind::Choose);
    assert_eq!(d_mana.topic, Topic::Mana);
    let mana_code2 = code(class::MANA, operand(slot2, 0));
    let mana_idx2 = w2
        .find_code(&d_mana, mana_code2)
        .expect("mana ability offered at 0/1");
    let _d_after = w2.apply_idx(&d_mana, mana_idx2);
    assert_eq!(
        w2.zone(slot2),
        zone::graveyard(0),
        "0/0 creature must die to SBA after spell casting completes"
    );
    assert_eq!(armed2.disarm(), 0);
}
