//! The engine's half of `payable_search`: the invented cards as a card program, and the question
//! put to the priority listing.

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::control::question::{self, Skip};
use gx_core::judge::{Answer, Plan};
use gx_core::legal::{self, class, class_of};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{self as pf, Atom, Filter, atom, cmp};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, On, Pips, Spell, Trigger, leg, mana_bit, seat, this};
use gx_prog::spell_legs::EXILE_FROM_GRAVEYARD;
use gx_state::event::{Event, emit::open_mark, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

use super::{Act, Amount, CARDS, Cost, Mode, Pool};

/// The spell asked about, and a card with nothing on it. Card `i` of [`CARDS`] is `FIRST + i`.
const SPELL: u16 = 1;
const FILL: u16 = 2;
const FIRST: u16 = 3;

/// A leg of `kind` taking `n` objects of the card types `types` (0: any).
const fn of(kind: u8, n: u16, types: u16) -> Leg {
    let mut f = Filter::ANY;
    if types != 0 {
        let m = (types as u128) << pf::sig::TYPES;
        let c = &mut f.clauses[0];
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg { kind, n, filter: f }
}
/// "Creatures you control" (CR 109.2, 109.5).
fn creatures() -> Filter {
    let zone = u128::from(gx_view::ce::part::zone_bit::BATTLEFIELD) << pf::sig::ZONE;
    let lit = u128::from(ty::CREATURE) << pf::sig::TYPES | zone;
    let mut f = Filter::ANY;
    f.clauses[0] = pf::Clause { mask: lit, want: lit, patch: pf::patch::CTRL_EQ };
    f.n = 1;
    f.with_reads()
}
/// "Cards in your graveyard" (CR 404.1, 108.3).
fn dead() -> Filter {
    let lit = u128::from(gx_view::ce::part::zone_bit::GRAVEYARD) << pf::sig::ZONE;
    let mut f = Filter::ANY;
    f.clauses[0] = pf::Clause { mask: lit, want: lit, patch: pf::patch::OWNER_EQ };
    f.n = 1;
    f.with_reads()
}
static SELF: [Leg; 1] = [of(leg::SACRIFICE_SELF, 1, 0)];
static SAC_CREATURE: [Leg; 1] = [of(leg::SACRIFICE, 1, ty::CREATURE)];
static SAC_ARTIFACT: [Leg; 1] = [of(leg::SACRIFICE, 1, ty::ARTIFACT)];
static TAP_CREATURE: [Leg; 1] = [of(leg::TAP_UNTAPPED, 1, ty::CREATURE)];
static TAP_ARTIFACT: [Leg; 1] = [of(leg::TAP_UNTAPPED, 1, ty::ARTIFACT)];
static DISCARD: [Leg; 1] = [of(leg::DISCARD, 1, 0)];
static YARD: [Leg; 1] = [of(EXILE_FROM_GRAVEYARD, 1, 0)];
/// "Two other cards" (CR 109.2).
static TWO_OTHERS: [Leg; 1] = {
    let mut l = of(EXILE_FROM_GRAVEYARD, 2, 0);
    l.filter.n = 1;
    l.filter.atoms_n = 1;
    l.filter.atoms[0] = Atom { kind: atom::SOURCE, cmp: cmp::NE, value: 1, clauses: 1 };
    [l]
};
static SAC_SOUND: [Leg; 1] = {
    let mut l = of(leg::SACRIFICE, 1, ty::CREATURE);
    l.filter.atoms_n = 1;
    l.filter.atoms[0] = Atom { kind: atom::TOUGHNESS, cmp: cmp::GE, value: 1, clauses: 1 };
    [l]
};
/// One counter of kind `0x76`, -0/-1.
static COUNTER: [Leg; 2] = [of(leg::ADD_COUNTERS_SELF, 0x7601, 0), of(leg::ONCE_PER_TURN, 1, 0)];
static WHILE_SOUND: [Leg; 1] = [Leg { kind: leg::REQUIRES_CONTROL, ..SAC_SOUND[0] }];
static SAC_TWO: [Leg; 1] = [of(leg::SACRIFICE, 2, ty::CREATURE)];
static TAP_TWO: [Leg; 1] = [of(leg::TAP_UNTAPPED, 2, ty::CREATURE)];
static LIFE: [Leg; 1] = [of(leg::LIFE, 2, 0)];

fn legs(cost: Cost) -> &'static [Leg] {
    match cost {
        Cost::None => &[],
        Cost::Itself => &SELF,
        Cost::Sacrifice(t) if t == ty::CREATURE => &SAC_CREATURE,
        Cost::Sacrifice(_) => &SAC_ARTIFACT,
        Cost::TapCreature => &TAP_CREATURE,
        Cost::Discard => &DISCARD,
        Cost::ExileFromYard => &YARD,
        Cost::TwoLife => &LIFE,
        Cost::SacrificeTwo => &SAC_TWO,
        Cost::TapTwo => &TAP_TWO,
        Cost::Counter => &COUNTER,
        Cost::SacrificeSound => &SAC_SOUND,
        Cost::WhileSound => &WHILE_SOUND,
    }
}

/// "Add two mana of different colors" as `gx-compile` writes it, the units of the five colours at `k0`
/// to `k4`.
const TWO: &str = "\
    CHOOSE_VALUE r0, #260, ctx.controller\n\
    EQ r1, r0, #0\n\
    JUMP_IF_NOT r1, #19\n\
    ADD_MANA ctx.controller, k0\n\
    CHOOSE_VALUE r0, #260, ctx.controller\n\
    EQ r1, r0, #0\n\
    JUMP_IF_NOT r1, #9\n\
    ADD_MANA ctx.controller, k1\n\
    JUMP #45\n\
    EQ r1, r0, #1\n\
    JUMP_IF_NOT r1, #13\n\
    ADD_MANA ctx.controller, k2\n\
    JUMP #45\n\
    EQ r1, r0, #2\n\
    JUMP_IF_NOT r1, #17\n\
    ADD_MANA ctx.controller, k3\n\
    JUMP #45\n\
    ADD_MANA ctx.controller, k4\n\
    JUMP #45\n\
    EQ r1, r0, #1\n\
    JUMP_IF_NOT r1, #33\n\
    ADD_MANA ctx.controller, k1\n\
    CHOOSE_VALUE r0, #259, ctx.controller\n\
    EQ r1, r0, #0\n\
    JUMP_IF_NOT r1, #27\n\
    ADD_MANA ctx.controller, k2\n\
    JUMP #45\n\
    EQ r1, r0, #1\n\
    JUMP_IF_NOT r1, #31\n\
    ADD_MANA ctx.controller, k3\n\
    JUMP #45\n\
    ADD_MANA ctx.controller, k4\n\
    JUMP #45\n\
    EQ r1, r0, #2\n\
    JUMP_IF_NOT r1, #43\n\
    ADD_MANA ctx.controller, k2\n\
    CHOOSE_VALUE r0, #258, ctx.controller\n\
    EQ r1, r0, #0\n\
    JUMP_IF_NOT r1, #41\n\
    ADD_MANA ctx.controller, k3\n\
    JUMP #45\n\
    ADD_MANA ctx.controller, k4\n\
    JUMP #45\n\
    ADD_MANA ctx.controller, k3\n\
    ADD_MANA ctx.controller, k4\n\
    RET";

/// The colour index of each place of a [`Pool`]: black, red, green, colourless.
const COLOUR: [u8; 4] = [2, 3, 4, 5];

/// The face and the mode of the cast the action names (`cast::operand`), and whether the spell is in
/// the graveyard.
fn action(mode: Mode) -> (u32, bool) {
    match mode {
        Mode::Plain | Mode::Convoke | Mode::Sacrifice | Mode::Alternative => (0, false),
        Mode::Flashback | Mode::FlashbackSacrifice => (0x80, true),
        Mode::Escape => (0x93, true),
        Mode::Half => (0x12, false),
    }
}

/// The invented cards and the spell, for one question.
struct Book {
    ops: [Op; 2],
    /// The routines of [`Amount::PerCreature`] and [`Amount::PerDead`], of [`Amount::WithThree`] and of
    /// [`Amount::Different`].
    grows: [Vec<Op>; 3],
    /// `made[card][ability]`: the mana word the ability adds; before it what the routine counts,
    /// after it one unit more or twice the word.
    made: Vec<Vec<Vec<u32>>>,
    cost: Pips,
    casting: Option<Casting>,
    flex: bool,
}

impl Book {
    fn new((b, r, g, n): (u8, u8, u8, u8), mode: Mode, flex: bool) -> Self {
        let mut ops = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut ops).unwrap();
        let routine = |text: &str| {
            let mut ops = vec![Op::ZERO; 64];
            let n = assemble(text, &mut ops).unwrap();
            ops.truncate(n);
            ops
        };
        let at = creatures().words();
        assert_eq!(at, dead().words(), "one routine counts either");
        let each = format!(
            "COUNT r0, #0\nMUL r1, r0, k{}\nADD r1, r1, k{at}\nADD_MANA ctx.controller, r1\nRET",
            at + 1
        );
        let three = format!(
            "COUNT r0, #0\nLE r0, #3, r0\nJUMP_IF r0, #5\nADD_MANA ctx.controller, k{at}\nJUMP #6\n\
             ADD_MANA ctx.controller, k{}\nRET",
            at + 1
        );
        let grows = [routine(&each), routine(&three), routine(TWO)];
        let word = |a: &Act| {
            let i = a.made.iter().position(|&n| n > 0).unwrap();
            let of = |n: u8| mana::word(mana::key(0, COLOUR[i], mana::GENERIC), n);
            let mut words = vec![0; at];
            let counted = if a.amount == Amount::PerDead { dead() } else { creatures() };
            counted.encode(&mut words);
            match a.amount {
                Amount::Printed => words = vec![of(a.made[i])],
                Amount::PerCreature | Amount::PerDead => words.extend([of(0), of(a.made[i]) - of(0)]),
                Amount::Different => {
                    let one = |ty| mana::word(mana::key(0, ty, mana::GENERIC), 1);
                    words = (0..5).map(one).collect();
                }
                Amount::WithThree => words.extend([of(a.made[i]), of(2 * a.made[i])]),
            }
            words
        };
        let made = CARDS.iter().map(|c| c.acts.iter().map(word).collect()).collect();
        let mut cost = [0; 8];
        (cost[2], cost[3], cost[4], cost[GENERIC]) = (b, r, g, n);
        let casting = match mode {
            Mode::Plain | Mode::Half => None,
            Mode::Flashback => Some(Casting { flags: flag::FLASHBACK, pips: cost, ..Casting::NONE }),
            Mode::FlashbackSacrifice => Some(Casting {
                flags: flag::FLASHBACK,
                pips: cost,
                alt: SAC_CREATURE[0],
                ..Casting::NONE
            }),
            Mode::Alternative => Some(Casting {
                flags: flag::ALTERNATIVE,
                pips: cost,
                alt: TAP_ARTIFACT[0],
                ..Casting::NONE
            }),
            Mode::Escape => Some(Casting {
                flags: flag::ESCAPE,
                pips: cost,
                alt: TWO_OTHERS[0],
                ..Casting::NONE
            }),
            Mode::Convoke => Some(Casting {
                flags: flag::TAP_PAY,
                pips: [1, 1, 1, 1, 1, 0, 0, 1],
                per_types: ty::CREATURE,
                ..Casting::NONE
            }),
            Mode::Sacrifice => Some(Casting {
                flags: flag::ADDITIONAL,
                alt: SAC_CREATURE[0],
                ..Casting::NONE
            }),
        };
        if mode == Mode::Alternative {
            cost[GENERIC] = 99;
        }
        Self { ops, grows, made, cost, casting, flex }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        if let Some(card) = c.checked_sub(FIRST).and_then(|i| CARDS.get(usize::from(i))) {
            f.types = card.types;
            if card.types & ty::CREATURE != 0 {
                (f.power, f.toughness) = (1, 1);
            }
        }
        f.name = u32::from(c);
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        (s.cost, s.ops, s.regs, s.routine) = (self.cost, &self.ops[1..], 1, SPELL);
        Some(s)
    }
    fn has_casting(&self) -> bool {
        self.casting.is_some()
    }
    fn casting(&self, c: u16, face: u8) -> &[Casting] {
        if c == SPELL && face == 0 { self.casting.as_slice() } else { &[] }
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let at = usize::from(c.checked_sub(FIRST)?);
        let act = CARDS.get(at)?.acts.get(usize::from(i))?;
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) =
            (act.tap, mana_bit(false, true, false, false), legs(act.cost));
        a.cost[GENERIC] = act.fee;
        a.effect.ops = match act.amount {
            Amount::Printed => &self.ops,
            Amount::PerCreature | Amount::PerDead => &self.grows[0],
            Amount::WithThree => &self.grows[1],
            Amount::Different => &self.grows[2],
        };
        (a.effect.consts, a.effect.regs) = (&self.made[at][usize::from(i)], 2);
        a.effect.routine = 100 + 4 * c + u16::from(i);
        Some(a)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let r = r.checked_sub(100)?;
        self.ability(r / 4, 0, (r % 4) as u8)
    }
    fn trigger(&self, c: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        let name = c.checked_sub(FIRST).and_then(|k| CARDS.get(usize::from(k)))?.name;
        (name == "EAR" && i == 0).then_some(())?;
        let effect = Spell { ops: &self.ops[1..], regs: 1, routine: 900, ..Spell::EMPTY };
        Some(Trigger { on: On::Discard, seat: seat::ANY, this: this::ANY, filter: Filter::ANY, effect })
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        let ear = CARDS.iter().position(|c| c.name == "EAR").unwrap();
        (r == 900).then(|| self.trigger(FIRST + ear as u16, 0, 0)).flatten()
    }
    fn features(&self) -> Features {
        Features { flex_mana: self.flex, triggers: true, ..Features::NONE }
    }
}

type St = n4::Store;
type Cx<'a, 'b> = Ctx<'a, 'b, Undo, (), St, StoreRng>;

/// A game at its first priority, copied for each question.
pub struct Table {
    store: Box<St>,
    derived: Box<n4::Derived>,
    asked: Decision,
}

impl Table {
    /// Four seats at `life`, each with a hand and a library of cards that do nothing.
    pub fn new(life: u32) -> Self {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
        let x = &mut *Box::new(Scratch::ZERO);
        let book = Book::new((0, 0, 0, 0), Mode::Plain, false);
        let decks = [&[FILL; 20][..]; 4];
        g.set_rng(&Xoshiro256::from_seed(5));
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &book, x);
        {
            let mut cx = Cx::new(&mut *g, &mut *d, &mut log, &mut env);
            let setup = game::Setup { decks: &decks, life, format: 0 };
            game::start(&mut cx, &setup).unwrap();
        }
        let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
        let asked = loop {
            let Outcome::Decision(dec) = o else { panic!("{o:?}") };
            if dec.kind == DecisionKind::Priority {
                break dec;
            }
            o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0)
                .unwrap();
        };
        Self { store: g, derived: d, asked }
    }

    /// Whether the seat with priority is offered the spell at `cost`, with `cards` (places in
    /// [`CARDS`]) on its battlefield in slot order, the spell and `hand` other cards in its hand
    /// and `yard` cards in its graveyard.
    pub fn listed(
        &self,
        cards: &[usize],
        cost: (u8, u8, u8, u8),
        (mode, flex): (Mode, bool),
        (hand, yard): (u8, u8),
    ) -> bool {
        self.put(cards, cost, (mode, flex), (hand, yard), |cx, dec, _| {
            let f = cx.frame(dec.frame).unwrap();
            let count = legal::fill(cx, f, dec.kind);
            (0..count).any(|i| class_of(legal::nth(cx, f, dec.kind, i).unwrap()) == class::CAST)
        })
    }

    /// [`Table::listed`] for a plain cast, and whether the store is as it was before, byte for byte;
    /// `full`: with every undo mark of the store taken.
    pub fn untouched(
        &self,
        cards: &[usize],
        cost: (u8, u8, u8, u8),
        (hand, yard): (u8, u8),
        full: bool,
    ) -> (bool, bool) {
        // Its memory is there before the call, which allocates nothing.
        let mut before = self.store.clone();
        self.put(cards, cost, (Mode::Plain, false), (hand, yard), |cx, dec, _| {
            while full && open_mark::<Undo, (), St>(cx.g, cx.log).is_ok() {}
            (*before).clone_from(cx.g);
            let f = cx.frame(dec.frame).unwrap();
            let count = legal::fill(cx, f, dec.kind);
            let cast = |i| class_of(legal::nth(cx, f, dec.kind, i).unwrap()) == class::CAST;
            ((0..count).any(cast), *cx.g == *before)
        })
    }

    /// What the payment judge says of the spell on the same board, asked before it is begun, and
    /// how often it called the matcher; an error where it is not asked.
    pub fn judged(
        &self,
        cards: &[usize],
        cost: (u8, u8, u8, u8),
        (mode, flex): (Mode, bool),
        (hand, yard): (u8, u8),
    ) -> Result<(Answer, u16), Skip> {
        let (way, _) = action(mode);
        self.put(cards, cost, (mode, flex), (hand, yard), |cx, dec, slot| {
            let a = question::play(cx, dec.seat, legal::code(class::CAST, u32::from(slot) << 8 | way), 0)?;
            let mut plan = Plan::NONE;
            Ok((a.ask(&mut plan), plan.leaves))
        })
    }

    /// What one question about a play on this board may spend: asked twice, and again once the plays
    /// were listed.
    pub fn parts(&self, cards: &[usize], (hand, yard): (u8, u8)) -> [u32; 3] {
        self.put(cards, (1, 0, 0, 1), (Mode::Plain, false), (hand, yard), |cx, dec, _| {
            let first = question::listing::part(cx, dec.seat).unwrap();
            let again = question::listing::part(cx, dec.seat).unwrap();
            let f = cx.frame(dec.frame).unwrap();
            assert!(legal::fill(cx, f, dec.kind) > 0);
            [first, again, question::listing::part(cx, dec.seat).unwrap()]
        })
    }

    /// Deals the board and calls `f` with the decision and the spell's slot; `f` allocates nothing.
    fn put<T>(
        &self,
        cards: &[usize],
        cost: (u8, u8, u8, u8),
        (mode, flex): (Mode, bool),
        (hand, yard): (u8, u8),
        f: impl FnOnce(&mut Cx<'_, '_>, &Decision, u16) -> T,
    ) -> T {
        let (mut g, mut d) = (self.store.clone(), self.derived.clone());
        let x = &mut *Box::new(Scratch::ZERO);
        let book = Book::new(cost, mode, flex);
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &book, x);
        let mut cx = Cx::new(&mut *g, &mut *d, &mut log, &mut env);
        let (seat, s) = (self.asked.seat, usize::from(self.asked.seat));
        // The dealt hand leaves; the board's own cards arrive, owned by the seat.
        let dealt: Vec<u32> = (0..cx.g.slots.len())
            .filter(|&i| cx.g.slots[i].zone == zone::hand(s))
            .map(|i| u32::from(cx.g.slots[i].incarnation) << 16 | i as u32)
            .collect();
        for o in dealt {
            let (b, to) = (cx.batch().unwrap(), pack_dest(zone::exile(4), Pos::Top));
            cx.emit_with(&Event::zone_move(b, o, to, Cause::Exile), &[]).unwrap();
        }
        let bf = cards.iter().map(|&c| (zone::battlefield(4), FIRST + c as u16));
        let held = (0..hand).map(|_| (zone::hand(s), FILL));
        let gone = (0..yard).map(|_| (zone::graveyard(s), FILL));
        let from = if action(mode).1 { zone::graveyard(s) } else { zone::hand(s) };
        let spell = [(from, SPELL)];
        for (k, (z, card)) in bf.chain(spell).chain(held).chain(gone).enumerate() {
            let (b, to) = (cx.batch().unwrap(), pack_dest(z, Pos::Bottom));
            let ev = Event::zone_move(b, 300 + k as u32, to, Cause::Create).with_b(card.into());
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_owner(seat);
            if z == zone::battlefield(4) {
                sl.set_controller(seat);
                sl.status &= !(status::SICK | status::TAPPED | status::TOKEN);
            }
        }
        let slot = cx.g.slots.iter().position(|x| x.zone == from && x.card == SPELL);
        let slot = slot.unwrap() as u16;
        let armed = gx_alloc::check::arm();
        let out = f(&mut cx, &self.asked, slot);
        assert_eq!(armed.disarm(), 0);
        out
    }
}

/// The mana of a [`Pool`], for the reader of a failure.
pub fn total(p: Pool) -> u8 {
    p.iter().sum()
}
