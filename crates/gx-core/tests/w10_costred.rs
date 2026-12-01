//! Spell cost increases and reductions from static abilities, at four seats
//! (docs/hld/05-cast-resolve.md "Total cost"; CR 601.2f, 118.7, 118.7a,
//! 118.7c, 903.8). Invented cards:
//!
//! - "Stub Night Patron": black creature spells you cast cost {1} less.
//! - "Stub Ember Patron": creature spells you cast cost {R} less.
//! - "Stub Toll Keeper": spells your opponents cast cost {1} more.
//! - "Stub Black Bear" and "Stub White Bear": creature spells costing {2};
//!   "Stub Red Bear" costs {R}{1}; "Stub Chief" is a black commander
//!   costing {2}. "Stub Stone": `{T}`: add `{R}`.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand as act;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{Sink, class, class_of, code};
use gx_prog::costmod::{CostMod, flag};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing, mana_bit};
use gx_state::event::{EmitStore, Event, EventKind as K, designation, mana, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

/// The deck's filler: no spell, no ability.
const FILL: u16 = 1;
const BLACK: u16 = 2;
const WHITE: u16 = 3;
const RED: u16 = 4;
const STONE: u16 = 5;
const PATRON: u16 = 6;
const EMBER: u16 = 7;
const KEEPER: u16 = 8;
const CHIEF: u16 = 9;
/// The stone's mana ability routine.
const STONE_R: u16 = 40;

use gx_compile::layout::types::CREATURE;
const BLACK_BIT: u8 = 1 << 2;
const WHITE_BIT: u8 = 1;
const RED_BIT: u8 = 1 << 3;
const ADD_RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const K_RED: [u32; 1] = [ADD_RED];

/// `{2}` and `{R}{1}`.
const TWO: Pips = [0, 0, 0, 0, 0, 0, 0, 2];
const RED_ONE: Pips = [0, 0, 0, 1, 0, 0, 0, 1];

/// A filter over creature spells (and, with `colours`, of those colours).
fn spells(types: u16, colours: u8) -> Filter {
    let m = u128::from(types) << sig::TYPES | u128::from(colours) << sig::COLOURS;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: m,
        want: m,
        patch: patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

fn modifier(flags: u8, pips: Pips, filter: Filter) -> CostMod {
    CostMod {
        flags,
        pips,
        filter,
    }
}

struct Book {
    ret: [Op; 2],
    add: [Op; 3],
    patron: [CostMod; 1],
    ember: [CostMod; 1],
    keeper: [CostMod; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut one: Pips = [0; 8];
        one[GENERIC] = 1;
        let mut red: Pips = [0; 8];
        red[3] = 1;
        Self {
            ret,
            add,
            patron: [modifier(flag::YOU, one, spells(CREATURE, BLACK_BIT))],
            ember: [modifier(flag::YOU, red, spells(CREATURE, 0))],
            keeper: [modifier(flag::OPPONENTS | flag::INCREASE, one, Filter::ANY)],
        }
    }
    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost = match card {
            BLACK | WHITE | CHIEF => TWO,
            RED => RED_ONE,
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
    fn stone(&self) -> Ability<'_> {
        Ability {
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: &K_RED,
                routine: STONE_R,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, colours) = match card {
            STONE => (1, 0),
            BLACK | PATRON | CHIEF => (CREATURE, BLACK_BIT),
            WHITE | KEEPER => (CREATURE, WHITE_BIT),
            RED | EMBER => (CREATURE, RED_BIT),
            _ => (0, 0),
        };
        Face {
            types,
            colours,
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == STONE && i == 0).then(|| self.stone())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == STONE_R).then(|| self.stone())
    }
    fn has_cost_mods(&self) -> bool {
        true
    }
    fn cost_mods(&self, card: u16, _: u8) -> &[CostMod] {
        match card {
            PATRON => &self.patron,
            EMBER => &self.ember,
            KEEPER => &self.keeper,
            _ => &[],
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    /// Permanents placed so far, per seat.
    placed: [u32; 4],
}

/// The slot of the `k`th permanent placed for `seat`.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

/// The slot of the `k`th hand card placed for `seat`.
fn in_hand(seat: u8, k: u32) -> u32 {
    480 + 10 * u32::from(seat) + k
}

fn cast_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, 0))
}

impl World {
    fn new(autopay: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            placed: [0; 4],
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    /// One row in a batch of its own; the object it names afterwards.
    fn em(&mut self, ev: impl FnOnce(u16) -> Event) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), &[]).unwrap()
        })
    }
    /// Card `card` of `seat`, created in slot `slot` of zone `z`, under its control.
    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.em(|b| {
            Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24)
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }
    /// `seat` controls `cards` more, in that order.
    fn board(&mut self, seat: u8, cards: &[u16]) -> Vec<ObjRef> {
        let bf = zone::battlefield(4);
        cards
            .iter()
            .map(|&c| {
                let k = self.placed[usize::from(seat)];
                self.placed[usize::from(seat)] += 1;
                self.put(at(seat, k), c, seat, bf)
            })
            .collect()
    }
    /// `card` in `seat`'s hand, the `k`th.
    fn hand(&mut self, seat: u8, k: u32, card: u16) -> u32 {
        let z = zone::hand(usize::from(seat));
        u32::from(self.put(in_hand(seat, k), card, seat, z).slot)
    }
    /// `n` colourless mana in `seat`'s pool (CR 106.4).
    fn pool(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.em(|b| {
            Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n))
        });
    }
    /// `seat`'s cast codes from the priority listing, armed.
    fn casts(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n.min(16)].to_vec()
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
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
    /// The index of `want` in decision `d`'s list.
    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let codes = self.codes(d);
        codes.iter().position(|&c| c == want).map(|i| i as u16)
    }
    /// The first priority decision at which a cast is offered.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority
                && self.codes(&d).iter().any(|&c| class_of(c) == class::CAST)
            {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[usize::from(o.slot)].status & status::TAPPED != 0
    }
    fn on_stack(&mut self) -> ObjRef {
        let r = self.g.regions();
        let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
        ObjRef {
            slot: s,
            incarnation: r.slots[usize::from(s)].incarnation,
        }
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 601.2f, 118.7: "black creature spells you cast cost {1} less" makes a
/// `{2}` black creature spell castable and listed with one mana, and does
/// nothing for a white one.
#[test]
fn a_reduction_makes_its_spells_payable_and_no_others() {
    let mut w = World::new(false);
    let black = w.hand(1, 0, BLACK);
    w.hand(1, 1, WHITE);
    w.pool(1, 1);
    assert!(w.casts(1).is_empty(), "one mana pays neither {{2}} spell");
    w.board(1, &[PATRON]);
    assert_eq!(w.casts(1), [cast_code(black)], "only the black one");
    let armed = gx_alloc::check::arm();
    let ok = w.with(|cx| cast::castable(cx, 1, black as u16));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(ok, Ok(true), "the frame and the listing share the test");
}

/// "You" is the controller: an opponent's patron changes nothing for seat 2.
#[test]
fn a_reduction_is_for_its_controller_only() {
    let mut w = World::new(false);
    w.board(1, &[PATRON]);
    for s in [1u8, 2] {
        w.hand(s, 0, BLACK);
        w.pool(s, 1);
    }
    assert_eq!(w.casts(1).len(), 1);
    assert!(w.casts(2).is_empty());
}

/// CR 118.7: two patrons reduce the cost by 2, which is zero here; a cost of
/// zero is payable with nothing (CR 601.2h).
#[test]
fn two_patrons_reduce_by_two() {
    let mut w = World::new(false);
    let black = w.hand(2, 0, BLACK);
    w.board(2, &[PATRON]);
    assert!(w.casts(2).is_empty(), "{{1}} is not payable from nothing");
    w.board(2, &[PATRON]);
    assert_eq!(w.casts(2), [cast_code(black)]);
}

/// CR 118.7c: a coloured reduction past the coloured pips reduces generic.
/// {R} less on {R}{1} leaves {1}; {R} less on {2} (no red pip) leaves {1};
/// two of them on {R}{1} leave nothing.
#[test]
fn a_coloured_reduction_past_the_coloured_pips_reduces_generic() {
    let mut w = World::new(false);
    let (red, black) = (w.hand(3, 0, RED), w.hand(3, 1, BLACK));
    w.pool(3, 1);
    assert!(w.casts(3).is_empty());
    w.board(3, &[EMBER]);
    assert_eq!(w.casts(3), [cast_code(red), cast_code(black)]);
    let mut v = World::new(false);
    let red = v.hand(3, 0, RED);
    v.board(3, &[EMBER]);
    assert!(v.casts(3).is_empty(), "{{1}} still to pay");
    v.board(3, &[EMBER]);
    assert_eq!(v.casts(3), [cast_code(red)], "{{R}}{{1}} less two {{R}}: 0");
}

/// CR 118.7a: "spells your opponents cast cost {1} more" taxes seats 1 to 3
/// and not its controller, seat 0.
#[test]
fn a_toll_keeper_taxes_its_opponents_and_not_its_controller() {
    let mut w = World::new(false);
    w.board(0, &[KEEPER]);
    for s in 0..4u8 {
        w.hand(s, 0, BLACK);
        w.pool(s, 2);
    }
    assert_eq!(w.casts(0).len(), 1, "seat 0 pays {{2}}");
    for s in 1..4u8 {
        assert!(w.casts(s).is_empty(), "seat {s} pays {{3}}");
        w.pool(s, 1);
        assert_eq!(w.casts(s).len(), 1, "seat {s} has {{3}}");
    }
}

/// A seventeenth modifier for one caster is a counted capacity stall, not a
/// silent cut (D6); sixteen are read.
#[test]
fn a_seventeenth_active_modifier_is_a_counted_stall() {
    let mut w = World::new(false);
    let black = w.hand(1, 0, BLACK);
    w.board(1, &[PATRON; 16]);
    let armed = gx_alloc::check::arm();
    let sixteen = w.with(|cx| cast::castable(cx, 1, black as u16));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(sixteen, Ok(true), "sixteen patrons: {{2}} less 16 is 0");
    w.board(1, &[PATRON]);
    let armed = gx_alloc::check::arm();
    let seventeen = w.with(|cx| cast::castable(cx, 1, black as u16));
    assert_eq!(armed.disarm(), 0);
    assert!(
        matches!(seventeen, Err(ref e) if gx_core::control::is_stall(e)),
        "{seventeen:?}"
    );
    assert!(w.casts(1).is_empty(), "a stalled listing offers nothing");
}

/// CR 601.2f, 601.2h: the cast pays the reduced total: with the patron one
/// stone is tapped, without it two.
#[test]
fn the_cast_pays_the_reduced_total() {
    for (patron, taps) in [(true, 1), (false, 2)] {
        let mut w = World::new(true);
        let mut perms = vec![STONE, STONE];
        if patron {
            perms.push(PATRON);
        }
        let mut stones = Vec::new();
        for s in 0..4u8 {
            let b = w.board(s, &perms);
            stones.push(b);
            w.hand(s, 0, BLACK);
        }
        let d = w.until_cast();
        let seat = usize::from(d.seat);
        let slot = in_hand(d.seat, 0);
        let i = w.index_of(&d, cast_code(slot)).expect("listed");
        let armed = gx_alloc::check::arm();
        let p = decision(w.apply(&d, i));
        assert_eq!(armed.disarm(), 0);
        assert_eq!(p.kind, DecisionKind::Priority, "601.2i");
        let n = stones[seat][..2].iter().filter(|&&o| w.tapped(o)).count();
        assert_eq!(n, taps, "patron: {patron}");
        assert_eq!(w.g.history[seat][3], 1, "cast committed");
    }
}

/// CR 601.2f: the total is locked once; the patron leaving the battlefield
/// after it is locked and before it is paid does not change it. The window
/// is open with the total {1} locked; the patron goes; one stone still pays.
#[test]
fn a_locked_total_does_not_change_when_the_patron_leaves() {
    let mut w = World::new(false);
    let mut patrons = Vec::new();
    for s in 0..4u8 {
        let b = w.board(s, &[PATRON, STONE]);
        patrons.push((b[0], b[1]));
        w.hand(s, 0, BLACK);
    }
    let d = w.until_cast();
    let (patron, stone) = patrons[usize::from(d.seat)];
    let i = w
        .index_of(&d, cast_code(in_hand(d.seat, 0)))
        .expect("listed");
    let win = decision(w.apply(&d, i));
    assert_eq!(win.kind, DecisionKind::Choose, "the mana window");
    let grave = pack_dest(zone::graveyard(usize::from(d.seat)), Pos::Top);
    w.em(|b| Event::zone_move(b, patron.to_u32(), grave, Cause::Effect));
    let pay = w
        .index_of(&win, code(class::MANA, act(stone.slot, 0)))
        .expect("the stone is offered");
    let armed = gx_alloc::check::arm();
    let p = decision(w.apply(&win, pay));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        p.kind,
        DecisionKind::Priority,
        "paid {{1}}: cast without the patron"
    );
    assert_eq!(w.g.history[usize::from(d.seat)][3], 1, "cast committed");
}

/// CR 903.8, 601.2f: the commander tax is an additional cost, in the total
/// before the reduction. A commander costing {2} with its {2} tax under a
/// patron costs {2} + {2} - {1} = {3}: with
/// three stones the second cast is not listed (two are left), with four it is.
#[test]
fn the_commander_tax_is_in_the_total_before_the_reduction() {
    for (stones, listed) in [(3usize, false), (4, true)] {
        let mut w = World::new(true);
        let mut perms = vec![STONE; stones];
        perms.push(PATRON);
        for s in 0..4u8 {
            w.board(s, &perms);
            let cmd = zone::command(4);
            let c = w.put(in_hand(s, 0), CHIEF, s, cmd);
            let mark = Event::new(K::Designate, 0)
                .with_a(c.to_u32())
                .with_c(u32::from(designation::COMMANDER) | 1 << 8);
            w.em(|_| mark);
        }
        let d = w.until_cast();
        let codes = w.codes(&d);
        let i = codes
            .iter()
            .position(|&c| class_of(c) == class::CAST)
            .expect("the commander is listed") as u16;
        let p = decision(w.apply(&d, i));
        assert_eq!(p.kind, DecisionKind::Priority);
        let spell = w.on_stack();
        let to = pack_dest(zone::command(4), Pos::Top);
        w.em(|b| Event::zone_move(b, spell.to_u32(), to, Cause::Effect));
        assert_eq!(
            !w.casts(d.seat).is_empty(),
            listed,
            "{stones} stones: {{1}} paid, {} left, {{3}} due",
            stones - 1
        );
    }
}

/// D6, CR 734: a cast under a caller's mark rolls back to a byte-equal store.
#[test]
fn a_cast_with_a_modifier_rolls_back_byte_equal() {
    let mut w = World::new(true);
    for s in 0..4u8 {
        w.board(s, &[STONE, PATRON]);
        w.hand(s, 0, BLACK);
    }
    let d = w.until_cast();
    let i = w
        .index_of(&d, cast_code(in_hand(d.seat, 0)))
        .expect("listed");
    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();
    let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    let p = decision(w.apply(&d, i));
    assert_eq!(p.kind, DecisionKind::Priority);
    let mut keeps = [];
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == *snap, "store differs after rollback");
}
