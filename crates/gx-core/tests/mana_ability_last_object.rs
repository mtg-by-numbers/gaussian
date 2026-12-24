//! While a cost is paid, a mana ability whose own cost takes an object is listed only if an object
//! is there for it (#6705; CR 118.3, 601.2g, 601.2h, 602.2b, 605.3a). Generated: every leg kind
//! that takes a chosen object, where the one object it could take is tapped or is the source being
//! paid for, and the same with one object more. What is right comes from [`free`], which knows the
//! rules and nothing of the engine. Invented cards; `{1}` is paid, which a land pays too, so the
//! window is open whether or not the ability is listed.
//!
//! An object that another leg of the pending cost needs is in `gx-scenario`'s
//! `window_object_costs.rs`, which knows what is still wrong there.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, leg, mana_bit};
use gx_prog::spell_legs as more;
use gx_state::event::{Event, EventKind, emit::set_decision, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Zone {
    Field,
    Hand,
    Yard,
}
use Zone::{Field, Hand, Yard};

/// What paying a leg does to the object it takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Does {
    Tap,
    /// It leaves its zone.
    Go,
    /// It stays, untapped or not.
    Stay,
}
use Does::{Go, Stay, Tap};

/// Each leg kind that takes a chosen object: its number, how many, the zones it takes one from, and
/// what it does with it.
const KINDS: [(u8, u16, &[Zone], Does); 23] = [
    (leg::SACRIFICE, 1, &[Field], Go),
    (leg::SACRIFICE_OTHER, 1, &[Field], Go),
    (leg::SACRIFICE_OTHER_POWER, 1, &[Field], Go),
    (more::SACRIFICE_POWER, 1, &[Field], Go),
    (more::SACRIFICE_TOUGHNESS, 1, &[Field], Go),
    (more::SACRIFICE_OTHER_TOUGHNESS, 1, &[Field], Go),
    (more::SACRIFICE_MANA_VALUE, 1, &[Field], Go),
    (more::SACRIFICE_OTHER_MANA_VALUE, 1, &[Field], Go),
    // Three cards of the graveyard, or a permanent.
    (more::FORAGE, 3, &[Field], Go),
    (leg::MOVE, 1, &[Field], Go),
    (leg::MOVE_EXILE, 1, &[Field], Go),
    (more::CRAFT_EXILE, 1, &[Field, Yard], Go),
    (leg::TAP_UNTAPPED, 1, &[Field], Tap),
    (leg::TAP_POWER, 1, &[Field], Tap),
    (more::BLIGHT, 1, &[Field], Stay),
    // One counter of any kind.
    (more::REMOVE_COUNTERS_FROM, 0xff01, &[Field], Stay),
    (more::BEHOLD, 1, &[Field, Hand], Stay),
    (leg::DISCARD, 1, &[Hand], Go),
    (more::EXILE_FROM_HAND, 1, &[Hand], Go),
    (more::PUT_FROM_HAND_TOP, 1, &[Hand], Go),
    (more::EXILE_FROM_GRAVEYARD, 1, &[Yard], Go),
    (more::RETURN_FROM_GRAVEYARD, 1, &[Yard], Go),
    (more::COLLECT_EVIDENCE, 1, &[Yard], Go),
];

/// How the one object is spoken for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Held {
    No,
    Tapped,
    /// It is the source being paid for: whether its own cost has `{T}`, and the leg kind that takes
    /// the source away, or 0.
    Source(bool, u8),
}

/// Whether the object can pay a leg that `does` this to it, for mana, which comes first (CR 601.2g),
/// and is then still there and untapped for what else needs it (CR 118.3, 601.2h).
fn free(does: Does, h: Held) -> bool {
    match (does, h) {
        (_, Held::No) | (Stay, _) => true,
        (Tap, Held::Tapped) => false,
        (Go, Held::Tapped) => true,
        (Tap, Held::Source(taps, _)) => !taps,
        (Go, Held::Source(..)) => false,
    }
}

const FILL: u16 = 1;
/// The object, with ability 0 when it is the source; the permanent whose ability wants it; the
/// source of the mana ability; a land.
const OBJECT: u16 = 2;
const OTHER: u16 = 3;
const MAKER: u16 = 4;
const PAYER: u16 = 5;

struct Book {
    add: [Op; 2],
    word: [u32; 1],
    maker: [Leg; 1],
    own: Vec<Leg>,
    tap: bool,
    source: bool,
    /// `Ability::zone` of the source's ability.
    zone: u8,
}

fn leg(kind: u8, n: u16) -> Leg {
    let mut f = Filter::ANY;
    let m = u128::from(ty::ARTIFACT) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    Leg { kind, n, filter: f }
}

impl Book {
    fn new(k: usize, at: Zone, h: Held) -> Self {
        let mut add = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let (tap, own) = match h {
            Held::Source(tap, 0) => (tap, vec![]),
            Held::Source(tap, k) => (tap, vec![Leg { kind: k, n: 1, filter: Filter::ANY }]),
            _ => (false, vec![]),
        };
        Self {
            add,
            word: [mana::word(mana::key(0, 5, mana::GENERIC), 1)],
            maker: [leg(KINDS[k].0, KINDS[k].1)],
            own,
            tap,
            source: matches!(h, Held::Source(..)),
            zone: at as u8,
        }
    }
    fn paid_for(&self) -> u16 {
        if self.source { OBJECT } else { OTHER }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = match c {
            OBJECT => ty::ARTIFACT | ty::CREATURE,
            OTHER => ty::ENCHANTMENT,
            MAKER | PAYER => ty::LAND,
            _ => 0,
        };
        Face { types, power: 3, toughness: 3, name: u32::from(c), mana_value: 1, ..Face::default() }
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        if i != 0 {
            return None;
        }
        (a.effect.routine, a.effect.regs) = (100 + c, 1);
        if c == self.paid_for() {
            (a.cost[GENERIC], a.tap, a.costs) = (1, self.tap, &self.own);
            a.effect.ops = &self.add[1..];
            a.zone = if self.source { self.zone } else { 0 };
            return Some(a);
        }
        (a.tap, a.costs) = match c {
            MAKER => (false, &self.maker[..]),
            PAYER => (true, &[][..]),
            _ => return None,
        };
        a.mana = mana_bit(false, true, false, false);
        (a.effect.ops, a.effect.consts) = (&self.add, &self.word);
        Some(a)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(r.checked_sub(100)?, 0, 0)
    }
    fn has_hand_abilities(&self) -> bool {
        self.source && self.zone != 0
    }
    fn has_graveyard_abilities(&self) -> bool {
        self.source && self.zone == 2
    }
    fn hand_abilities(&self, c: u16, _: u8) -> u8 {
        u8::from(c == OBJECT && self.has_hand_abilities())
    }
}

type St = n4::Store;

struct Game {
    g: Box<St>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
    asked: Decision,
    slots: Vec<u16>,
}

impl Game {
    /// Every seat has the board: [`OTHER`], [`MAKER`], [`PAYER`] and `n` of [`OBJECT`] in zone `at`,
    /// tapped if set. The seat that has priority first plays.
    fn new(book: Book, (at, n, tapped): (Zone, usize, bool)) -> Self {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
        let mut x = Box::new(Scratch::ZERO);
        g.set_rng(&Xoshiro256::from_seed(3));
        let (mut src, mut log, mut put) = (StoreRng, (), vec![vec![]; 4]);
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let decks = [&[FILL; 20][..]; 4];
        let setup = Setup { decks: &decks, life: 20, format: 0 };
        game::start_with(&mut cx, &setup, Options::default()).unwrap();
        for (s, put) in put.iter_mut().enumerate() {
            let of = [zone::battlefield(4), zone::hand(s), zone::graveyard(s)][at as usize];
            let board = [OTHER, MAKER, PAYER].map(|c| (c, zone::battlefield(4)));
            for (k, (card, z)) in board.into_iter().chain(vec![(OBJECT, of); n]).enumerate() {
                let (b, to) = (cx.batch().unwrap(), pack_dest(z, Pos::Bottom));
                let ev = Event::zone_move(b, (300 + 32 * s + k) as u32, to, Cause::Create);
                let o = cx.emit_with(&ev.with_b(card.into()), &[]).unwrap();
                let sl = &mut cx.g.slots[usize::from(o.slot)];
                sl.set_owner(s as u8);
                if z == zone::battlefield(4) {
                    sl.set_controller(s as u8);
                    sl.status &= !(status::SICK | status::TOKEN);
                    if card == OBJECT {
                        let ev = Event::new(EventKind::AddCounters, cx.batch().unwrap());
                        cx.emit_with(&ev.with_a(o.to_u32()).with_c(1 | 1 << 8), &[]).unwrap();
                    }
                }
                put.push(o.slot);
            }
        }
        let mut o = step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
        let asked = loop {
            let Outcome::Decision(q) = o else { panic!("{o:?}") };
            if q.kind == DecisionKind::Priority {
                break q;
            }
            o = apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, q.tag, 0)
                .unwrap();
        };
        let slots = put.swap_remove(asked.seat.into());
        if tapped {
            for &s in &slots[3..] {
                g.slots[usize::from(s)].status |= status::TAPPED;
            }
        }
        let mut game = Self { g, d, x, book, asked, slots };
        game.pose();
        game
    }

    /// Asks again: what was tapped by hand can leave fewer answers.
    fn pose(&mut self) {
        let (n, q) = (self.list().len() as u16, self.asked);
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let (a, b) = set_decision(q.seat, q.answerer, q.kind as u8, 0, q.frame, n);
        let ev = Event::new(EventKind::SetDecision, 0).with_a(a).with_b(b);
        cx.emit_with(&ev, &[]).unwrap();
        self.asked = cx.decision().unwrap().unwrap();
    }

    fn list(&mut self) -> Vec<u32> {
        let (mut src, mut log, q) = (StoreRng, (), self.asked);
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let f = cx.frame(q.frame).unwrap();
        let n = legal::fill(&mut cx, f, q.kind);
        (0..n).map(|i| legal::nth(&mut cx, f, q.kind, i).unwrap()).collect()
    }

    fn answer(&mut self, i: usize) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let (tag, i) = (self.asked.tag, i as u16);
        let o = apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, tag, i);
        let Ok(Outcome::Decision(q)) = o else { panic!("{o:?}") };
        self.asked = q;
    }

    /// Whether the window of the ability paid for lists the mana ability. A listed one is taken and
    /// each question after it is answered with its first answer: what is wrong then, if anything.
    fn listed(&mut self) -> Result<bool, &'static str> {
        let paid = self.slots[if self.book.source { 3 } else { 0 }];
        let begin = code(class::ACTIVATE, operand(paid, 0));
        // A land pays for it.
        let i = self.list().iter().position(|&c| c == begin).ok_or("the ability is not offered")?;
        self.answer(i);
        let mana = |slot| code(class::MANA, operand(slot, 0));
        let list = self.list();
        assert!(list.contains(&mana(self.slots[2])), "the window lists the land: {list:x?}");
        let Some(i) = list.iter().position(|&c| c == mana(self.slots[1])) else {
            return Ok(false);
        };
        let before = self.g.clone();
        self.answer(i);
        if before == self.g {
            return Err("taking it changes nothing");
        }
        for _ in 0..9 {
            if self.asked.kind == DecisionKind::Priority {
                break;
            }
            self.answer(0);
        }
        let done = self.g.zones[usize::from(zone::stack(4))].len == 1;
        if done { Ok(true) } else { Err("the ability is taken back") }
    }
}

/// Every way to speak for an object in zone `at`.
fn ways(at: Zone) -> &'static [Held] {
    use Held::{No, Source, Tapped};
    match at {
        Field => &[
            No,
            Tapped,
            Source(true, 0),
            Source(false, leg::SACRIFICE_SELF),
            Source(false, more::MOVE_SELF),
            Source(false, more::MOVE_SELF_EXILE),
            Source(true, leg::SACRIFICE_SELF),
        ],
        Hand | Yard => &[No, Source(false, more::MOVE_SELF_EXILE)],
    }
}

#[test]
fn a_mana_ability_is_listed_only_with_an_object_left_for_its_cost() {
    let (mut wrong, mut seen) = (vec![], [0; 2]);
    for (k, &(kind, _, zones, does)) in KINDS.iter().enumerate() {
        let cases = zones.iter().flat_map(|&at| ways(at).iter().map(move |&h| (at, h)));
        for (at, h) in cases {
            // Not asked: they are legal and the engine lists none of them. No card of the release
            // that links has a mana ability with such a cost.
            if does == Stay && matches!(h, Held::Source(..)) {
                continue;
            }
            for n in [1, 2] {
                // Of two objects the source is one; tapped ones are both tapped.
                let want = free(does, h) || n == 2 && h != Held::Tapped;
                let got = Game::new(Book::new(k, at, h), (at, n, h == Held::Tapped)).listed();
                seen[usize::from(want)] += 1;
                if got != Ok(want) {
                    wrong.push(format!("leg {kind}, {n} in {at:?}, {h:?}: {got:?}, not {want}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!(seen, [75, 163], "not listed, listed");
}
