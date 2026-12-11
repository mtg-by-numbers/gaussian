//! End-to-end engine check for reinforce in any zone (CR 702.77a, 702.77b):
//! a card lowered from `Mechanic::Reinforce` carries `Scoped.reinforce` into
//! `AbilityRow.zone` (`HAND | REINFORCE`), so `cycling::printed_mask` sets
//! `atom::printed::REINFORCE` for `Program::printed_abilities`. Filters using
//! `atom::PRINTED` match that card in library, hand, graveyard, battlefield,
//! and exile (and never a plain or cycling-only card), while hand activation
//! still admits the `HAND | REINFORCE` row only from hand and does not mark
//! its discard as cycling.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_compile::cycling::{self, CYCLING, HAND, REINFORCE};
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, AbilityRow, Row, types};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, activate, apply, cast, step};
use gx_core::exec::{Context, Exec, Routine, Work as ExecWork};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::{json, lower, ogram::FaceRec};
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, atom, cmp, patch, sig};
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::op::{Ctx as OpCtx, assemble};
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::{Event, EventKind as K, emit, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const CARD_REINFORCE: u16 = 1;
const CARD_CYCLING: u16 = 2;
const CARD_PLAIN: u16 = 3;
const CARD_SEARCH: u16 = 4;

const SEARCH_R: u16 = 10;
const ABILITY_R: u16 = 11;

struct Log(Box<[Event; 4096]>, usize);

impl Log {
    fn new() -> Self {
        Self(Box::new([Event::ZERO; 4096]), 0)
    }
    fn events(&self) -> &[Event] {
        &self.0[..self.1.min(self.0.len())]
    }
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.0.get_mut(self.1) {
            *e = *ev;
        }
        self.1 += 1;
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

fn compile_reinforce_row() -> Row {
    let v = json::parse(
        br#"{
            "characteristics": {
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{"Generic": 1}, {"Color": "White"}],
                "power_toughness": [1, 1]
            },
            "abilities": [{
                "kind": "Mechanic",
                "args": {
                    "mechanic": "Reinforce",
                    "amount": {"kind": "Constant", "args": 2},
                    "cost": {"parts": [{"Mana": [{"Generic": 1}]}]},
                    "filter": null
                }
            }]
        }"#,
    )
    .expect("valid json");
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000001".into(),
        name: "Stub Reinforcer".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: v,
    };
    let card = lower::lower(&rec).expect("reinforce lowers");
    layout::compile(&card, &Subtypes::default()).expect("reinforce compiles")
}

fn printed_filter(mask: u8, zone: Option<u32>) -> Filter {
    let mut f = Filter::ANY;
    if let Some(z) = zone {
        let bit = 1u128 << (sig::ZONE + z);
        f.clauses[0] = Clause {
            mask: bit,
            want: bit,
            patch: patch::NONE,
        };
        f.n = 1;
    }
    f.atoms[0] = Atom {
        kind: atom::PRINTED,
        cmp: cmp::EQ,
        value: i16::from(mask),
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn ops(text: &str) -> Vec<Instr> {
    let mut out = vec![Instr::ZERO; 32];
    let n = assemble(text, &mut out).expect("assembles");
    out.truncate(n + 1);
    out
}

struct Book {
    reinforce_ab: AbilityRow,
    reinforce_printed: u8,
    reinforce_hand: u8,
    cycling_printed: u8,
    search_ops: Vec<Instr>,
    search_consts: Vec<u32>,
}

impl Book {
    fn new() -> Self {
        let row = compile_reinforce_row();
        assert_eq!(row.abilities.len(), 1);
        assert_eq!(row.abilities[0].zone, HAND | REINFORCE);
        let reinforce_printed = cycling::printed_mask(&row.abilities);
        let reinforce_hand = cycling::hand_mask(&row.abilities);
        let reinforce_ab = row.abilities.into_iter().next().unwrap();

        let mut cyc_ab = reinforce_ab.clone();
        cyc_ab.zone = HAND | CYCLING;
        let cycling_printed = cycling::printed_mask(&[cyc_ab]);

        let search_filter = printed_filter(atom::printed::REINFORCE, Some(0));
        let mut search_consts = vec![0u32; search_filter.words()];
        search_filter.encode(&mut search_consts);
        let search_ops = ops(
            "LOAD r0, #1\nSEARCH r0, #0, ctx.controller\nMOVE_SET s0, #1, #0\nSHUFFLE ctx.controller\nRET",
        );

        Self {
            reinforce_ab,
            reinforce_printed,
            reinforce_hand,
            cycling_printed,
            search_ops,
            search_consts,
        }
    }

    fn search_spell(&self) -> Spell<'_> {
        Spell {
            timing: Timing::Instant,
            ops: &self.search_ops,
            consts: &self.search_consts,
            regs: 2 | 1 << 4,
            routine: SEARCH_R,
            ..Spell::EMPTY
        }
    }

    fn reinforce_ability(&self) -> Ability<'_> {
        Ability {
            any_player: self.reinforce_ab.any_player,
            cost: self.reinforce_ab.cost,
            tap: self.reinforce_ab.tap,
            mana: self.reinforce_ab.mana,
            effect: Spell {
                ops: &self.reinforce_ab.ops,
                consts: &self.reinforce_ab.words,
                regs: self.reinforce_ab.regs,
                targets: &self.reinforce_ab.targets,
                timing: Timing::Instant,
                routine: ABILITY_R,
                ..Spell::EMPTY
            },
            costs: &self.reinforce_ab.legs,
            identity: self.reinforce_ab.identity,
            zone: self.reinforce_ab.zone,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            CARD_SEARCH => Face {
                types: types::INSTANT,
                ..Face::default()
            },
            _ => Face {
                types: types::CREATURE,
                power: 1,
                toughness: 1,
                ..Face::default()
            },
        }
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == CARD_SEARCH).then(|| self.search_spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SEARCH_R).then(|| self.search_spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == CARD_REINFORCE && i == 0).then(|| self.reinforce_ability())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == ABILITY_R).then(|| self.reinforce_ability())
    }
    fn has_hand_abilities(&self) -> bool {
        true
    }
    fn hand_abilities(&self, card: u16, _: u8) -> u8 {
        if card == CARD_REINFORCE {
            self.reinforce_hand
        } else {
            0
        }
    }
    fn printed_abilities(&self, card: u16, _: u8) -> u8 {
        match card {
            CARD_REINFORCE => self.reinforce_printed,
            CARD_CYCLING => self.cycling_printed,
            _ => 0,
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(Book::new);

const PLAIN_DECK: [u16; 16] = [CARD_PLAIN; 16];

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u16,
}

impl W {
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log::new(),
            next: 400,
        };
        let decks: [&[u16]; 4] = [&PLAIN_DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        match d {
            Outcome::Decision(d) => (w, d),
            other => panic!("expected priority decision, got {other:?}"),
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, Log, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx =
            Ctx::<J, Log, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<J, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<J, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        );
        assert_eq!(armed.disarm(), 0, "apply allocated");
        o.unwrap()
    }

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return Outcome::Decision(d);
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            (0..u32::from(count))
                .map(|i| legal::nth(cx, f, kind, i).unwrap())
                .collect()
        })
    }

    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = emit::<J, Log, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        r
    }

    fn add_mana(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        let ev = Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(key, n));
        emit::<J, Log, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn run_count(&mut self, filter: &Filter) -> u32 {
        let mut consts = [0u32; MAX_WORDS];
        assert_ne!(filter.encode(&mut consts), 0);
        let mut code = [Instr::ZERO; 4];
        let n = assemble("COUNT r0, #0\nRET", &mut code).unwrap() + 1;
        let routine = Routine {
            ops: &code[..n],
            consts: &consts,
        };
        let armed = gx_alloc::check::arm();
        let mut srng = StoreRng;
        let mut xr = StoreRng;
        let mut ctx = Context::seats(0, 0);
        ctx.slots[OpCtx::Source as usize] = 0;
        let mut env = Env::new(&mut srng, &*BOOK, &mut *self.x);
        let mut ex = Exec::new(ctx, ExecWork::from_env(&mut env));
        ex.run::<J, _, _, _>(&mut *self.g, &mut *self.d, &mut self.log, &mut xr, &routine, 64)
            .unwrap();
        assert_eq!(armed.disarm(), 0, "count allocated");
        ex.regs.r[0]
    }
}

/// CR 702.77b: a card with reinforce has that ability in every zone (library,
/// hand, graveyard, battlefield, exile). `COUNT` and library `SEARCH` match
/// only the reinforce card for `REINFORCE`, and both reinforce and cycling for
/// `CYCLING | REINFORCE`; a plain card matches neither.
#[test]
fn reinforce_card_is_found_by_printed_filter_in_every_zone() {
    let (mut w, d0) = W::new(7);
    let next_seat = (d0.seat + 1) % 4;
    let s = usize::from(next_seat);
    // Zone codes match `gx_ir::filter::Zone`: 0 library, 1 hand, 2 battlefield,
    // 3 graveyard, 5 exile. Place distinct reinforce counts (1..=5) per zone so
    // each zone query proves it reads its own zone.
    let zones = [
        (0u32, zone::library(s), 1u32),
        (1, zone::hand(s), 2),
        (2, zone::battlefield(n4::N), 3),
        (3, zone::graveyard(s), 4),
        (5, zone::exile(n4::N), 5),
    ];

    let mut lib_reinforce_slot = 0u16;
    for &(zcode, z, want_r) in &zones {
        for i in 0..want_r {
            let r = w.put(CARD_REINFORCE, next_seat, z);
            if zcode == 0 && i == 0 {
                lib_reinforce_slot = r.slot;
            }
        }
        w.put(CARD_CYCLING, next_seat, z);
        w.put(CARD_PLAIN, next_seat, z);
    }

    for &(zcode, _, want_r) in &zones {
        assert_eq!(
            w.run_count(&printed_filter(atom::printed::REINFORCE, Some(zcode))),
            want_r,
            "zone {zcode} has {want_r} reinforce card(s)"
        );
        assert_eq!(
            w.run_count(&printed_filter(
                atom::printed::CYCLING | atom::printed::REINFORCE,
                Some(zcode),
            )),
            want_r + 1,
            "zone {zcode} has {want_r} reinforce + 1 cycling card(s)"
        );
    }

    // Cast the search spell on the next priority window and verify library
    // SEARCH offers only the reinforce card.
    let search = w.put(CARD_SEARCH, next_seat, zone::hand(s));
    let Outcome::Decision(d) = w.apply(&d0, 0) else {
        panic!("expected priority decision");
    };
    assert_eq!(d.seat, next_seat);
    let opts = w.list(&d);
    let cast_idx = opts
        .iter()
        .position(|&c| class_of(c) == class::CAST && cast::split(arg_of(c)).0 == search.slot)
        .expect("search spell is castable") as u16;
    let o = w.apply(&d, cast_idx);
    let o = w.until(o, |_, d| d.kind == DecisionKind::Choose);
    let Outcome::Decision(choose) = o else {
        panic!("expected library choose decision");
    };
    let offered: Vec<u32> = w
        .list(&choose)
        .into_iter()
        .filter(|&c| class_of(c) == class::CHOOSE)
        .map(arg_of)
        .collect();
    assert_eq!(
        offered,
        vec![u32::from(lib_reinforce_slot)],
        "library search offers only the reinforce card"
    );
    let pick_idx = w
        .list(&choose)
        .iter()
        .position(|&c| class_of(c) == class::CHOOSE && arg_of(c) == u32::from(lib_reinforce_slot))
        .unwrap() as u16;
    let _ = w.apply(&choose, pick_idx);
    assert_eq!(
        w.g.slots[usize::from(lib_reinforce_slot)].zone,
        zone::hand(s),
        "found reinforce card moved to hand"
    );
}

/// CR 702.77a, 113.6b: a compiled reinforce ability (`zone == HAND | REINFORCE`)
/// is activatable from hand (not from battlefield or graveyard), and its
/// discard cost does not set `emit::CYCLED`.
#[test]
fn reinforce_hand_ability_works_only_from_hand_with_reinforce_zone_bit() {
    let (mut w, d0) = W::new(11);
    let next_seat = (d0.seat + 1) % 4;
    let s = usize::from(next_seat);
    let bf = zone::battlefield(n4::N);

    let in_hand = w.put(CARD_REINFORCE, next_seat, zone::hand(s));
    let _target = w.put(CARD_PLAIN, next_seat, bf);
    let _on_bf = w.put(CARD_REINFORCE, next_seat, bf);
    let _in_gy = w.put(CARD_REINFORCE, next_seat, zone::graveyard(s));
    // Give the seat {1} colourless mana to pay the reinforce cost.
    w.add_mana(next_seat, 1);

    let Outcome::Decision(d) = w.apply(&d0, 0) else {
        panic!("expected priority decision");
    };
    assert_eq!(d.seat, next_seat);
    let opts = w.list(&d);
    let want_act = legal::code(class::ACTIVATE, activate::operand(in_hand.slot, 0));
    let activations: Vec<u32> = opts
        .iter()
        .copied()
        .filter(|&c| class_of(c) == class::ACTIVATE)
        .collect();
    assert_eq!(
        activations,
        vec![want_act],
        "reinforce is offered from hand only, not battlefield or graveyard"
    );

    let act_idx = opts.iter().position(|&c| c == want_act).unwrap() as u16;
    let mut o = w.apply(&d, act_idx);
    // Pick target and discard cost until priority returns.
    loop {
        let Outcome::Decision(dec) = o else {
            panic!("unexpected outcome: {o:?}");
        };
        if dec.kind == DecisionKind::Priority {
            break;
        }
        let choices = w.list(&dec);
        let idx = choices
            .iter()
            .position(|&c| class_of(c) != class::DONE)
            .unwrap_or(0) as u16;
        o = w.apply(&dec, idx);
    }

    assert_eq!(
        w.g.slots[usize::from(in_hand.slot)].zone,
        zone::graveyard(s)
    );
    let discards: Vec<&Event> = w
        .log
        .events()
        .iter()
        .filter(|e| {
            e.event_kind() == Some(K::ZoneMove)
                && ObjRef::from_u32(e.a).slot == in_hand.slot
                && e.cause == Cause::Discard as u8
        })
        .collect();
    assert_eq!(discards.len(), 1, "one discard event for reinforce card");
    assert_eq!(
        discards[0].flags() & gx_state::event::emit::CYCLED,
        0,
        "reinforce discard must not set emit::CYCLED"
    );
}
