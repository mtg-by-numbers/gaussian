//! A mana ability whose cost includes mana, paid with what another source adds, is counted by the
//! listing's potential when it adds more types than one coupled entry's words hold (CR 601.2g,
//! 605.1a, 605.3a, 106.1; #6245): "{1}, sacrifice this: add {U}{B}{R}" beside a source of one
//! unit pays a spell of three generic or of {U}{B}{R}, never one of four or of {U}{U}{B}, and the
//! cast it lists is paid. Invented cards; the listing allocates nothing.

gx_alloc::install!();

use gx_core::control::game::{self, Options};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::casting::{Casting, flag};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1;
/// "{1}, sacrifice this: Add {U}{B}{R}"
const TRIO: u16 = 2;
/// "{T}: Add {C}"
const WASTE: u16 = 3;
/// "{T}: Add {C}" and "{1}, {T}: Add one mana of any colour" (five abilities)
const LENS: u16 = 4;
/// "{T}: Add {G}"
const FOREST: u16 = 5;
/// "{T}: Add {C}" and "{1}, {T}: Add {W}{U}{B}"
const SPIRE: u16 = 6;

const fn unit(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const C: [u32; 1] = [unit(5)];
const G: [u32; 1] = [unit(4)];
const UBR: [u32; 3] = [unit(1), unit(2), unit(3)];
const WUB: [u32; 3] = [unit(0), unit(1), unit(2)];
const FIVE: [u32; 5] = [unit(0), unit(1), unit(2), unit(3), unit(4)];
const SELF: [Leg; 1] = [Leg { kind: leg::SACRIFICE_SELF, n: 1, filter: gx_prog::filter::Filter::ANY }];

struct Book {
    one: [Op; 2],
    three: [Op; 4],
    done: [Op; 1],
    cost: Pips,
    flex: bool,
    /// The spell has improvise: each artifact tapped pays `{1}` (CR 702.126a).
    improvise: [Casting; 1],
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            WASTE | FOREST => gx_compile::layout::types::LAND,
            TRIO | LENS | SPIRE => gx_compile::layout::types::ARTIFACT,
            SPELL => gx_compile::layout::types::INSTANT,
            _ => return f,
        };
        f.name = u32::from(c);
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        (s.cost, s.ops, s.regs, s.routine) = (self.cost, &self.done, 1, SPELL);
        s.timing = Timing::Instant;
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability { tap: true, mana: mana_bit(false, true, false, false), ..Ability::default() };
        (a.effect.routine, a.effect.regs) = (100 + 8 * card + u16::from(i), 2);
        (a.effect.ops, a.effect.consts) = match (card, i) {
            (TRIO, 0) => {
                (a.tap, a.costs, a.cost[GENERIC]) = (false, &SELF, 1);
                (&self.three[..], &UBR[..])
            }
            (WASTE | LENS | SPIRE, 0) => (&self.one[..], &C[..]),
            (SPIRE, 1) => {
                a.cost[GENERIC] = 1;
                (&self.three[..], &WUB[..])
            }
            (FOREST, 0) => (&self.one[..], &G[..]),
            (LENS, 1..=5) => {
                a.cost[GENERIC] = 1;
                (&self.one[..], &FIVE[usize::from(i - 1)..usize::from(i)])
            }
            _ => return None,
        };
        Some(a)
    }
    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        let on = card == SPELL && face == 0 && self.improvise[0].flags != 0;
        if on { &self.improvise } else { &[] }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell(SPELL, 0)).flatten()
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let r = r.checked_sub(100)?;
        self.ability(r / 8, 0, (r % 8) as u8)
    }
    fn features(&self) -> Features {
        let mut f = Features::NONE;
        f.flex_mana = self.flex;
        f
    }
}

type St = n4::Store;

/// A spell cost of `w`, `u`, `b`, `r` and `g` coloured and `n` generic pips.
const fn pips(w: u8, u: u8, b: u8, r: u8, g: u8, n: u8) -> Pips {
    [w, u, b, r, g, 0, 0, n]
}

/// `(listed, cast)`: whether the first seat, with `cards` on the battlefield (in slot order,
/// untapped, none summoning sick), lists the cast of a spell costing `cost` at its first main
/// phase priority, and whether that cast then ends on the stack with the game's automatic
/// payment.
fn run(cards: &[u16], cost: Pips, flex: bool) -> (bool, bool) {
    run_with(cards, cost, flex, false)
}

/// [`run`], the spell with improvise when `improvise`.
fn run_with(cards: &[u16], cost: Pips, flex: bool, improvise: bool) -> (bool, bool) {
    let rec = Casting {
        flags: if improvise { flag::TAP_PAY } else { 0 },
        pips: [0, 0, 0, 0, 0, 0, 0, 1],
        per_types: gx_compile::layout::types::ARTIFACT,
        ..Default::default()
    };
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let mut x = Box::new(Scratch::ZERO);
    let (mut one, mut three, mut done) = ([Op::ZERO; 2], [Op::ZERO; 4], [Op::ZERO; 1]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut one).unwrap();
    let text = "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nADD_MANA ctx.controller, k2\nRET";
    assemble(text, &mut three).unwrap();
    assemble("RET", &mut done).unwrap();
    let (book, decks) = (Book { one, three, done, cost, flex, improvise: [rec] }, [&[SPELL; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup { decks: &decks, life: 20, format: 0 };
        game::start_with(&mut cx, &setup, Options { autopay: true }).unwrap();
        let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
        for (k, &card) in cards.iter().enumerate() {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 300 + k as u32, bf, Cause::Create).with_b(u32::from(card));
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_controller(0);
            sl.status &= !(status::SICK | status::TAPPED);
        }
    }
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let mut n = 0;
    let dec = loop {
        n += 1;
        assert!(n < 4000, "main1 of seat 0 not reached");
        let Outcome::Decision(dec) = o else { panic!("{o:?}") };
        let main1 = g.turn_plan.active == 0 && g.turn_plan.cursor == gx_core::control::step::id::MAIN1;
        if dec.kind == DecisionKind::Priority && dec.seat == 0 && main1 {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let count = legal::fill(&mut cx, f, k);
    let at = (0..count).find(|&i| legal::nth(&mut cx, f, k, i).is_some_and(|c| class_of(c) == class::CAST));
    assert_eq!(armed.disarm(), 0);
    let Some(i) = at else { return (false, false) };
    let o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, i as u16).unwrap();
    let on_stack = g.slots.iter().any(|s| s.zone == zone::stack(4));
    let at_priority = matches!(o, Outcome::Decision(n) if n.kind == DecisionKind::Priority);
    (true, on_stack && at_priority)
}

/// CR 601.2g, 605.3a, 106.1: a source whose mana ability costs `{1}` and adds three units of three
/// colours is counted once another source can pay that `{1}`, net of it, and its three units are
/// exactly those colours. With a cost-free `{T}` ability beside it the source makes one or the
/// other. In both slot orders, with and without `flex_mana`. `(battlefield, cost, listed)`.
#[test]
fn a_paid_source_of_three_colours_is_counted_net_of_its_cost() {
    let cases: &[(&[u16], Pips, bool)] = &[
        // Its cost paid by a land's {C}.
        (&[TRIO, WASTE], pips(0, 0, 0, 0, 0, 3), true),
        (&[WASTE, TRIO], pips(0, 0, 0, 0, 0, 3), true),
        (&[TRIO, WASTE], pips(0, 1, 1, 1, 0, 0), true),
        (&[TRIO, FOREST], pips(0, 1, 0, 1, 0, 1), true),
        (&[TRIO, WASTE, FOREST], pips(0, 1, 1, 1, 1, 0), true),
        // Net of its cost: the {C} is spent; and exactly its colours.
        (&[TRIO, WASTE], pips(0, 0, 0, 0, 0, 4), false),
        (&[TRIO, WASTE], pips(0, 2, 1, 0, 0, 0), false),
        (&[TRIO, WASTE], pips(1, 1, 1, 0, 0, 0), false),
        (&[TRIO, FOREST], pips(0, 1, 1, 1, 1, 0), false),
        // Nothing pays its cost.
        (&[TRIO], pips(0, 0, 0, 0, 0, 2), false),
        (&[TRIO], pips(0, 1, 1, 0, 0, 0), false),
        // A second paid source beside it: the lens's {C} pays the cost.
        (&[TRIO, LENS], pips(0, 0, 0, 0, 0, 3), true),
        (&[LENS, TRIO], pips(0, 1, 1, 1, 0, 0), true),
        (&[TRIO, LENS], pips(0, 0, 0, 0, 0, 4), false),
        // A chain: the first source's units pay the second's cost.
        (&[TRIO, TRIO, WASTE], pips(0, 0, 0, 0, 0, 5), true),
        (&[TRIO, TRIO, WASTE], pips(0, 1, 2, 2, 0, 0), true),
        (&[TRIO, TRIO, WASTE], pips(0, 0, 0, 0, 0, 6), false),
        (&[TRIO, TRIO, WASTE], pips(0, 2, 2, 2, 0, 0), false),
        // One {T}: the cost-free {C} or the three colours, never both.
        (&[SPIRE, WASTE], pips(1, 1, 1, 0, 0, 0), true),
        (&[WASTE, SPIRE], pips(0, 0, 0, 0, 0, 3), true),
        (&[SPIRE], pips(1, 1, 1, 0, 0, 0), false),
        (&[SPIRE, WASTE], pips(1, 1, 1, 0, 0, 1), false),
        (&[SPIRE, WASTE], pips(0, 0, 0, 0, 0, 4), false),
    ];
    let mut wrong = Vec::new();
    for flex in [false, true] {
        for &(cards, cost, want) in cases {
            let (listed, cast) = run(cards, cost, flex);
            if listed != want || cast != listed {
                wrong.push((cards, cost, flex, want, listed, cast));
            }
        }
    }
    assert!(wrong.is_empty(), "(battlefield, cost, flex, want, listed, cast): {wrong:?}");
}

/// CR 601.2g-h, 702.126a: improvise taps artifacts once the mana abilities are done, so an
/// artifact sacrificed for its mana is not there to tap: beside a colourless land the source
/// pays three of an improvise spell's generic, never four. With and without `flex_mana`.
#[test]
fn a_source_sacrificed_for_mana_does_not_also_improvise() {
    let cases: &[(&[u16], Pips, bool)] = &[
        (&[TRIO, WASTE], pips(0, 0, 0, 0, 0, 3), true),
        (&[TRIO, WASTE], pips(0, 0, 0, 0, 0, 4), false),
        (&[WASTE, TRIO], pips(0, 1, 1, 1, 0, 1), false),
        // Without its mana ability it improvises: one generic and the land's.
        (&[TRIO, WASTE], pips(0, 0, 0, 0, 0, 2), true),
    ];
    let mut wrong = Vec::new();
    for flex in [false, true] {
        for &(cards, cost, want) in cases {
            let (listed, cast) = run_with(cards, cost, flex, true);
            if listed != want || cast != listed {
                wrong.push((cards, cost, flex, want, listed, cast));
            }
        }
    }
    assert!(wrong.is_empty(), "(battlefield, cost, flex, want, listed, cast): {wrong:?}");
}
