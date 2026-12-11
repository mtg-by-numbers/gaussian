//! Runtime execution of `Library::ExileTop { player, n }` (CR 401.1, 406.1,
//! 406.2, 406.3, 608.2c, 614.1a, 107.1b) compiled via `gx-compile` and run
//! through `gx-core` `step`/`apply`, armed for zero allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{CREATURE, LAND};
use gx_compile::routine::{self, Compiled};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Effect, Players, Target as IrTarget, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::library::Library;
use gx_ir::value::Value;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 11;
const SPELL_CARD: u16 = 1;
const STUB_LAND: u16 = 2;
const BEAR_MV2: u16 = 3;
const BEAST_MV3: u16 = 4;
const DECK: [u16; 16] = [SPELL_CARD; 16];

struct Book {
    ops: Vec<Op>,
    consts: Vec<u32>,
    regs: u8,
    targets: &'static [Target],
}

impl Book {
    fn from_compiled(c: Compiled, targets: &'static [Target]) -> Self {
        Self { ops: c.ops, consts: c.words, regs: c.regs, targets }
    }
    fn from_asm(text: &str) -> Self {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self { ops: ops[..n].to_vec(), consts: Vec::new(), regs: 0x18, targets: &[] }
    }
    fn spell_of(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops,
            consts: &self.consts,
            regs: self.regs,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            STUB_LAND => Face { types: LAND, ..Face::default() },
            BEAR_MV2 => Face { types: CREATURE, mana_value: 2, power: 2, toughness: 2, ..Face::default() },
            BEAST_MV3 => Face { types: CREATURE, mana_value: 3, power: 3, toughness: 3, ..Face::default() },
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == SPELL_CARD).then(|| self.spell_of())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell_of())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next_slot: u32,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            next_slot: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(9));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(cx, &Setup { decks: &decks, life: 20, format: 0 }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn add_mana(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(mana::key(0, 3, mana::GENERIC), 1));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn put(&mut self, card: u16, seat: u8, z: u8, pos: Pos) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, pack_dest(z, pos), Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }

    fn library(&self, seat: usize) -> Vec<u16> {
        zone::segment(&self.g.order, &self.g.zones, &n4::ZONE_HEADER_IDX, zone::library(seat)).to_vec()
    }

    fn until_cast(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o = step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { panic!("{o:?}") };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 { return d; }
                for s in 0..4 { self.add_mana(s); }
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    fn cast_and_resolve(&mut self, d: &Decision, target_pick: u16) {
        let mut o = self.apply(d, 1);
        for _ in 0..64 {
            let Outcome::Decision(next) = o else { panic!("{o:?}") };
            if next.kind == DecisionKind::Priority && self.g.zones[zone::stack(4) as usize].len == 0 {
                return;
            }
            let pick = if next.kind == DecisionKind::Choose { target_pick } else { 0 };
            o = self.apply(&next, pick);
        }
        panic!("resolution never ended");
    }
}

fn compile_body(targets: Vec<IrTarget>, effects: Vec<Effect>) -> Compiled {
    routine::compile(&Body { targets, effects, ..Default::default() }, &Subtypes::default()).expect("compiles")
}

fn exile_top(player: PlayerRef, n: Value) -> Effect {
    Effect::Library(Box::new(Library::ExileTop { player, n }))
}

/// CR 401.1, 406.1, 406.2, 406.3: exiling the top 3 cards moves those exact
/// cards to face-up exile and leaves the rest of the library in order.
#[test]
fn exile_top_moves_top_cards_face_up_and_preserves_rest() {
    let c = compile_body(Vec::new(), vec![exile_top(PlayerRef::You, Value::Fixed(3))]);
    let mut w = World::new(Book::from_compiled(c, &[]));
    let d = w.until_cast();
    let caster = d.seat as usize;
    let before = w.library(caster);
    assert!(before.len() >= 5);
    let armed = gx_alloc::check::arm();
    w.cast_and_resolve(&d, 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.library(caster), before[3..], "rest of library intact");
    for &si in &before[..3] {
        let sl = &w.g.slots[si as usize];
        assert_eq!(sl.zone, zone::exile(4), "slot {si} exiled");
        assert_eq!(sl.status & status::FACE_DOWN, 0, "CR 406.3: face up");
    }
}

/// CR 401.1, 406.1, 115.1: targeting another player exiles the top N cards of
/// that player's library without touching the caster's library.
#[test]
fn exile_top_target_player_exiles_that_players_library() {
    const ONE_PLAYER: [Target; 1] = [Target::plain(0, 0, true)];
    let c = compile_body(
        vec![IrTarget { kind: TargetKind::Player, filter: Filter::Any, players: Players::All }],
        vec![exile_top(PlayerRef::Target(0), Value::Fixed(2))],
    );
    let mut w = World::new(Book::from_compiled(c, &ONE_PLAYER));
    let d = w.until_cast();
    let caster = d.seat as usize;
    let target_seat = (caster + 1) % 4;
    let caster_before = w.library(caster);
    let target_before = w.library(target_seat);
    let armed = gx_alloc::check::arm();
    w.cast_and_resolve(&d, target_seat as u16);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.library(caster), caster_before, "caster library untouched");
    assert_eq!(w.library(target_seat), target_before[2..], "target's top 2 exiled");
    for &si in &target_before[..2] {
        assert_eq!(w.g.slots[si as usize].zone, zone::exile(4));
    }
}

/// Exiling more cards than the library holds exiles the whole library; exiling
/// 0 cards moves nothing.
#[test]
fn exile_top_clamps_to_library_size_and_handles_zero() {
    let zero = compile_body(Vec::new(), vec![exile_top(PlayerRef::You, Value::Fixed(0))]);
    let mut wz = World::new(Book::from_compiled(zero, &[]));
    let dz = wz.until_cast();
    let seat_z = dz.seat as usize;
    let before_z = wz.library(seat_z);
    let armed = gx_alloc::check::arm();
    wz.cast_and_resolve(&dz, 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(wz.library(seat_z), before_z, "0 exiles nothing");

    let all = compile_body(
        Vec::new(),
        vec![
            exile_top(PlayerRef::You, Value::Fixed(100)),
            Effect::LoseLife(PlayerSet::One(PlayerRef::You), Value::Count(Box::new(ObjSet::Moved(0)))),
        ],
    );
    let mut wa = World::new(Book::from_compiled(all, &[]));
    let da = wa.until_cast();
    let seat_a = da.seat as usize;
    let before_a = wa.library(seat_a);
    let life_a = wa.g.seats[seat_a].life;
    let armed = gx_alloc::check::arm();
    wa.cast_and_resolve(&da, 0);
    assert_eq!(armed.disarm(), 0);
    assert!(wa.library(seat_a).is_empty(), "entire library exiled");
    for &si in &before_a {
        assert_eq!(wa.g.slots[si as usize].zone, zone::exile(4));
    }
    assert_eq!(wa.g.seats[seat_a].life, life_a - before_a.len() as i32);
}

/// CR 608.2c, 400.7j: result tracking counts cards exiled this way, counts
/// filtered creature cards exiled this way, and sums their mana values.
#[test]
fn exile_top_tracks_moved_count_filtered_count_and_mana_value() {
    let c = compile_body(
        Vec::new(),
        vec![
            exile_top(PlayerRef::You, Value::Fixed(3)),
            Effect::LoseLife(
                PlayerSet::One(PlayerRef::You),
                Value::Count(Box::new(ObjSet::MovedWhere(0, Box::new(Filter::Type(CardType::Creature))))),
            ),
            Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Expr(Box::new(Expr::Sum(Prop::ManaValue, ObjSet::Moved(0)))),
            ),
        ],
    );
    let mut w = World::new(Book::from_compiled(c, &[]));
    let d = w.until_cast();
    let caster = d.seat;
    let lib = zone::library(usize::from(caster));
    for card in [STUB_LAND, BEAR_MV2, BEAST_MV3] {
        w.put(card, caster, lib, Pos::Top);
    }
    let life = w.g.seats[caster as usize].life;
    let armed = gx_alloc::check::arm();
    w.cast_and_resolve(&d, 0);
    assert_eq!(armed.disarm(), 0);
    // -2 life (2 creatures) + 5 life (MV 3 + 2 + 0) = +3 life.
    assert_eq!(w.g.seats[caster as usize].life, life + 3);
}

/// CR 614.1a, 400.7j: when a replacement effect prevents exiling, cards stay in
/// the library and `Moved(0)` counts 0 cards exiled this way.
#[test]
fn exile_top_replacement_drops_prevented_cards_from_result_set() {
    let c = compile_body(
        Vec::new(),
        vec![
            exile_top(PlayerRef::You, Value::Fixed(3)),
            Effect::LoseLife(PlayerSet::One(PlayerRef::You), Value::Count(Box::new(ObjSet::Moved(0)))),
        ],
    );
    let mut w = World::new(Book::from_compiled(c, &[]));
    w.put(stub::CANT_EXILE, 0, zone::battlefield(4), Pos::Bottom);
    let d = w.until_cast();
    let caster = d.seat as usize;
    let before = w.library(caster);
    let life = w.g.seats[caster].life;
    let armed = gx_alloc::check::arm();
    w.cast_and_resolve(&d, 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.library(caster), before, "CANT_EXILE kept cards in library");
    assert_eq!(w.g.seats[caster].life, life, "0 cards exiled this way");
}

/// CR 107.1b, 608.2b: `TAKE_TOP` with a negative count or a dead operand clears
/// the set register and takes nothing (never treating negative bits as bottom).
#[test]
fn take_top_negative_count_and_dead_operand_leave_set_empty() {
    let text = "\
TAKE_TOP s0, ctx.controller, #2
LOAD r1, #0
SUB r1, r1, #1
TAKE_TOP s0, ctx.controller, r1
COUNT_SET r2, s0, #0
LOSE_LIFE ctx.controller, r2
TAKE_TOP s0, ctx.controller, #2
DRAWN r3
TAKE_TOP s0, r3, #2
COUNT_SET r4, s0, #0
LOSE_LIFE ctx.controller, r4
RET";
    let mut w = World::new(Book::from_asm(text));
    let d = w.until_cast();
    let caster = d.seat as usize;
    let life = w.g.seats[caster].life;
    let armed = gx_alloc::check::arm();
    w.cast_and_resolve(&d, 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[caster].life, life);
}
