//! `cast::announce::x_max` accounts for `Program::flex_pips` (hybrid and
//! Phyrexian mana symbols) when computing the maximum legal value of X
//! (CR 107.4e, 107.4f, 118.3, 118.7e, 119.4, 119.8, 601.2b, 601.2f).
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, LAND, SORCERY};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::costmod::{CostMod, flag as cm_flag};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, FlexPip, Spell, Timing};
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
const SRC_W: u16 = 2;
const SRC_U: u16 = 3;
const SRC_R: u16 = 4;
const SRC_G: u16 = 5;
/// `{X}{G/U}{G/U}` sorcery.
const X_HYBRID_GU_GU: u16 = 20;
/// `{X}{R/P}` sorcery.
const X_PHY_R: u16 = 21;
/// `{X}{2/W}` sorcery.
const X_TWO_W: u16 = 22;
/// Static cost reducer: your spells cost `{2}` less.
const RED_2: u16 = 30;

const DECK: [u16; 30] = [FILL; 30];

const KW: [u32; 1] = [mana::word(mana::key(0, 0, mana::GENERIC), 1)];
const KU: [u32; 1] = [mana::word(mana::key(0, 1, mana::GENERIC), 1)];
const KR: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];
const KG: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];

const FLEX_GU_GU: [FlexPip; 2] = [FlexPip::hybrid(4, 1), FlexPip::hybrid(4, 1)];
const FLEX_RP: [FlexPip; 1] = [FlexPip::phyrexian(3)];
const FLEX_2W: [FlexPip; 1] = [FlexPip::two_generic(0)];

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
}

impl Book {
    fn new(has_mods: bool) -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add = [Instr::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { ret, add, has_mods }
    }

    fn mana_ab(&self, card: u16) -> Option<Ability<'_>> {
        let (consts, routine): (&[u32], u16) = match card {
            SRC_W => (&KW, 300),
            SRC_U => (&KU, 301),
            SRC_R => (&KR, 302),
            SRC_G => (&KG, 303),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.add,
                consts,
                regs: 1,
                routine,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        matches!(card, X_HYBRID_GU_GU | X_PHY_R | X_TWO_W).then(|| Spell {
            cost: [0; 8],
            ops: &self.ret,
            regs: 1,
            routine: 200 + card,
            timing: Timing::Sorcery,
            x: true,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            SRC_W | SRC_U | SRC_R | SRC_G => Face {
                types: LAND,
                name: u32::from(card),
                ..Face::default()
            },
            X_HYBRID_GU_GU => Face {
                types: SORCERY,
                colours: FlexPip::hybrid(4, 1).colour_mask(),
                mana_value: 2,
                name: 20,
                ..Face::default()
            },
            X_PHY_R => Face {
                types: SORCERY,
                colours: FlexPip::phyrexian(3).colour_mask(),
                mana_value: 1,
                name: 21,
                ..Face::default()
            },
            X_TWO_W => Face {
                types: SORCERY,
                colours: FlexPip::two_generic(0).colour_mask(),
                mana_value: 2,
                name: 22,
                ..Face::default()
            },
            RED_2 => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name: 30,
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

    fn has_flex_pips(&self) -> bool {
        true
    }

    fn flex_pips(&self, card: u16, face: u8) -> &[FlexPip] {
        if face != 0 {
            return &[];
        }
        match card {
            X_HYBRID_GU_GU => &FLEX_GU_GU,
            X_PHY_R => &FLEX_RP,
            X_TWO_W => &FLEX_2W,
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
            300 => self.mana_ab(SRC_W),
            301 => self.mana_ab(SRC_U),
            302 => self.mana_ab(SRC_R),
            303 => self.mana_ab(SRC_G),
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
    fn new(seed: u64, life: u32, has_mods: bool) -> Self {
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
                    life,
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

fn assert_x_range(got: &[u32], max: u32) {
    assert_eq!(got.len(), (max + 1) as usize, "x options len: {got:?}");
    for v in 0..=max {
        assert_eq!(got[v as usize], code(class::CHOOSE, v));
    }
}

/// CR 107.4e, 601.2b, 601.2f: `{X}{G/U}{G/U}` with 5 mana (`3 {G} + 2 {U}`)
/// offers `X` in `0..=3` (rejecting 4 and 5) and commits cleanly at `X = 3`.
#[test]
fn hybrid_x_spell_bounds_x_by_flex_pips() {
    let mut w = World::new(101, 20, false);
    let armed = gx_alloc::check::arm();
    let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
    let seat = up.seat;
    let card = w.put(X_HYBRID_GU_GU, seat, zone::hand(usize::from(seat)));
    for l in [SRC_G, SRC_G, SRC_G, SRC_U, SRC_U] {
        w.put(l, seat, zone::battlefield(4));
    }
    let main1 = w.drive_to(|g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
    });
    let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
    assert!(w.legal(&main1).contains(&cast_act));
    let x_dec = w.take(main1, cast_act);
    assert_eq!(x_dec.kind, DecisionKind::Choose);
    assert_x_range(w.legal(&x_dec), 3);
    assert!(!w.legal(&x_dec).contains(&code(class::CHOOSE, 4)));
    assert!(!w.legal(&x_dec).contains(&code(class::CHOOSE, 5)));
    let flex0 = w.take(x_dec, code(class::CHOOSE, 3));
    assert_eq!(flex0.kind, DecisionKind::Choose);
    let flex1 = w.take(flex0, code(class::CHOOSE, 0));
    assert_eq!(flex1.kind, DecisionKind::Choose);
    let on_stack = w.take(flex1, code(class::CHOOSE, 1));
    assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::stack(4));
    w.resolve_stack(on_stack);
    assert_eq!(
        w.g.slots[usize::from(card.slot)].zone,
        zone::graveyard(usize::from(seat))
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 107.4f, 118.3, 119.4, 601.2b: `{X}{R/P}` with 3 `{R}` mana offers
/// `0..=2` at 1 life (cannot pay 2 life) and `0..=3` at 20 life (paying 2 life
/// for `{R/P}` frees all 3 mana for X).
#[test]
fn phyrexian_x_spell_respects_life_for_x_max() {
    // 1 life, 3 {R} -> cannot pay 2 life, so X in 0..=2.
    {
        let mut w = World::new(111, 20, false);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        w.lose_life(seat, 19); // life = 1
        let card = w.put(X_PHY_R, seat, zone::hand(usize::from(seat)));
        for _ in 0..3 {
            w.put(SRC_R, seat, zone::battlefield(4));
        }
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert!(w.legal(&main1).contains(&cast_act));
        let x_dec = w.take(main1, cast_act);
        assert_eq!(x_dec.kind, DecisionKind::Choose);
        assert_x_range(w.legal(&x_dec), 2);
        let flex0 = w.take(x_dec, code(class::CHOOSE, 2));
        // Only the mana option ({R}) is legal at 1 life.
        assert_eq!(w.legal(&flex0), &[code(class::CHOOSE, 0)]);
        let on_stack = w.take(flex0, code(class::CHOOSE, 0));
        assert_eq!(w.g.seats[usize::from(seat)].life, 1);
        assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::stack(4));
        w.resolve_stack(on_stack);
        assert_eq!(armed.disarm(), 0);
    }

    // 20 life, 3 {R} -> can pay 2 life for {R/P}, so X in 0..=3.
    {
        let mut w = World::new(112, 20, false);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        let card = w.put(X_PHY_R, seat, zone::hand(usize::from(seat)));
        for _ in 0..3 {
            w.put(SRC_R, seat, zone::battlefield(4));
        }
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert!(w.legal(&main1).contains(&cast_act));
        let x_dec = w.take(main1, cast_act);
        assert_eq!(x_dec.kind, DecisionKind::Choose);
        assert_x_range(w.legal(&x_dec), 3);
        let flex0 = w.take(x_dec, code(class::CHOOSE, 3));
        // At X = 3 with 3 mana, only the 2-life option pays.
        assert_eq!(w.legal(&flex0), &[code(class::CHOOSE, 1)]);
        let on_stack = w.take(flex0, code(class::CHOOSE, 1));
        assert_eq!(w.g.seats[usize::from(seat)].life, 18);
        assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::stack(4));
        w.resolve_stack(on_stack);
        assert_eq!(armed.disarm(), 0);
    }

    // 20 life, 3 {R}, seat cannot lose life (CR 119.8) -> X in 0..=2.
    {
        let mut w = World::new(113, 20, false);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        w.put(
            stub::OPPONENTS_CANT_LOSE,
            (seat + 1) % 4,
            zone::battlefield(4),
        );
        let card = w.put(X_PHY_R, seat, zone::hand(usize::from(seat)));
        for _ in 0..3 {
            w.put(SRC_R, seat, zone::battlefield(4));
        }
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert!(w.legal(&main1).contains(&cast_act));
        let x_dec = w.take(main1, cast_act);
        assert_eq!(x_dec.kind, DecisionKind::Choose);
        assert_x_range(w.legal(&x_dec), 2);
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 107.4e, 118.7e, 601.2f: `{X}{2/W}` with 3 `{G}` lands offers `0..=1`
/// (must pay `{2}`), with `1 {W} + 2 {G}` offers `0..=2` (pays `{W}`), and
/// with 3 `{G}` plus a `{2}` cost reduction offers `0..=3` (the `{2}` chosen
/// for `{2/W}` is reduced away).
#[test]
fn two_generic_hybrid_x_spell_with_and_without_reduction() {
    for (seed, lands, with_red, want_max, opt) in [
        (121u64, [SRC_G, SRC_G, SRC_G], false, 1u32, 1u32),
        (122, [SRC_W, SRC_G, SRC_G], false, 2, 0),
        (123, [SRC_G, SRC_G, SRC_G], true, 3, 1),
    ] {
        let mut w = World::new(seed, 20, with_red);
        let armed = gx_alloc::check::arm();
        let up = w.drive_to(|_, d| d.kind == DecisionKind::Priority);
        let seat = up.seat;
        if with_red {
            w.put(RED_2, seat, zone::battlefield(4));
        }
        let card = w.put(X_TWO_W, seat, zone::hand(usize::from(seat)));
        for l in lands {
            w.put(l, seat, zone::battlefield(4));
        }
        let main1 = w.drive_to(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1 && d.seat == seat
        });
        let cast_act = code(class::CAST, cast::operand(card.slot, 0, 0));
        assert!(w.legal(&main1).contains(&cast_act));
        let x_dec = w.take(main1, cast_act);
        assert_eq!(x_dec.kind, DecisionKind::Choose);
        assert_x_range(w.legal(&x_dec), want_max);
        let flex0 = w.take(x_dec, code(class::CHOOSE, want_max));
        assert_eq!(w.legal(&flex0), &[code(class::CHOOSE, opt)]);
        let on_stack = w.take(flex0, code(class::CHOOSE, opt));
        assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::stack(4));
        w.resolve_stack(on_stack);
        assert_eq!(armed.disarm(), 0);
    }
}
