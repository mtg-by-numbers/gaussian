//! Compiled `Effect::Sacrifice` with `CHOOSE_OBJ` (CR 608.2b, 109.5):
//!
//! 1. When a multi-target spell's sacrifice target becomes illegal before
//!    resolution (dead player register), `CHOOSE_OBJ` skips cleanly (clearing
//!    its set register so the following `MOVE_SET` is a no-op) while legal
//!    targets still resolve (CR 608.2b).
//! 2. `Filter::Owner(Relation::You)`, `Filter::Controller(Relation::Opponent)`
//!    and `Filter::Controller(Relation::You)` inside `CHOOSE_OBJ` bind "you"
//!    to the spell's controller (`ctx.controller`, CR 109.5), while each
//!    chooser is restricted to permanents they control.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{CREATURE, INSTANT};
use gx_compile::routine::{self, Compiled};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_ir::effect::{Body, Effect, Players, Target as IrTarget, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::Event;
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const CARD_FILLER: u16 = 1;
const CARD_SPELL: u16 = 2;
const CARD_HOUND: u16 = 3;
const ROUTINE: u16 = 11;

const PLAYER_TARGET: Target = Target {
    zones: 0,
    types: 0,
    players: true,
    filter: ProgFilter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
};

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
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

struct Book {
    ops: Vec<Op>,
    consts: Vec<u32>,
    regs: u8,
    targets: Vec<Target>,
}

impl Book {
    fn from_compiled(c: Compiled, n_player_targets: usize) -> Self {
        Self {
            ops: c.ops,
            consts: c.words,
            regs: c.regs,
            targets: vec![PLAYER_TARGET; n_player_targets],
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            targets: &self.targets,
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
            CARD_HOUND => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: 10,
                ..Face::default()
            },
            CARD_SPELL => Face {
                types: INSTANT,
                name: 11,
                ..Face::default()
            },
            _ => Face {
                types: 0,
                name: u32::from(card),
                ..Face::default()
            },
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == CARD_SPELL).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let deck = [CARD_FILLER; 16];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn free_slot(&self) -> u16 {
        self.g
            .slots
            .iter()
            .position(|s| s.zone == zone::NONE)
            .expect("free slot") as u16
    }

    fn create_in(&mut self, card: u16, z: u8, owner: u8, ctl: u8) -> ObjRef {
        let slot = self.free_slot();
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(ctl);
        o
    }

    fn step_armed(&mut self) -> Outcome {
        let _armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }

    fn apply_armed(&mut self, d: &Decision, i: u16) -> Outcome {
        let _armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .unwrap()
    }

    fn concede_armed(&mut self, seat: u8) {
        let _armed = gx_alloc::check::arm();
        self.with(|cx| {
            game::leave(cx, 1 << seat).unwrap();
        });
    }

    fn find(&self, d: &Decision, want: u32) -> Option<u16> {
        self.x.legal[..d.count as usize]
            .iter()
            .position(|&c| c == want)
            .map(|i| i as u16)
    }

    fn offered(&self, d: &Decision) -> Vec<u32> {
        self.x.legal[..d.count as usize].to_vec()
    }

    /// Steps until seat 0 gets priority with `spell` castable.
    fn until_castable(&mut self, spell: ObjRef) -> (Decision, u16) {
        let want = code(
            class::CAST,
            gx_core::control::cast::operand(spell.slot, 0, 0),
        );
        let mut o = self.step_armed();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("unexpected outcome: {o:?}");
            };
            if d.kind == DecisionKind::Priority
                && d.seat == 0
                && let Some(i) = self.find(&d, want)
            {
                return (d, i);
            }
            o = self.apply_armed(&d, 0);
        }
        panic!("spell never castable");
    }

    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }
}

fn creature_set(extra: Option<Filter>) -> ObjSet {
    let mut parts = vec![Filter::Permanent, Filter::Type(CardType::Creature)];
    if let Some(f) = extra {
        parts.push(f);
    }
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(parts),
    }
}

fn player_target() -> IrTarget {
    IrTarget {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    }
}

/// CR 608.2b: a compiled two-target spell makes target 0 lose 2 life and target 1
/// sacrifice a creature. Target 1 concedes before resolution so `r1` is dead while
/// `r0` stays legal: target 0 still loses 2 life and `CHOOSE_OBJ` skips `r1`.
#[test]
fn choose_obj_skips_dead_player_target_from_compiled_sacrifice() {
    let body = Body {
        targets: vec![player_target(), player_target()],
        effects: vec![
            Effect::LoseLife(PlayerSet::One(PlayerRef::Target(0)), Value::Fixed(2)),
            Effect::Sacrifice {
                players: PlayerSet::One(PlayerRef::Target(1)),
                set: creature_set(None),
                one: true,
            },
        ],
        ..Default::default()
    };
    let compiled = routine::compile(&body, &Subtypes::default()).expect("compiles");
    let mut w = World::new(Book::from_compiled(compiled, 2));
    let spell = w.create_in(CARD_SPELL, zone::hand(0), 0, 0);
    let _p1_creature = w.create_in(CARD_HOUND, zone::battlefield(4), 1, 1);
    let _p2_creature = w.create_in(CARD_HOUND, zone::battlefield(4), 2, 2);

    let (d, cast_idx) = w.until_castable(spell);
    let Outcome::Decision(t0) = w.apply_armed(&d, cast_idx) else {
        panic!("expected target 0 choice");
    };
    assert_eq!(t0.kind, DecisionKind::Choose);
    let p1_idx = w.find(&t0, code(class::CHOOSE, 1)).expect("seat 1 legal");
    let Outcome::Decision(t1) = w.apply_armed(&t0, p1_idx) else {
        panic!("expected target 1 choice");
    };
    assert_eq!(t1.kind, DecisionKind::Choose);
    let p2_idx = w.find(&t1, code(class::CHOOSE, 2)).expect("seat 2 legal");
    let Outcome::Decision(after_cast) = w.apply_armed(&t1, p2_idx) else {
        panic!("expected priority after cast");
    };
    assert_eq!(after_cast.kind, DecisionKind::Priority);
    assert_eq!(after_cast.seat, 0);

    // Seat 2 concedes while the spell is on the stack: target 1 becomes illegal.
    w.concede_armed(2);

    // Remaining seats (0, 1, 3) pass so the spell resolves.
    let mut o = w.step_armed();
    for expected_seat in [0u8, 1, 3] {
        let Outcome::Decision(p) = o else {
            panic!("expected priority for seat {expected_seat}: {o:?}");
        };
        assert_eq!(p.kind, DecisionKind::Priority);
        assert_eq!(p.seat, expected_seat);
        let pass = w.find(&p, code(class::PASS, 0)).expect("pass offered");
        o = w.apply_armed(&p, pass);
    }

    let Outcome::Decision(done) = o else {
        panic!("expected priority after resolution: {o:?}");
    };
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(w.g.seats[1].life, 38, "live target 0 lost 2 life");
    assert_eq!(
        w.zone_of(spell),
        zone::graveyard(0),
        "spell resolved to graveyard"
    );
}

/// CR 608.2b: when `s0` already holds a live permanent from an earlier op in
/// the same routine and `CHOOSE_OBJ r0, #0, r1` skips on a dead register `r1`,
/// `s0` is cleared so a following `MOVE_SET s0, #3, #2` is a no-op.
#[test]
fn choose_obj_dead_register_clears_prior_set_contents() {
    let mut ops = [Op::ZERO; 8];
    let text = "SET_ADD s0, r0, #0\nCHOOSE_OBJ r0, #0, r1\nMOVE_SET s0, #3, #2\nRET";
    let n = assemble(text, &mut ops).expect("assembles") + 1;
    let book = Book {
        ops: ops[..n].to_vec(),
        consts: vec![0; gx_prog::filter::MAX_WORDS],
        regs: (1 << 4) | 2,
        targets: vec![
            Target {
                zones: 1 << 2,
                types: CREATURE,
                players: false,
                filter: ProgFilter::ANY,
                gift_only: false,
                kicked_only: false,
                unkicked_only: false,
            },
            PLAYER_TARGET,
        ],
    };
    let mut w = World::new(book);
    let spell = w.create_in(CARD_SPELL, zone::hand(0), 0, 0);
    let bystander = w.create_in(CARD_HOUND, zone::battlefield(4), 1, 1);

    let (d, cast_idx) = w.until_castable(spell);
    let Outcome::Decision(t0) = w.apply_armed(&d, cast_idx) else {
        panic!("expected target 0 choice");
    };
    let c_idx = w
        .find(
            &t0,
            code(class::CHOOSE, OBJECT_BASE + u32::from(bystander.slot)),
        )
        .expect("bystander legal");
    let Outcome::Decision(t1) = w.apply_armed(&t0, c_idx) else {
        panic!("expected target 1 choice");
    };
    let p2_idx = w.find(&t1, code(class::CHOOSE, 2)).expect("seat 2 legal");
    let Outcome::Decision(_) = w.apply_armed(&t1, p2_idx) else {
        panic!("expected priority after cast");
    };

    // Seat 2 concedes -> r1 is dead, r0 (bystander) is still live.
    w.concede_armed(2);
    let mut o = w.step_armed();
    for _ in 0..3 {
        let Outcome::Decision(p) = o else {
            panic!("expected priority: {o:?}");
        };
        let pass = w.find(&p, code(class::PASS, 0)).expect("pass offered");
        o = w.apply_armed(&p, pass);
    }

    let Outcome::Decision(done) = o else {
        panic!("expected priority after resolution: {o:?}");
    };
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(
        w.zone_of(bystander),
        zone::battlefield(4),
        "bystander in prior s0 must not be sacrificed when CHOOSE_OBJ skipped"
    );
}

/// Casts a single-player-target compiled sacrifice spell from seat 0 targeting
/// seat 1, passes priority around all four seats, and returns the outcome right
/// as the spell resolves.
fn resolve_targeted_sacrifice(w: &mut World, spell: ObjRef, target_seat: u8) -> Outcome {
    let (d, cast_idx) = w.until_castable(spell);
    let Outcome::Decision(t0) = w.apply_armed(&d, cast_idx) else {
        panic!("expected target choice");
    };
    let s_idx = w
        .find(&t0, code(class::CHOOSE, u32::from(target_seat)))
        .expect("target seat legal");
    let mut o = w.apply_armed(&t0, s_idx);
    for _ in 0..4 {
        let Outcome::Decision(p) = o else {
            panic!("expected priority: {o:?}");
        };
        assert_eq!(p.kind, DecisionKind::Priority);
        let pass = w.find(&p, code(class::PASS, 0)).expect("pass offered");
        o = w.apply_armed(&p, pass);
    }
    o
}

/// CR 109.5: `Filter::Owner(Relation::You)` in `Effect::Sacrifice` tests
/// ownership against the spell's controller (`ctx.controller`), not against
/// the choosing player. When seat 1 controls both a creature owned by seat 0
/// and a creature owned by seat 1, only seat 0's creature is offered.
#[test]
fn choose_obj_owner_you_binds_to_spell_controller() {
    let body = Body {
        targets: vec![player_target()],
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::Target(0)),
            set: creature_set(Some(Filter::Owner(Relation::You))),
            one: true,
        }],
        ..Default::default()
    };
    let compiled = routine::compile(&body, &Subtypes::default()).expect("compiles");
    let mut w = World::new(Book::from_compiled(compiled, 1));
    let spell = w.create_in(CARD_SPELL, zone::hand(0), 0, 0);
    // Seat 1 controls both: one owned by seat 0 ("you"), one owned by seat 1.
    let owned_by_p0 = w.create_in(CARD_HOUND, zone::battlefield(4), 0, 1);
    let owned_by_p1 = w.create_in(CARD_HOUND, zone::battlefield(4), 1, 1);

    let Outcome::Decision(ch) = resolve_targeted_sacrifice(&mut w, spell, 1) else {
        panic!("expected choose decision for seat 1");
    };
    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.seat, 1);
    let offered = w.offered(&ch);
    assert_eq!(
        offered,
        vec![code(
            class::CHOOSE,
            OBJECT_BASE + u32::from(owned_by_p0.slot)
        )],
        "only the creature owned by ctx.controller (seat 0) may be offered"
    );

    let Outcome::Decision(after) = w.apply_armed(&ch, 0) else {
        panic!("expected priority after choice");
    };
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.zone_of(owned_by_p0), zone::graveyard(0));
    assert_eq!(w.zone_of(owned_by_p1), zone::battlefield(4));
}

/// CR 109.5: `Filter::Controller(Relation::Opponent)` and
/// `Filter::Controller(Relation::You)` in `Effect::Sacrifice` test the
/// permanent's controller against `ctx.controller` (seat 0), not against the
/// permanent's own controller (seat 1).
#[test]
fn choose_obj_controller_relations_bind_to_spell_controller() {
    // 1. Controller(Relation::Opponent): seat 1 is seat 0's opponent, so seat 1
    //    must choose among its creatures.
    let opp_body = Body {
        targets: vec![player_target()],
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::Target(0)),
            set: creature_set(Some(Filter::Controller(Relation::Opponent))),
            one: true,
        }],
        ..Default::default()
    };
    let compiled = routine::compile(&opp_body, &Subtypes::default()).expect("compiles");
    let mut w = World::new(Book::from_compiled(compiled, 1));
    let spell = w.create_in(CARD_SPELL, zone::hand(0), 0, 0);
    let foe_hound = w.create_in(CARD_HOUND, zone::battlefield(4), 1, 1);

    let Outcome::Decision(ch) = resolve_targeted_sacrifice(&mut w, spell, 1) else {
        panic!("expected choose decision for seat 1");
    };
    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.seat, 1);
    assert_eq!(
        w.offered(&ch),
        vec![code(class::CHOOSE, OBJECT_BASE + u32::from(foe_hound.slot))]
    );
    let Outcome::Decision(_) = w.apply_armed(&ch, 0) else {
        panic!("expected priority");
    };
    assert_eq!(w.zone_of(foe_hound), zone::graveyard(1));

    // 2. Controller(Relation::You): seat 1 controls no permanent controlled by
    //    seat 0, so seat 1 gets no choice and keeps its creature.
    let you_body = Body {
        targets: vec![player_target()],
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::Target(0)),
            set: creature_set(Some(Filter::Controller(Relation::You))),
            one: true,
        }],
        ..Default::default()
    };
    let compiled = routine::compile(&you_body, &Subtypes::default()).expect("compiles");
    let mut w = World::new(Book::from_compiled(compiled, 1));
    let spell = w.create_in(CARD_SPELL, zone::hand(0), 0, 0);
    let foe_hound = w.create_in(CARD_HOUND, zone::battlefield(4), 1, 1);

    let Outcome::Decision(done) = resolve_targeted_sacrifice(&mut w, spell, 1) else {
        panic!("expected priority (no legal candidate for seat 1)");
    };
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(w.zone_of(foe_hound), zone::battlefield(4));
}

/// CR 608.2d: `CHOOSE_OBJ` with bit 15 (`0x8000`) offers candidates plus
/// `DONE` (`min = 0, max = 1`); `DONE` moves nothing, and 0 candidates skips.
#[test]
fn choose_obj_upto_bit_offers_done_and_declines_cleanly() {
    let mut ops = [Op::ZERO; 8];
    let text = "ADD r0, ctx.controller, #32768\nCHOOSE_OBJ r0, #0, r0\nMOVE_SET s0, #3, #2\nRET";
    let n = assemble(text, &mut ops).expect("assembles") + 1;
    let resolve = |w: &mut World, spell: ObjRef| {
        let (d, idx) = w.until_castable(spell);
        let mut o = w.apply_armed(&d, idx);
        for _ in 0..4 {
            let Outcome::Decision(p) = o else {
                panic!("{o:?}")
            };
            let pass = w.find(&p, code(class::PASS, 0)).unwrap();
            o = w.apply_armed(&p, pass);
        }
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        d
    };
    let book = || Book {
        ops: ops[..n].to_vec(),
        consts: vec![0; gx_prog::filter::MAX_WORDS],
        regs: (1 << 4) | 1,
        targets: Vec::new(),
    };
    for pick_done in [true, false] {
        let mut w = World::new(book());
        let spell = w.create_in(CARD_SPELL, zone::hand(0), 0, 0);
        let h1 = w.create_in(CARD_HOUND, zone::battlefield(4), 0, 0);
        let h2 = w.create_in(CARD_HOUND, zone::battlefield(4), 0, 0);
        let ch = resolve(&mut w, spell);
        assert_eq!(
            w.offered(&ch),
            vec![
                code(class::CHOOSE, OBJECT_BASE + u32::from(h1.slot)),
                code(class::CHOOSE, OBJECT_BASE + u32::from(h2.slot)),
                code(class::DONE, 0)
            ]
        );
        let Outcome::Decision(after) = w.apply_armed(&ch, if pick_done { 2 } else { 0 }) else {
            panic!("expected priority");
        };
        assert_eq!(after.kind, DecisionKind::Priority);
        let want = if pick_done {
            zone::battlefield(4)
        } else {
            zone::graveyard(0)
        };
        assert_eq!((w.zone_of(h1), w.zone_of(h2)), (want, zone::battlefield(4)));
    }
    let mut w = World::new(book());
    let spell = w.create_in(CARD_SPELL, zone::hand(0), 0, 0);
    assert_eq!(resolve(&mut w, spell).kind, DecisionKind::Priority);
}
