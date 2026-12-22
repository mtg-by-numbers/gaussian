//! Hybrid and Phyrexian mana pips as an optional side-list next to `Pips`
//! (CR 107.4e, 107.4f, 118.3, 118.7e, 118.7f, 118.13, 202.3f, 202.3g;
//! issue #835). Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND};
use gx_prog::casting::{Casting, flag as casting_flag};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, control_generation, step,
};
use gx_core::legal::{self, Sink, class, code};
use gx_prog::costmod::{CostMod, flag as cm_flag};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, FlexPip, Leg, Spell, Timing, leg};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::{self, stub};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const PLAINS: u16 = 2;
const ISLAND: u16 = 3;
const FOREST: u16 = 4;
/// `{W/U}` creature (MV 1, CR 107.4e, 202.3f).
const HYBRID_WU: u16 = 20;
/// `{2/W}` creature (MV 2, CR 107.4e, 202.3f).
const TWO_W: u16 = 21;
/// `{G/P}` creature (MV 1, CR 107.4f, 202.3g).
const PHY_G: u16 = 22;
/// `{W/P}` creature (MV 1, CR 107.4f, 118.7f).
const PHY_W: u16 = 23;
/// Static cost reducer: your spells cost `{W}` less (CR 118.7e, 118.7f).
const RED_W: u16 = 30;
/// Static cost reducer: your spells cost `{2}` less (CR 118.7e).
const RED_2: u16 = 31;

/// Artifact: "Sacrifice a creature: Add {G}".
const OUTLET: u16 = 32;

const SAC_CREATURE: [Leg; 1] = [{
    let mut f = Filter::ANY;
    let m = (CREATURE as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    Leg {
        kind: leg::SACRIFICE,
        n: 1,
        filter: f,
    }
}];

const DECK: [u16; 30] = [FILL; 30];

const KW: [u32; 1] = [mana::word(mana::key(0, 0, mana::GENERIC), 1)];
const KU: [u32; 1] = [mana::word(mana::key(0, 1, mana::GENERIC), 1)];
const KG: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];

const FLEX_WU: [FlexPip; 1] = [FlexPip::hybrid(0, 1)];
const FLEX_2W: [FlexPip; 1] = [FlexPip::two_generic(0)];
const FLEX_GP: [FlexPip; 1] = [FlexPip::phyrexian(4)];
const FLEX_WP: [FlexPip; 1] = [FlexPip::phyrexian(0)];

const MOD_RED_W: [CostMod; 1] = [CostMod {
    flags: cm_flag::YOU,
    pips: [1, 0, 0, 0, 0, 0, 0, 0],
    filter: Filter::ANY,
    ..CostMod::NONE
}];

const MOD_RED_2: [CostMod; 1] = [CostMod {
    flags: cm_flag::YOU,
    pips: [0, 0, 0, 0, 0, 0, 0, 2],
    filter: Filter::ANY,
    ..CostMod::NONE
}];

struct Book {
    ret: [Instr; 2],
    add: [Instr; 3],
    has_mods: bool,
    /// The `{W/U}` creature has convoke.
    convoke: bool,
}

const CONVOKE: [Casting; 1] = [Casting {
    flags: casting_flag::TAP_PAY,
    pips: [1, 1, 1, 1, 1, 0, 0, 1],
    per_types: CREATURE,
    ..Casting::NONE
}];

impl Book {
    fn new(has_mods: bool) -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add = [Instr::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self {
            ret,
            add,
            has_mods,
            convoke: false,
        }
    }

    fn mana_ab(&self, card: u16) -> Option<Ability<'_>> {
        let (consts, routine): (&[u32], u16) = match card {
            PLAINS => (&KW, 300),
            ISLAND => (&KU, 301),
            FOREST => (&KG, 302),
            OUTLET => (&KG, 303),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: card != OUTLET,
            mana: true,
            effect: Spell {
                ops: &self.add,
                consts,
                regs: 1,
                routine,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
            costs: if card == OUTLET { &SAC_CREATURE } else { &[] },
            identity: 0,
            zone: 0,
        })
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        matches!(card, HYBRID_WU | TWO_W | PHY_G | PHY_W).then(|| Spell {
            cost: [0; 8],
            ops: &self.ret,
            regs: 1,
            routine: 200 + card,
            timing: Timing::Sorcery,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            PLAINS | ISLAND | FOREST => Face {
                types: LAND,
                name: u32::from(card),
                ..Face::default()
            },
            HYBRID_WU => Face {
                types: CREATURE,
                colours: FlexPip::hybrid(0, 1).colour_mask(),
                power: 2,
                toughness: 2,
                mana_value: FlexPip::hybrid(0, 1).mana_value(),
                name: 20,
                ..Face::default()
            },
            TWO_W => Face {
                types: CREATURE,
                colours: FlexPip::two_generic(0).colour_mask(),
                power: 2,
                toughness: 2,
                mana_value: FlexPip::two_generic(0).mana_value(),
                name: 21,
                ..Face::default()
            },
            PHY_G => Face {
                types: CREATURE,
                colours: FlexPip::phyrexian(4).colour_mask(),
                power: 1,
                toughness: 1,
                mana_value: FlexPip::phyrexian(4).mana_value(),
                name: 22,
                ..Face::default()
            },
            PHY_W => Face {
                types: CREATURE,
                colours: FlexPip::phyrexian(0).colour_mask(),
                power: 1,
                toughness: 1,
                mana_value: FlexPip::phyrexian(0).mana_value(),
                name: 23,
                ..Face::default()
            },
            OUTLET => Face {
                types: ARTIFACT,
                name: u32::from(card),
                ..Face::default()
            },
            RED_W | RED_2 => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name: u32::from(card),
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

    fn has_casting(&self) -> bool {
        self.convoke
    }

    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if self.convoke && card == HYBRID_WU {
            &CONVOKE
        } else {
            &[]
        }
    }

    fn has_flex_pips(&self) -> bool {
        true
    }

    fn flex_pips(&self, card: u16, face: u8) -> &[FlexPip] {
        if face != 0 {
            return &[];
        }
        match card {
            HYBRID_WU => &FLEX_WU,
            TWO_W => &FLEX_2W,
            PHY_G => &FLEX_GP,
            PHY_W => &FLEX_WP,
            _ => &[],
        }
    }

    fn has_repl_defs(&self) -> bool {
        true
    }

    fn repl_defs(&self, card: u16, _: u8) -> &[repl_index::ReplDef] {
        stub::defs(card)
    }

    fn has_cost_mods(&self) -> bool {
        self.has_mods
    }

    fn cost_mods(&self, card: u16, face: u8) -> &[CostMod] {
        if face != 0 {
            return &[];
        }
        match card {
            RED_W => &MOD_RED_W,
            RED_2 => &MOD_RED_2,
            _ => &[],
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        (face == 0).then(|| self.spell_of(card)).flatten()
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        r.checked_sub(200).and_then(|c| self.spell_of(c))
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        (face == 0 && i == 0).then(|| self.mana_ab(card)).flatten()
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            300 => self.mana_ab(PLAINS),
            301 => self.mana_ab(ISLAND),
            302 => self.mana_ab(FOREST),
            303 => self.mana_ab(OUTLET),
            _ => None,
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(seed: u64, has_mods: bool) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let book = Book::new(has_mods);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut log = ();
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
            game::start_with(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
                Options { autopay: true },
            )
            .unwrap();
        }
        Self { g, d, x, book }
    }

    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let slot = (0..cx.g.slots.len())
            .find(|&i| zone::bit(&cx.g.free, i))
            .expect("free slot") as u16;
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, u32::from(slot), pack_dest(z, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn lose_life(&mut self, seat: u8, amount: u32) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::new(K::LoseLife, b).with_seat(seat).with_b(amount);
        cx.emit_with(&ev, &[]).unwrap();
    }

    fn legal(&self, dec: &Decision) -> &[u32] {
        &self.x.legal[..usize::from(dec.count)]
    }

    fn drive_to(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<J, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, &self.book, &mut *self.x),
        )
        .unwrap();
        for _ in 0..2000 {
            let Outcome::Decision(dec) = o else {
                panic!("expected decision, got {o:?}");
            };
            if stop(&self.g, &dec) {
                return dec;
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            o = apply::<J, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut env,
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("did not reach stop condition");
    }

    fn take(&mut self, dec: Decision, action: u32) -> Decision {
        let idx = self
            .legal(&dec)
            .iter()
            .position(|&a| a == action)
            .expect("action must be legal") as u16;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let Outcome::Decision(next) =
            apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, dec.tag, idx)
                .unwrap()
        else {
            panic!("expected decision");
        };
        next
    }

    fn resolve_stack(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..64 {
            let stack_len = zone::segment(
                &self.g.order,
                &self.g.zones,
                &n4::ZONE_HEADER_IDX,
                zone::stack(4),
            )
            .len();
            if stack_len == 0 && dec.kind == DecisionKind::Priority {
                return dec;
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            let Outcome::Decision(next) = apply::<J, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut env,
                dec.tag,
                0,
            )
            .unwrap() else {
                panic!("expected decision");
            };
            dec = next;
        }
        panic!("stack did not resolve");
    }
}

/// CR 107.4e, 118.13: two-colour hybrid `{W/U}` pays with either `{W}` or `{U}`
/// and cannot be cast with only `{G}`.
#[test]
fn two_colour_hybrid_pays_with_either_colour() {
    for (land, opt, should_cast) in [
        (PLAINS, 0u32, true),
        (ISLAND, 1u32, true),
        (FOREST, 0, false),
    ] {
        let mut w = World::new(51 + u64::from(land), false);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        let card = w.put(HYBRID_WU, seat, zone::hand(usize::from(seat)));
        w.put(land, seat, zone::battlefield(4));
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert_eq!(w.legal(&main1).contains(&cast_act), should_cast);
        if should_cast {
            let choose = w.take(main1, cast_act);
            assert_eq!(choose.kind, DecisionKind::Choose);
            // Only the colour the land pays is announced (CR 601.2b, 601.2h).
            assert_eq!(w.legal(&choose), &[code(class::CHOOSE, opt)]);
            let on_stack = w.take(choose, code(class::CHOOSE, opt));
            assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::stack(4));
            w.resolve_stack(on_stack);
            assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::battlefield(4));
        }
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 107.4e, 202.3f, 118.13: `{2/W}` has mana value 2, pays with `{W}` or
/// `{2}`, and is uncastable with a single Forest.
#[test]
fn two_generic_hybrid_counts_as_mv_two_and_pays_colour_or_two() {
    assert_eq!(FlexPip::two_generic(0).mana_value(), 2);
    for (lands, opt, should_cast) in [
        (&[PLAINS][..], 0u32, true),
        (&[FOREST, FOREST][..], 1u32, true),
        (&[FOREST][..], 0u32, false),
    ] {
        let mut w = World::new(61 + opt as u64, false);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        let card = w.put(TWO_W, seat, zone::hand(usize::from(seat)));
        for &l in lands {
            w.put(l, seat, zone::battlefield(4));
        }
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert_eq!(w.legal(&main1).contains(&cast_act), should_cast);
        if should_cast {
            let choose = w.take(main1, cast_act);
            assert_eq!(choose.kind, DecisionKind::Choose);
            let on_stack = w.take(choose, code(class::CHOOSE, opt));
            assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::stack(4));
            w.resolve_stack(on_stack);
            assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::battlefield(4));
        }
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 107.4f, 202.3g, 118.13: `{G/P}` has mana value 1 and pays with `{G}`
/// (life unchanged) or 2 life (with 0 mana, life drops from 40 to 38).
#[test]
fn phyrexian_pip_pays_colour_or_two_life_and_counts_as_mv_one() {
    assert_eq!(FlexPip::phyrexian(4).mana_value(), 1);
    for (with_forest, opt, want_life) in [(true, 0u32, 40), (false, 1u32, 38)] {
        let mut w = World::new(71 + opt as u64, false);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        let card = w.put(PHY_G, seat, zone::hand(usize::from(seat)));
        if with_forest {
            w.put(FOREST, seat, zone::battlefield(4));
        }
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert!(w.legal(&main1).contains(&cast_act));
        let choose = w.take(main1, cast_act);
        assert_eq!(choose.kind, DecisionKind::Choose);
        let on_stack = w.take(choose, code(class::CHOOSE, opt));
        assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::stack(4));
        assert_eq!(w.g.seats[usize::from(seat)].life, want_life);
        w.resolve_stack(on_stack);
        assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::battlefield(4));
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 118.3, 107.4f: with life below 2, the 2-life Phyrexian option cannot be
/// paid; with 0 mana the spell is uncastable, and with a Forest only the mana
/// option is offered.
#[test]
fn phyrexian_life_payment_blocked_when_life_below_two() {
    // 1 life, 0 mana -> uncastable.
    {
        let mut w = World::new(81, false);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        w.lose_life(seat, 39); // life = 1
        let card = w.put(PHY_G, seat, zone::hand(usize::from(seat)));
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert!(!w.legal(&main1).contains(&cast_act));
        assert_eq!(armed.disarm(), 0);
    }
    // 1 life, 1 Forest -> castable, only option 0 ({G}) is legal.
    {
        let mut w = World::new(82, false);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        w.lose_life(seat, 39); // life = 1
        let card = w.put(PHY_G, seat, zone::hand(usize::from(seat)));
        w.put(FOREST, seat, zone::battlefield(4));
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert!(w.legal(&main1).contains(&cast_act));
        let choose = w.take(main1, cast_act);
        assert_eq!(w.legal(&choose), &[code(class::CHOOSE, 0)]);
        let on_stack = w.take(choose, code(class::CHOOSE, 0));
        assert_eq!(w.g.seats[usize::from(seat)].life, 1);
        w.resolve_stack(on_stack);
        assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::battlefield(4));
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 118.7e, 118.7f: cost reductions apply after the player chooses how to
/// pay hybrid and Phyrexian symbols (`{W}` reduces `{W/U}` and `{W/P}` chosen
/// as `{W}`; `{2}` reduces `{2/W}` chosen as `{2}`).
#[test]
fn cost_reduction_applies_to_hybrid_and_phyrexian() {
    for (reducer, spell_card, opt) in [
        (RED_W, HYBRID_WU, 0u32),
        (RED_W, PHY_W, 0u32),
        (RED_2, TWO_W, 1u32),
    ] {
        let mut w = World::new(91 + u64::from(spell_card), true);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        w.put(reducer, seat, zone::battlefield(4));
        let card = w.put(spell_card, seat, zone::hand(usize::from(seat)));
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert!(w.legal(&main1).contains(&cast_act));
        let choose = w.take(main1, cast_act);
        let on_stack = w.take(choose, code(class::CHOOSE, opt));
        assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::stack(4));
        assert_eq!(
            w.g.seats[usize::from(seat)].life,
            40,
            "reduced to 0, no life paid"
        );
        w.resolve_stack(on_stack);
        assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::battlefield(4));
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 119.4, 119.8, 107.4f: paying 2 life for a Phyrexian symbol is losing
/// life, so under "you can't lose life" the symbol is paid with its colour or
/// not at all: no mana makes the spell uncastable; a Forest leaves only the
/// mana option.
#[test]
fn phyrexian_life_payment_blocked_when_the_seat_cannot_lose_life() {
    for (forest, seed) in [(false, 91u64), (true, 92)] {
        let mut w = World::new(seed, false);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        w.put(
            stub::OPPONENTS_CANT_LOSE,
            (seat + 1) % 4,
            zone::battlefield(4),
        );
        let card = w.put(PHY_G, seat, zone::hand(usize::from(seat)));
        if forest {
            w.put(FOREST, seat, zone::battlefield(4));
        }
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert_eq!(w.legal(&main1).contains(&cast_act), forest);
        if forest {
            let choose = w.take(main1, cast_act);
            assert_eq!(w.legal(&choose), &[code(class::CHOOSE, 0)]);
        }
        assert_eq!(w.g.seats[usize::from(seat)].life, 40);
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 601.2b, 601.2f: listing a decision is a read. At a convoke spell's
/// hybrid announcement it emits nothing, so the posed tag still answers. The
/// outlet claims a convoke candidate, so the listing works out the total to
/// choose the supply.
#[test]
fn listing_a_convoke_hybrid_announcement_writes_nothing() {
    let mut w = World::new(91, false);
    w.book.convoke = true;
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;
    let card = w.put(HYBRID_WU, seat, zone::hand(usize::from(seat)));
    w.put(PLAINS, seat, zone::battlefield(4));
    w.put(OUTLET, seat, zone::battlefield(4));
    w.put(PHY_G, seat, zone::battlefield(4));
    let main1 = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
    });
    let choose = w.take(main1, code(class::CAST, cast::operand(card.slot, 0, 0)));
    assert_eq!(choose.kind, DecisionKind::Choose);
    let before = control_generation(&mut *w.d);
    let mut out = [0u32; 4];
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
        let posing = cx.frame(choose.frame).expect("a posing frame");
        let mut sink = Sink::all(&mut out);
        legal::enumerate(&mut cx, posing, choose.kind, &mut sink);
        assert_eq!(sink.count(), 1);
    }
    assert_eq!(control_generation(&mut *w.d), before);
    let next = w.take(choose, code(class::CHOOSE, 0));
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(armed.disarm(), 0);
}
