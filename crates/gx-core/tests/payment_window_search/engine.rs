//! The engine's half of `payment_window_search`: the invented cards as a card program, and a game
//! that stands in a payment, copied for each answer.

use gx_compile::layout::types as ty;
use gx_core::control::activate;
use gx_core::control::cast::stage;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng};
use gx_core::control::{apply, game, question, spend, step};
use gx_core::judge::{Answer, Yield};
use gx_core::legal;
use gx_prog::casting::{Casting, flag};
use gx_prog::combat::{Check, Kind, Scope};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{OPTION_BASE, assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_prog::spell_legs::{self, EXILE_FROM_GRAVEYARD};
use gx_state::event::{Event, EventKind, emit::set_decision, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::event::emit::open_mark;
use gx_state::journal::{NoJournal, Undo};
use gx_state::{rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Part, Program, Static, features::Features, static_cond};

#[path = "battle.rs"]
mod battle;

use super::own::{Own, is_source};
use super::{Act, CARDS, Cost, Made, Mode, Pool, Start, counters, limits};

/// The spell paid for, the permanent whose ability is paid for ([`Mode::Relic`]), and a card with
/// nothing on it. Card `i` of [`CARDS`] is `FIRST + i`.
const SPELL: u16 = 1;
const RELIC: u16 = 2;
const FILL: u16 = 3;
const FIRST: u16 = 4;
/// "Creatures can't attack you unless their controller pays {2} for each of them."
const TOLL: u16 = 99;
static TOLLS: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::AttackingYou,
    flags: 0,
    pips: [0, 0, 0, 0, 0, 0, 0, super::attack::TOLL],
    who: Filter::ANY,
    by: Filter::ANY,
    ..Check::NONE
}];

/// A creature that costs its controller's opponents mana to block (CR 509.1d).
static RAIDER: [Check; 1] = [Check {
    kind: Kind::BlockCost,
    scope: Scope::BlockingThis,
    ..TOLLS[0]
}];

/// A leg of `kind` taking `n` objects of the card types `types` (0: any).
pub const fn of(kind: u8, n: u16, types: u16) -> Leg {
    let mut f = Filter::ANY;
    if types != 0 {
        let m = (types as u128) << pf::sig::TYPES;
        let c = &mut f.clauses[0];
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg { kind, n, filter: f }
}
static SELF: [Leg; 1] = [of(leg::SACRIFICE_SELF, 1, 0)];
static SAC_CREATURE: [Leg; 1] = [of(leg::SACRIFICE, 1, ty::CREATURE)];
static SAC_ARTIFACT: [Leg; 1] = [of(leg::SACRIFICE, 1, ty::ARTIFACT)];
static TAP_ONE: [Leg; 1] = [of(leg::TAP_UNTAPPED, 1, ty::CREATURE)];
static TAP_AND_SELF: [Leg; 2] = [TAP_ONE[0], SELF[0]];
static TAP_TWO: [Leg; 1] = [of(leg::TAP_UNTAPPED, 2, ty::CREATURE)];
static DISCARD: [Leg; 1] = [of(leg::DISCARD, 1, 0)];
static YARD: [Leg; 1] = [of(EXILE_FROM_GRAVEYARD, 1, 0)];
static COUNTER: [Leg; 1] = [of(leg::REMOVE_COUNTERS_SELF, counters::word(1), 0)];
static LIFE: [Leg; 1] = [of(leg::LIFE, 2, 0)];
static UNTAP: [Leg; 1] = [of(spell_legs::UNTAP_SELF, 1, 0)];
static TWICE: [Leg; 1] = [of(spell_legs::MAX_PER_TURN, 2, 0)];

fn legs(cost: Cost) -> &'static [Leg] {
    match cost {
        Cost::None => &[],
        Cost::Itself => &SELF,
        Cost::Sacrifice(t) if t == ty::CREATURE => &SAC_CREATURE,
        Cost::Sacrifice(_) => &SAC_ARTIFACT,
        Cost::Tap(1) => &TAP_ONE,
        Cost::Tap(_) => &TAP_TWO,
        Cost::Discard => &DISCARD,
        Cost::Exile => &YARD,
        Cost::TwoLife => &LIFE,
        Cost::Big => &battle::BIG,
        Cost::Counters(_) => &COUNTER,
        Cost::Untap(_) => &UNTAP,
        Cost::Twice => &TWICE,
    }
}

/// The colour index of each place of a [`Pool`]: black, red, green, colourless.
const COLOUR: [u8; 4] = [2, 3, 4, 5];
/// The restriction class of mana that pays for abilities only (CR 106.6; `control::admit`).
const BOUND: u8 = 1;

fn word(class: u8, at: usize, n: u8) -> u32 {
    mana::word(mana::key(class, COLOUR[at], mana::GENERIC), n)
}

/// `n` units, each of black, red or green as the player picks while the ability resolves.
fn each(n: u8) -> Vec<Op> {
    let mut t = String::new();
    for _ in 0..n {
        let at = t.lines().count();
        t += &format!(
            "CHOOSE_VALUE r0, #{}, ctx.controller\nEQ r1, r0, #0\nJUMP_IF_NOT r1, #{}\n\
             ADD_MANA ctx.controller, k0\nJUMP #{end}\nEQ r1, r0, #1\nJUMP_IF_NOT r1, #{}\n\
             ADD_MANA ctx.controller, k1\nJUMP #{end}\nADD_MANA ctx.controller, k2\n",
            OPTION_BASE + 3,
            at + 5,
            at + 9,
            end = at + 10,
        );
    }
    t += "RET";
    let mut ops = vec![Op::ZERO; t.lines().count()];
    assemble(&t, &mut ops).unwrap();
    ops
}

/// The invented cards and what is paid for, for one payment.
struct Book {
    /// The operations of an ability that adds one kind of mana, of one with 1 or 2 picks, and of
    /// one that also loses 1 life.
    ops: [Vec<Op>; 4],
    consts: Vec<Vec<Vec<u32>>>,
    cost: Pips,
    casting: Option<Casting>,
    flex: bool,
    /// A [`TOLL`] is about.
    toll: bool,
    /// It is a creature that costs mana to block.
    raid: bool,
    /// It works only while it is untapped, though it does nothing (CR 611.3a): the board reads what
    /// is tapped.
    reads: bool,
    /// A part of a cost the cards do not tell of while the judge is asked.
    forgets: Option<Cost>,
    /// The card with the ability of [`Mode::Given`], [`Mode::Chosen`] or [`Mode::Drum`], what that
    /// costs, and whether it has {T}.
    given: Option<(usize, &'static [Leg], bool)>,
    /// The ability with a cost of its own, and that cost.
    own: Option<(Own, Vec<Leg>)>,
}

impl Book {
    fn new((b, r, g, n): (u8, u8, u8, u8), mode: Mode, board: &[usize]) -> Self {
        let mut one = vec![Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut one).unwrap();
        let mut hurts = vec![Op::ZERO; 3];
        let text = "ADD_MANA ctx.controller, k0\nLOSE_LIFE ctx.controller, #1\nRET";
        assemble(text, &mut hurts).unwrap();
        let made = |a: &Act| match a.made {
            Made::Any(_) => (0..3).map(|k| word(0, k, 1)).collect(),
            Made::None => vec![0],
            Made::Of(p) | Made::Hurts(p) | Made::Bound(p) => {
                let at = p.iter().position(|&n| n > 0).unwrap();
                vec![word(
                    if matches!(a.made, Made::Bound(_)) {
                        BOUND
                    } else {
                        0
                    },
                    at,
                    p[at],
                )]
            }
        };
        let consts = CARDS
            .iter()
            .map(|c| c.acts.iter().map(made).collect())
            .collect();
        let mut cost = [0; 8];
        (cost[2], cost[3], cost[4], cost[GENERIC]) = (b, r, g, n);
        let casting = match mode {
            Mode::Plain | Mode::Relic | Mode::Given | Mode::ByHand | Mode::Chosen | Mode::Drum | Mode::DrumByHand | Mode::Own(_) => None,
            Mode::Convoke => Some(Casting {
                flags: flag::TAP_PAY,
                pips: [1, 1, 1, 1, 1, 0, 0, 1],
                per_types: ty::CREATURE,
                ..Casting::NONE
            }),
            Mode::Delve => Some(Casting {
                flags: flag::DELVE,
                ..Casting::NONE
            }),
            Mode::Life => Some(Casting {
                flags: flag::ADDITIONAL,
                alt: LIFE[0],
                ..Casting::NONE
            }),
            Mode::Sacrifice => Some(Casting {
                flags: flag::ADDITIONAL,
                alt: SAC_CREATURE[0],
                ..Casting::NONE
            }),
        };
        // What the compiler sets: some card has two mana abilities that cost `{T}` alone.
        let free = |a: &&Act| a.tap && a.pay == 0 && a.cost == Cost::None;
        let flex = board
            .iter()
            .any(|&c| CARDS[c].acts.iter().filter(free).count() > 1);
        Self {
            ops: [one, each(1), each(2), hurts],
            consts,
            cost,
            casting,
            flex,
            toll: false,
            raid: false,
            reads: false,
            forgets: None,
            given: board.last().and_then(|&c| match mode {
                Mode::Given | Mode::ByHand => Some((c, &SELF[..], false)),
                Mode::Chosen => Some((c, &SAC_CREATURE[..], true)),
                Mode::Drum | Mode::DrumByHand => Some((c, &TAP_AND_SELF[..], false)),
                _ => None,
            }),
            own: match mode {
                Mode::Own(o) => Some((o, o.legs())),
                _ => None,
            },
        }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = if matches!(c, RELIC | TOLL) {
            ty::ENCHANTMENT
        } else {
            0
        };
        let mut f = Face {
            types,
            ..Face::default()
        };
        if let Some(card) = c.checked_sub(FIRST).and_then(|i| CARDS.get(usize::from(i))) {
            f.types = card.types;
            // Black, red and green, of the five colours in order.
            f.colours = card.hues() << 2;
            if card.types & ty::CREATURE != 0 {
                (f.power, f.toughness) = (if c == battle::SWARM { 5 } else { 1 }, 1);
            }
        }
        if c == TOLL && self.raid {
            (f.types, f.power, f.toughness) = (ty::CREATURE, 1, 1);
        }
        f.name = u32::from(c);
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        (s.cost, s.ops, s.regs, s.routine) = (self.cost, &self.ops[0][1..], 1, SPELL);
        Some(s)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn has_casting(&self) -> bool {
        self.casting.is_some()
    }
    fn casting(&self, c: u16, face: u8) -> &[Casting] {
        if c == SPELL && face == 0 {
            self.casting.as_slice()
        } else {
            &[]
        }
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        a.effect.routine = 100 + 4 * c + u16::from(i);
        if c == RELIC && i == 0 {
            (a.cost, a.costs) = (self.cost, &TAP_ONE);
            (a.effect.ops, a.effect.regs) = (&self.ops[0][1..], 1);
            return Some(a);
        }
        let at = usize::from(c.checked_sub(FIRST)?);
        let card = CARDS.get(at)?;
        let acts = card.acts;
        if let Some((_, legs, tap)) = self.given.filter(|g| g.0 == at && usize::from(i) == acts.len()) {
            (a.cost, a.costs, a.tap) = (self.cost, legs, tap);
            (a.effect.ops, a.effect.regs) = (&self.ops[0][1..], 1);
            return Some(a);
        }
        if let Some((own, legs)) = &self.own
            && is_source(card.name)
            && usize::from(i) == acts.len()
        {
            (a.tap, a.costs, a.cost) = (own.tap, legs, self.cost);
            (a.effect.ops, a.effect.regs) = (&self.ops[0][1..], 1);
            return Some(a);
        }
        let act = acts.get(usize::from(i))?;
        (a.tap, a.costs) = (act.tap, legs(act.cost));
        a.cost[act.only().map_or(GENERIC, |k| COLOUR[usize::from(k)].into())] = act.pay;
        if self.forgets == Some(act.cost) {
            a.costs = &[];
        }
        a.mana = mana_bit(false, act.made != Made::None, false, false);
        let picks = match act.made {
            Made::Any(n) => n,
            Made::Hurts(_) => 3,
            Made::Of(_) | Made::Bound(_) | Made::None => 0,
        };
        (a.effect.ops, a.effect.consts) = (
            &self.ops[usize::from(picks)],
            &self.consts[at][usize::from(i)],
        );
        a.effect.regs = 2;
        Some(a)
    }
    /// As the compiled cards have it: without it the window's cheap test never says that a payment stands.
    fn plain_mana_word(&self, c: u16, f: u8, i: u8) -> Option<Option<(u32, u8)>> {
        let ab = self.ability(c, f, i);
        Some(ab.and_then(|ab| Some((activate::plain_ability_word(&ab, false)?, ab.identity))))
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let r = r.checked_sub(100)?;
        self.ability(r / 4, 0, (r % 4) as u8)
    }
    fn mana_with_prev(&self, r: u16) -> bool {
        let Some(r) = r.checked_sub(100) else {
            return false;
        };
        let (c, i) = (r / 4, (r % 4) as u8);
        let Some(card) = c.checked_sub(FIRST).and_then(|k| CARDS.get(usize::from(k))) else {
            return false;
        };
        match card.name {
            limits::MARKED | "URN" | "KEY" | "M_ANY" | "BEACON" | "PRISM" | "SPLIT" | "SPLIT2" => {
                i > 0
            }
            "SHRINE" | "TEMPLE" => i == 1,
            _ => false,
        }
    }
    fn statics(&self, c: u16, _: u8) -> &[Static] {
        battle::statics(c, self.reads)
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, c: u16, _: u8, _: u8) -> u8 {
        match c {
            battle::ECHO => static_cond::CONTROLS_AT_LEAST,
            battle::SWARM => static_cond::NONE,
            _ => static_cond::SOURCE_UNTAPPED,
        }
    }
    fn static_cond_arg(&self, c: u16, _: u8, _: u8) -> (u16, u8) {
        if c == battle::ECHO { (ty::LAND, 1 | static_cond::NOT) } else { (0, 0) }
    }
    fn static_cond_filter(&self, c: u16, _: u8, _: u8) -> Option<&Filter> {
        (c == battle::ECHO).then_some(&battle::UNTAPPED)
    }
    fn has_count_status(&self) -> bool {
        true
    }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        battle::part(r, i)
    }
    fn has_combat_checks(&self) -> bool {
        self.toll
    }
    fn combat_checks(&self, c: u16, _: u8) -> &[Check] {
        match c {
            TOLL if self.raid => &RAIDER,
            TOLL => &TOLLS,
            _ => &[],
        }
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.flex,
            ..Features::NONE
        }
    }
}

type St = n4::Store;
type Cx<'a, 'b> = Ctx<'a, 'b, NoJournal, (), St, StoreRng>;

/// A position of the game and the decision it stands at.
#[derive(Clone)]
pub struct Spot {
    g: Box<St>,
    d: Box<n4::Derived>,
    pub asked: Decision,
}

/// What an object of an answer is on the board.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Object {
    /// The permanent at this place of the board.
    Permanent(u8),
    Hand,
    Yard,
}

/// What can be read of a position: the permanents tapped and gone, the cards in hand and in the
/// graveyard, the life, and the pool, unrestricted and for abilities only.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Seen {
    pub tapped: u8,
    pub gone: u8,
    pub hand: u8,
    pub yard: u8,
    pub life: u8,
    /// The counters on the source of [`counters`] while it is there.
    pub marks: u8,
    pub free: Pool,
    pub bound: Pool,
}

/// One payment to play.
pub struct Payment {
    book: Book,
    x: Box<Scratch>,
    /// The slot of each permanent of the board.
    slots: Vec<u16>,
    seat: u8,
    /// The slot of the source of [`counters`].
    marked: Option<usize>,
}

fn first(life: u32, autopay: bool) -> Spot {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let x = &mut *Box::new(Scratch::ZERO);
    let book = Book::new((0, 0, 0, 0), Mode::Plain, &[]);
    let decks = [&[FILL; 20][..]; 4];
    g.set_rng(&Xoshiro256::from_seed(5));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, x);
    let setup = game::Setup {
        decks: &decks,
        life,
        format: 0,
    };
    let mut cx = Cx::new(&mut *g, &mut *d, &mut log, &mut env);
    game::start_with(&mut cx, &setup, game::Options { autopay }).unwrap();
    let mut o = step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    loop {
        let Outcome::Decision(asked) = o else {
            panic!("{o:?}")
        };
        if asked.kind == DecisionKind::Priority {
            return Spot { g, d, asked };
        }
        o = apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, asked.tag, 0)
            .unwrap();
    }
}

thread_local!(static FIRST_PRIORITY: [Spot; 2] = [false, true].map(|a| first(super::LIFE.into(), a)));

impl Payment {
    /// The position in which the seat with priority has `cards` (places in [`CARDS`]) on its
    /// battlefield in slot order and may pay `cost`, before it says so.
    pub fn new(cards: &[usize], cost: (u8, u8, u8, u8), mode: Mode, start: &Start) -> (Self, Spot) {
        let mut at = FIRST_PRIORITY.with(|p| p[usize::from(matches!(mode, Mode::Given | Mode::Chosen | Mode::Drum))].clone());
        let (seat, s) = (at.asked.seat, usize::from(at.asked.seat));
        let mut me = Self {
            book: Book::new(cost, mode, cards),
            x: Box::new(Scratch::ZERO),
            slots: vec![],
            seat,
            marked: None,
        };
        let old = at.asked;
        let slots = me.with(&mut at, |cx| {
            // The dealt hand leaves; the board's own cards arrive, owned by the seat.
            let dealt: Vec<u32> = (0..cx.g.slots.len())
                .filter(|&i| cx.g.slots[i].zone == zone::hand(s))
                .map(|i| u32::from(cx.g.slots[i].incarnation) << 16 | i as u32)
                .collect();
            for o in dealt {
                let (b, to) = (cx.batch().unwrap(), pack_dest(zone::exile(4), Pos::Top));
                cx.emit_with(&Event::zone_move(b, o, to, Cause::Exile), &[])
                    .unwrap();
            }
            let relic = (mode == Mode::Relic).then_some((zone::battlefield(4), RELIC));
            let spell = (!mode.ability()).then_some((zone::hand(s), SPELL));
            let bf = cards
                .iter()
                .map(|&c| (zone::battlefield(4), FIRST + c as u16));
            let held = (0..start.hand).map(|_| (zone::hand(s), FILL));
            let gone = (0..start.yard).map(|_| (zone::graveyard(s), FILL));
            let mut slots = vec![];
            for (k, (z, card)) in bf
                .chain(relic)
                .chain(spell)
                .chain(held)
                .chain(gone)
                .enumerate()
            {
                let (b, to) = (cx.batch().unwrap(), pack_dest(z, Pos::Bottom));
                let ev = Event::zone_move(b, 300 + k as u32, to, Cause::Create).with_b(card.into());
                let slot = cx.emit_with(&ev, &[]).unwrap().slot;
                let sl = &mut cx.g.slots[slot as usize];
                sl.set_owner(seat);
                if z == zone::battlefield(4) {
                    sl.set_controller(seat);
                    sl.status &= !(status::SICK | status::TAPPED | status::TOKEN);
                    if k < cards.len() && limits::tapped(cards) >> k & 1 != 0 {
                        sl.status |= status::TAPPED;
                    }
                }
                slots.push(slot);
            }
            if let (Some(p), 1..) = (counters::place(cards), start.marks) {
                let ev = Event::new(EventKind::AddCounters, cx.batch().unwrap());
                let o = u32::from(cx.g.slots[usize::from(slots[p])].incarnation) << 16;
                let ev = ev.with_a(o | u32::from(slots[p]));
                cx.emit_with(&ev.with_c(counters::put(start.marks)), &[]).unwrap();
            }
            for (class, pool) in [(0, start.free), (BOUND, start.bound)] {
                for (k, &n) in pool.iter().enumerate().filter(|&(_, &n)| n > 0) {
                    let ev = Event::new(EventKind::AddMana, 0).with_seat(seat);
                    cx.emit_with(&ev.with_c(word(class, k, n)), &[]).unwrap();
                }
            }
            // The decision is posed again, with as many answers as there now are.
            let f = cx.frame(old.frame).unwrap();
            let n = legal::fill(cx, f, old.kind) as u16;
            let (a, b) = set_decision(old.seat, old.answerer, old.kind as u8, 0, old.frame, n);
            cx.emit_with(
                &Event::new(EventKind::SetDecision, 0).with_a(a).with_b(b),
                &[],
            )
            .unwrap();
            slots.truncate(cards.len());
            (slots, cx.decision().unwrap().unwrap())
        });
        (me.slots, at.asked) = slots;
        me.marked = counters::place(cards).map(|p| me.slots[p].into());
        (me, at)
    }

    fn with<T>(&mut self, at: &mut Spot, f: impl FnOnce(&mut Cx<'_, '_>) -> T) -> T {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Cx::new(&mut *at.g, &mut *at.d, &mut log, &mut env))
    }

    /// The codes of the answers listed at `at`.
    pub fn list(&mut self, at: &mut Spot) -> Vec<u32> {
        let (f, k) = (at.asked.frame, at.asked.kind);
        self.with(at, |cx| {
            let f = cx.frame(f).unwrap();
            let n = legal::fill(cx, f, k);
            (0..n).map(|i| legal::nth(cx, f, k, i).unwrap()).collect()
        })
    }

    /// The position after answer `i` at `at`, which stays as it is.
    /// Which mana pays the whole cost is taken as the engine would: the search asks what can
    /// still be paid, and nothing is after that.
    pub fn answer(&mut self, at: &Spot, i: usize) -> Spot {
        self.try_answer(at, i).unwrap_or_else(|e| panic!("{e}"))
    }

    /// [`Self::answer`], or why the engine refuses what it listed.
    pub fn try_answer(&mut self, at: &Spot, i: usize) -> Result<Spot, String> {
        let mut to = self.answer_one(at, i)?;
        while matches!(self.spends(&mut to, 0), Some(None)) {
            to = self.answer_one(&to, 0)?;
        }
        Ok(to)
    }

    /// At the question which mana of the pool pays a cost: `Some(None)` for the cost of the spell
    /// or ability paid for, and for a mana ability's the mana answer `n` spends, from the
    /// restricted half of the pool or not, and its place there. `None` at any other question.
    pub fn spends(&mut self, at: &mut Spot, n: u32) -> Option<Option<(bool, u8)>> {
        if at.asked.kind != DecisionKind::Choose {
            return None;
        }
        let (frame, seat) = (at.asked.frame, self.seat);
        self.with(at, |cx| {
            let f = cx.frame(frame).unwrap();
            if !matches!(f.kind, FrameKind::Cast | FrameKind::Activate) || f.pc != stage::PAY {
                return None;
            }
            let below = cx.frame(f.below).map(|p| p.kind);
            if !matches!(below, Some(FrameKind::Cast | FrameKind::Activate)) {
                return Some(None);
            }
            let way = spend::way(cx, f, n).unwrap().unwrap();
            let i = way.iter().position(|&u| u > 0).unwrap();
            let key = mana::key_of(gx_core::mana::pool(cx.g, seat)[i]);
            let k = COLOUR.iter().position(|&t| t == mana::ty(key)).unwrap();
            Some(Some((mana::class(key) == BOUND, k as u8)))
        })
    }

    fn answer_one(&mut self, at: &Spot, i: usize) -> Result<Spot, String> {
        let mut to = at.clone();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let (g, d, tag) = (&mut *to.g, &mut *to.d, at.asked.tag);
        let armed = gx_alloc::check::arm();
        let o = apply::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env, tag, i as u16);
        assert_eq!(armed.disarm(), 0);
        let Ok(Outcome::Decision(asked)) = o else {
            let asked = at.asked;
            return Err(format!("answer {i} of {asked:?} is refused: {o:?}"));
        };
        to.asked = asked;
        Ok(to)
    }

    /// Undo marks open at `at`.
    pub fn marks(at: &Spot) -> usize {
        at.g.mark_buffer.open_marks()
    }

    /// The codes listed at `at` to a search that has opened an undo mark of its own there.
    pub fn list_marked(&mut self, at: &Spot) -> Vec<u32> {
        let mut to = at.clone();
        open_mark::<Undo, (), St>(&mut *to.g, &()).unwrap();
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx: Ctx<'_, '_, Undo, (), St, StoreRng> = Ctx::new(&mut *to.g, &mut *to.d, &mut log, &mut env);
        let f = cx.frame(at.asked.frame).unwrap();
        let n = legal::fill(&mut cx, f, at.asked.kind);
        (0..n).map(|i| legal::nth(&mut cx, f, at.asked.kind, i).unwrap()).collect()
    }

    /// The question after answer `i` at `at`, given by such a search: its kind and how many answers it has.
    pub fn answer_marked(&mut self, at: &Spot, i: usize) -> Result<(DecisionKind, u16), String> {
        let mut to = at.clone();
        open_mark::<Undo, (), St>(&mut *to.g, &()).unwrap();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let (g, d, tag) = (&mut *to.g, &mut *to.d, at.asked.tag);
        match apply::<Undo, (), St, StoreRng>(g, d, &mut (), &mut env, tag, i as u16) {
            Ok(Outcome::Decision(asked)) => Ok((asked.kind, asked.count)),
            o => Err(format!("answer {i} of {:?} is refused: {o:?}", at.asked)),
        }
    }

    /// The question after answer `i` at `at`, as [`Self::answer_marked`] says it.
    pub fn answer_first(&mut self, at: &Spot, i: usize) -> (DecisionKind, u16) {
        let to = self.answer_one(at, i).unwrap_or_else(|e| panic!("{e}"));
        (to.asked.kind, to.asked.count)
    }

    /// What the judge says of the cast at `at`, which is not begun.
    pub fn said(&mut self, at: &mut Spot) -> Answer {
        let seat = self.seat;
        self.with(at, |cx| {
            let mut slots = cx.g.slots.iter();
            let slot = slots.position(|s| s.zone == zone::hand(seat.into()) && s.card == SPELL);
            let cast = legal::code(legal::class::CAST, (slot.unwrap() as u32) << 8);
            let asked = question::play(cx, seat, cast, 0).unwrap();
            asked.says(&question::Change::default())
        })
    }

    /// What the judge's plan for the payment at `at` activates first ([`question::Way::act`]), and
    /// the slots that it takes, then those the play's own cost does. `Err` where it has no plan. Asked as if no mana ability cost `forgets`.
    pub fn planned(
        &mut self,
        at: &mut Spot,
        forgets: Option<Cost>,
    ) -> Result<(Option<question::Act>, Vec<u16>), Answer> {
        let f = at.asked.frame;
        self.book.forgets = forgets;
        let out = self.with(at, |cx| {
            let f = cx.frame(f).unwrap();
            let asked = question::window(cx, f, Yield::default()).unwrap();
            let way = asked.way(&question::Change::default())?;
            let slots = |takes: &[u32]| {
                let set = takes.iter().fold(0, |m, t| m | t);
                let all = asked.slots().iter().enumerate();
                all.filter(|&(i, _)| set >> i & 1 != 0)
                    .map(|(_, &s)| s)
                    .collect::<Vec<_>>()
            };
            // The engine pays by itself once the pool can, so the play's own cost may come next.
            let mut takes = vec![];
            let act = way.plan().steps().first().map(|s| {
                takes = slots(&s.took);
                way.act(0).expect("a step of the plan names no ability")
            });
            takes.extend(slots(&way.plan().own));
            Ok((act, takes))
        });
        self.book.forgets = None;
        out
    }

    /// The judge's answer at the window at `at`, with the permanent at place `tapped` tapped besides;
    /// asked as if no mana ability cost `forgets`.
    pub fn says(
        &mut self,
        at: &mut Spot,
        forgets: Option<Cost>,
        tapped: Option<u8>,
    ) -> Option<Answer> {
        let f = at.asked.frame;
        let slot = tapped.map(|p| self.slots[usize::from(p)]);
        self.book.forgets = forgets;
        let out = self.with(at, |cx| {
            let f = cx.frame(f)?;
            let asked = question::window(cx, f, Yield::default()).ok()?;
            let named = slot.and_then(|t| asked.slots().iter().position(|&s| s == t));
            Some(asked.says(&question::Change {
                tapped: named.map_or(0, |i| 1 << i),
                turns: slot.is_some() && named.is_none(),
                ..question::Change::default()
            }))
        });
        self.book.forgets = None;
        out
    }

    /// The colours of `made`, a place in a [`Pool`] for each unit.
    pub fn colours(made: &Yield) -> Vec<usize> {
        let units = made.words.iter().filter(|&&w| mana::count(w) > 0);
        let place = |w: u32| COLOUR.iter().position(|&t| t == mana::ty(mana::key_of(w)));
        units.flat_map(|&w| vec![place(w).unwrap(); usize::from(mana::count(w))]).collect()
    }

    /// The mana in the payer's pool in the engine's order, a kind and a count each. The engine takes
    /// the mana for a later cost by that order, so its lists can differ by it.
    pub fn pool(&self, at: &Spot) -> Vec<(u32, u32)> {
        let cells = gx_core::mana::pool(&mut *at.g.clone(), self.seat);
        let held = cells.iter().filter(|&&c| mana::count(c) > 0);
        held.map(|&c| (mana::key_of(c).into(), mana::count(c).into())).collect()
    }

    /// The step of the play whose payment is open: of the lowest cast or activation of the frames.
    pub fn stage(&mut self, at: &mut Spot) -> Option<u32> {
        self.with(at, |cx| {
            let (mut f, mut last) = (cx.top(), None);
            while let Some(x) = f {
                if matches!(x.kind, FrameKind::Cast | FrameKind::Activate) {
                    last = Some(u32::from(x.pc));
                }
                f = cx.frame(x.below);
            }
            last
        })
    }

    /// How many mana abilities are under way inside the payment: one frame each above the play's.
    pub fn deep(&mut self, at: &mut Spot) -> usize {
        self.with(at, |cx| {
            let (mut f, mut n) = (cx.top(), 0usize);
            while let Some(x) = f {
                n += usize::from(matches!(x.kind, FrameKind::Cast | FrameKind::Activate));
                f = cx.frame(x.below);
            }
            n.saturating_sub(1)
        })
    }

    /// At a mana window that can be paid: how many activations the judge's plan still has.
    pub fn number(&mut self, at: &mut Spot) -> Option<u32> {
        self.with(at, |cx| {
            let top = cx.top()?;
            let asked = question::window(cx, top, Yield::default()).ok()?;
            asked.to_do(&question::Change::default()).ok()
        })
    }

    pub fn object(&self, at: &Spot, slot: u32) -> Object {
        if let Some(p) = self.slots.iter().position(|&s| u32::from(s) == slot)
            && at.g.slots[slot as usize].zone == zone::battlefield(4)
        {
            return Object::Permanent(p as u8);
        }
        match at.g.slots[slot as usize].zone {
            z if z == zone::hand(self.seat.into()) => Object::Hand,
            z if z == zone::graveyard(self.seat.into()) => Object::Yard,
            z => panic!("slot {slot} is in zone {z}"),
        }
    }

    /// The place on the board of the permanent in `slot`.
    pub fn place(&self, slot: u16) -> Option<u8> {
        self.slots.iter().position(|&s| s == slot).map(|p| p as u8)
    }

    /// Whether what is paid for is on the stack.
    pub fn committed(&self, at: &Spot) -> bool {
        !at.g.zone_slots(zone::stack(4)).is_empty()
    }

    /// Where every object is and whether it is tapped.
    pub fn objects(at: &Spot) -> Vec<(u8, bool)> {
        let tapped = |s: u16| s & status::TAPPED != 0;
        at.g.slots.iter().map(|s| (s.zone, tapped(s.status))).collect()
    }

    pub fn seen(&self, at: &Spot) -> Seen {
        let s = usize::from(self.seat);
        let bits = |f: &dyn Fn(usize) -> bool| {
            (0..self.slots.len())
                .filter(|&p| f(self.slots[p].into()))
                .fold(0, |m, p| m | 1 << p)
        };
        let here = |i: usize| at.g.slots[i].zone == zone::battlefield(4);
        let count = |z: u8, not: u16| {
            at.g.zone_slots(z)
                .iter()
                .filter(|&&i| at.g.slots[usize::from(i)].card != not)
                .count()
        };
        let (mut free, mut bound) = ([0; 4], [0; 4]);
        for c in gx_core::mana::pool(&mut *at.g.clone(), self.seat) {
            let (n, key) = (mana::count(c), mana::key_of(c));
            if n > 0 {
                let k = COLOUR.iter().position(|&t| t == mana::ty(key)).unwrap();
                let p = if mana::class(key) == BOUND {
                    &mut bound
                } else {
                    &mut free
                };
                p[k] += n as u8;
            }
        }
        Seen {
            tapped: bits(&|i| here(i) && at.g.slots[i].status & status::TAPPED != 0),
            gone: bits(&|i| !here(i)),
            hand: count(zone::hand(s), SPELL) as u8,
            yard: count(zone::graveyard(s), 0) as u8,
            life: at.g.seats[s].life.max(0) as u8,
            marks: self.marked.map_or(0, |i| if here(i) { counters::on(&at.g.slots[i]) } else { 0 }),
            free,
            bound,
        }
    }
}
