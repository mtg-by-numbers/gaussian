//! CR 122.6, 602.2b: every `RemoveCounters` row an ability or a cost stages
//! names its source in `b` and the player who removes the counters in `seat`:
//! the ability's controller (`REMOVE_COUNTERS`, `MOVE_COUNTERS`) or the payer
//! of the cost (the counter, "remove counters from", loyalty and energy legs).
//! A seat's own counters keep the holder in `seat` (docs/hld/03-events-journal.md).

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::legal::{class, code};
use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as Slot, assemble};
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

/// A plain counter kind with no rules meaning of its own (CR 122.1).
const PLAIN: u8 = 9;

/// Keeps every emitted row.
struct Rows {
    rows: [Event; 256],
    n: usize,
}

impl Rows {
    fn new() -> Self {
        Self {
            rows: [Event::ZERO; 256],
            n: 0,
        }
    }
    fn of(&self, k: K) -> Vec<Event> {
        self.rows[..self.n.min(256)]
            .iter()
            .filter(|e| e.event_kind() == Some(k))
            .copied()
            .collect()
    }
}

impl FullLog for Rows {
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

/// Runs `text` on a two-seat board as an ability controlled by seat 1 during
/// seat 0's turn. `setup` builds the board and returns the ability's source
/// and the registers; returns the rows emitted, the source and the registers.
fn run_op(text: &str, setup: impl FnOnce(&mut St, &mut Dv) -> (u32, [u32; 2])) -> (Rows, u32, [u32; 2]) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = 2;
    let (source, regs) = setup(&mut g, &mut d);
    let mut ops = [Op::ZERO; 16];
    let n = assemble(text, &mut ops).expect("assembles");
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 32];
    let mut payload = [0u16; 8];
    let mut cx = Context::seats(1, 0);
    cx.slots[Slot::Source as usize] = source;
    let mut ex = Exec::new(
        cx,
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *x),
        },
    );
    ex.regs.r[..2].copy_from_slice(&regs);
    let mut log = Rows::new();
    ex.run::<Full, dyn FullLog, St, StoreRng>(&mut g, &mut d, &mut log, &mut StoreRng, &routine, 100)
        .unwrap();
    (log, source, regs)
}

/// A battlefield permanent of `owner` in slot `slot` holding `n` plain counters.
fn holder(g: &mut St, d: &mut Dv, slot: u32, owner: u8, n: u32) -> u32 {
    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
    let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(7 | u32::from(owner) << 24);
    let o = emit::<Full, (), St>(g, d, &mut (), &ev, &[]).unwrap();
    if n > 0 {
        let add = Event::new(K::AddCounters, 0)
            .with_a(o.to_u32())
            .with_c(u32::from(PLAIN) | n << 8);
        emit::<Full, (), St>(g, d, &mut (), &add, &[]).unwrap();
    }
    o.to_u32()
}

/// CR 122.6: a `REMOVE_COUNTERS` on seat 0's permanent names the ability's
/// controller (seat 1, not the active seat 0) and its source.
#[test]
fn the_op_on_an_object_names_the_remover() {
    let (log, source, regs) = run_op("REMOVE_COUNTERS r0, #9, #1\nRET", |g, d| {
        let src = holder(g, d, 10, 1, 0);
        (src, [holder(g, d, 11, 0, 2), 0])
    });
    let rows = log.of(K::RemoveCounters);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].a, rows[0].b, rows[0].seat()), (regs[0], source, 1));
}

/// CR 122.6: a removal from a seat keeps the holder in `seat` and names the
/// source in `b`.
#[test]
fn the_op_on_a_seat_names_the_holder_and_source() {
    let text = "ADD_COUNTERS r0, #1, #2\nREMOVE_COUNTERS r0, #1, #1\nRET";
    let (log, source, _) = run_op(text, |g, d| (holder(g, d, 10, 1, 0), [0, 0]));
    let rows = log.of(K::RemoveCounters);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].a, rows[0].b, rows[0].seat()), (0, source, 0));
}

/// CR 122.5, 122.6: a move is a removal and a put by the ability's controller,
/// each row naming the source.
#[test]
fn a_move_names_the_remover_on_both_rows() {
    let (log, source, regs) = run_op("MOVE_COUNTERS r0, r1, #9\nRET", |g, d| {
        let src = holder(g, d, 10, 1, 0);
        (src, [holder(g, d, 11, 0, 2), holder(g, d, 12, 0, 0)])
    });
    let off = log.of(K::RemoveCounters);
    let on = log.of(K::AddCounters);
    assert_eq!((off.len(), on.len()), (1, 1));
    assert_eq!((off[0].a, off[0].b, off[0].seat()), (regs[0], source, 1));
    assert_eq!((on[0].a, on[0].b, on[0].seat()), (regs[1], source, 1));
}

// The cost legs: a started four-seat game where each seat controls a source
// with an ability whose one cost leg removes counters.

/// "Remove a plain counter from this: do nothing."
const SELF_LEG: u16 = 20;
/// "Remove a plain counter from a permanent you control: do nothing."
const FROM_LEG: u16 = 21;
/// "Loyalty -1: do nothing."
const LOYAL_LEG: u16 = 22;
/// "Pay one energy: do nothing."
const ENERGY_LEG: u16 = 23;
/// "Remove all plain counters from this: do nothing."
const ALL_LEG: u16 = 24;

const fn leg_of(kind: u8, n: u16) -> Leg {
    Leg {
        kind,
        n,
        filter: Filter::ANY,
    }
}

const SELF_LEGS: [Leg; 1] = [leg_of(leg::REMOVE_COUNTERS_SELF, 1 | (PLAIN as u16) << 8)];
const FROM_LEGS: [Leg; 1] = [leg_of(spell_legs::REMOVE_COUNTERS_FROM, 1 | (PLAIN as u16) << 8)];
const LOYAL_LEGS: [Leg; 1] = [leg_of(leg::LOYALTY_REMOVE, 1)];
const ALL_LEGS: [Leg; 1] = [leg_of(
    spell_legs::REMOVE_COUNTERS_SELF_X,
    spell_legs::ALL_COUNTERS as u16 | (PLAIN as u16) << 8,
)];
const ENERGY_LEGS: [Leg; 1] = [leg_of(spell_legs::PAY_ENERGY, 1)];

struct Book {
    spell: [Op; 2],
}

impl Book {
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let costs: &[Leg] = match (card, i) {
            (SELF_LEG, 0) => &SELF_LEGS,
            (FROM_LEG, 0) => &FROM_LEGS,
            (LOYAL_LEG, 0) => &LOYAL_LEGS,
            (ENERGY_LEG, 0) => &ENERGY_LEGS,
            (ALL_LEG, 0) => &ALL_LEGS,
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.spell,
                routine: 50 + card,
                timing: Timing::Instant,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [SELF_LEG, FROM_LEG, LOYAL_LEG, ENERGY_LEG, ALL_LEG]
            .iter()
            .filter_map(|&c| self.ability_of(c, 0))
            .find(|a| a.effect.routine == r)
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: Rows,
}

impl World {
    /// A started game where each seat controls one `card` holding `n`
    /// counters of `kind` and has one energy.
    fn new(card: u16, kind: u8, n: u32) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book { spell },
            log: Rows::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for s in 0..4u32 {
            w.g.seats[s as usize].energy = 1;
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, 300 + 20 * s, to, Cause::Create)
                    .with_b(u32::from(card) | s << 24);
                let o = cx.emit_with(&ev, &[]).unwrap();
                let add = Event::new(K::AddCounters, b)
                    .with_a(o.to_u32())
                    .with_c(u32::from(kind) | n << 8);
                cx.emit_with(&add, &[]).unwrap();
                o
            });
            w.g.slots[o.slot as usize].set_controller(s as u8);
        }
        w.log = Rows::new();
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env, d.tag, i)
            .unwrap()
    }
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }
    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority");
    }

    /// Activates a source of the first seat whose activation is listed,
    /// passing priority until one is (a loyalty ability waits for a main
    /// phase, CR 606.3); answers any later decision with its first option.
    /// Returns the payer and the source's object.
    fn pay(&mut self) -> (u8, u32) {
        let mut d = self.priority();
        for _ in 0..400 {
            let slot = 300 + 20 * u32::from(d.seat);
            let want = code(class::ACTIVATE, operand(slot as u16, 0));
            let codes = self.codes(&d);
            if let Some(pick) = codes.iter().position(|&c| c == want) {
                let src = self.g.obj(slot as u16).unwrap().to_u32();
                self.log = Rows::new();
                let mut o = self.apply(&d, pick as u16);
                for _ in 0..20 {
                    match o {
                        Outcome::Decision(n) if n.kind != DecisionKind::Priority => {
                            o = self.apply(&n, 0);
                        }
                        _ => break,
                    }
                }
                return (d.seat, src);
            }
            let pass = codes.iter().position(|&c| c == code(class::PASS, 0)).expect("pass");
            let Outcome::Decision(next) = self.apply(&d, pass as u16) else {
                panic!("no decision after a pass");
            };
            d = next;
            while d.kind != DecisionKind::Priority {
                let Outcome::Decision(next) = self.apply(&d, 0) else {
                    panic!("no decision");
                };
                d = next;
            }
        }
        panic!("no activation listed");
    }
}

/// The removal rows the activation staged.
fn removals(w: &World) -> Vec<Event> {
    w.log.of(K::RemoveCounters)
}

/// CR 602.2b, 122.6: a counter cost on the source names the payer and source.
#[test]
fn a_counter_cost_names_the_payer() {
    let mut w = World::new(SELF_LEG, PLAIN, 2);
    let (payer, src) = w.pay();
    let rows = removals(&w);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].a, rows[0].b, rows[0].seat()), (src, src, payer));
}

/// CR 602.2b, 122.6: "remove counters from a permanent you control" names the
/// payer and the ability's source, whichever permanent holds them.
#[test]
fn a_remove_from_cost_names_the_payer() {
    let mut w = World::new(FROM_LEG, PLAIN, 2);
    let (payer, src) = w.pay();
    let rows = removals(&w);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].b, rows[0].seat()), (src, payer));
    assert_ne!(rows[0].seat(), SEAT_NONE);
}

/// CR 606.4, 602.2b, 122.6: a loyalty cost names the payer and source.
#[test]
fn a_loyalty_cost_names_the_payer() {
    let loyalty = gx_view::sba_cand::counter::LOYALTY;
    let mut w = World::new(LOYAL_LEG, loyalty, 3);
    let (payer, src) = w.pay();
    let rows = removals(&w);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].a, rows[0].b, rows[0].seat()), (src, src, payer));
}

/// CR 107.14, 602.2b: an energy cost is a seat row: the payer holds them, and
/// the source rides in `b`.
#[test]
fn an_energy_cost_names_the_source() {
    let mut w = World::new(ENERGY_LEG, PLAIN, 0);
    let (payer, src) = w.pay();
    let rows = removals(&w);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].a, rows[0].b, rows[0].seat()), (0, src, payer));
}

/// CR 602.2b, 601.2h: "all counters" is one removal of as many as are there, by the payer.
#[test]
fn a_cost_of_all_counters_takes_every_one() {
    let mut w = World::new(ALL_LEG, PLAIN, 255);
    let (payer, src) = w.pay();
    let rows = removals(&w);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].a, rows[0].seat(), rows[0].c() >> 8), (src, payer, 255));
}

/// The number kept is a byte: with more counters the game stops by name, it never takes fewer.
#[test]
#[should_panic(expected = "ChosenNumber")]
fn a_cost_of_more_counters_than_the_number_holds_stops_by_name() {
    World::new(ALL_LEG, PLAIN, 300).pay();
}
