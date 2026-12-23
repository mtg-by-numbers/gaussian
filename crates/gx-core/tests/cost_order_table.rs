//! The order of the steps of casting and activating, as a table over the kinds of cost
//! (CR 601.2b, 601.2f to 601.2h, 602.2b). The expected column is read from the rules, never
//! from the engine:
//!
//! - **announced** (CR 601.2b): whether to pay a kicker, a conspire or an alternative cost is
//!   said before mana abilities may be used.
//! - **paid** (CR 601.2g, 601.2h): every part of the total cost, mana or not, is paid after the
//!   chance to use mana abilities. So no mana ability is offered once a part is paid.
//! - **given** (CR 702.51b, 702.126b, 702.66b): convoke, improvise and delve pay for mana, so
//!   they are paid in between ([`Row::given`]).
//! - **chance** (CR 601.2g, 605.3a): that chance comes exactly when the total cost has mana in
//!   it, whatever is in the pool.
//!
//! [`KNOWN`] holds the rows the engine gets wrong, each with its issue. It may only shrink: a
//! wrong row not in it fails, and so does a row in it that is right again. Automatic payment
//! is off: with it the engine answers the chance for the player. Invented cards only.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic};
use gx_core::control::{activate, apply, cast, game, step};
use gx_core::legal::{self, arg_of, class, class_of, code, operand::OBJECT_BASE};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program};

/// The rows that are wrong today, with the issue that fixes each. It may only shrink.
const KNOWN: &[(&str, u32)] = &[];

const SPELL: u16 = 1; // the spell of the row, `Row::cost` and `Row::recs`
const MIRE: u16 = 2; // land: "{T}: Add {C}"
const VOLE: u16 = 3; // green creature 2/2, no ability
const PLATE: u16 = 4; // artifact, no ability
const TOOL: u16 = 5; // artifact with the row's ability, `Row::cost` and `Row::costs`
const RIDER: u16 = 6; // sorcery with splice onto a sorcery: `Row::splice`
const PIT: u16 = 7; // enchantment: "`Row::given`: Add {C}"

const C: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];

/// A cost of `n` generic mana.
const fn generic(n: u8) -> Pips {
    let mut p = [0; 8];
    p[GENERIC] = n;
    p
}

const fn plain(kind: u8, n: u16) -> Leg {
    Leg {
        kind,
        n,
        filter: Filter::ANY,
    }
}

/// `n` objects of card types `types` for a leg of `kind`.
const fn of(kind: u8, n: u16, types: u16) -> Leg {
    let mut f = Filter::ANY;
    let m = (types as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    Leg { kind, n, filter: f }
}

const TAP: Leg = of(leg::TAP_UNTAPPED, 1, ty::CREATURE);
const TAP_TWO: Leg = of(leg::TAP_UNTAPPED, 2, ty::CREATURE);
const SAC: Leg = of(leg::SACRIFICE, 1, ty::CREATURE);
const SAC_ARTIFACT: Leg = of(leg::SACRIFICE, 1, ty::ARTIFACT);
const EXILE_YARD: Leg = plain(spell_legs::EXILE_FROM_GRAVEYARD, 1);

const fn rec(flags: u32, pips: Pips, alt: Leg) -> Casting {
    Casting {
        flags,
        pips,
        alt,
        ..Casting::NONE
    }
}
/// A required additional cost of one leg (CR 601.2b, 118.8).
const fn required(l: Leg) -> Casting {
    rec(flag::ADDITIONAL, [0; 8], l)
}
/// Convoke, improvise (CR 702.51a, 702.126a): a permanent of `per_types` for a pip of `pips`.
const fn tap_pay(pips: Pips, per_types: u16) -> Casting {
    Casting {
        flags: flag::TAP_PAY,
        pips,
        per_types,
        ..Casting::NONE
    }
}

/// What a row reads to know its cost is paid.
#[derive(Clone, Copy, PartialEq)]
enum Res {
    Mana,
    Life,
    /// A creature, artifact or card of the board tapped or left where it was.
    Objects,
}

/// One kind of cost.
#[derive(Clone, Copy)]
struct Row {
    name: &'static str,
    /// The rules the expectation is read from.
    rule: &'static str,
    /// An activated ability's cost (CR 602.2b), not a spell's.
    activated: bool,
    cost: Pips,
    recs: &'static [Casting],
    costs: &'static [Leg],
    /// The ability's cost has `{T}`.
    tap: bool,
    splice: Option<Leg>,
    /// The spell is cast from the graveyard (flashback).
    yard: bool,
    pool: u8,
    res: Res,
    /// Convoke, improvise and delve pay for mana of the total (CR 702.51b, 702.126b, 702.66b), so
    /// their taps and exiles are made in the mana window, one source beside the others. A mana
    /// ability used after such a tap gives what it gives used before it, and before it is the
    /// order of CR 601.2g; so one may still be offered. That holds only while it leaves alone what
    /// the payment was already given: used first, it would have taken the object, and the tap or
    /// the exile could not have followed (CR 601.2h, 118.3). `Some` is the cost of a second source
    /// that could take it: used after the tap, it must find only objects not given yet. A tap that
    /// pays a cost of its own (conspire, an alternative cost) is no such payment.
    given: Option<Leg>,
    /// A question of CR 601.2b says whether the cost is paid at all.
    announced: bool,
}

const ROW: Row = Row {
    name: "",
    rule: "601.2g, 601.2h",
    activated: false,
    cost: generic(1),
    recs: &[],
    costs: &[],
    tap: false,
    splice: None,
    yard: false,
    pool: 0,
    res: Res::Objects,
    given: None,
    announced: false,
};
const ACT: Row = Row {
    rule: "602.2b, 601.2g, 601.2h",
    activated: true,
    ..ROW
};

const fn cast(name: &'static str, recs: &'static [Casting]) -> Row {
    Row { name, recs, ..ROW }
}
const fn act(name: &'static str, costs: &'static [Leg]) -> Row {
    Row { name, costs, ..ACT }
}
const fn said(name: &'static str, rule: &'static str, recs: &'static [Casting]) -> Row {
    Row {
        rule,
        announced: true,
        ..cast(name, recs)
    }
}

/// Every kind of cost whose total has mana in it. By CR 601.2g each is paid after the chance to
/// use mana abilities, by CR 602.2b for an activated ability too.
const PAID: &[Row] = &[
    Row { pool: 1, res: Res::Mana, ..cast("paid: mana", &[]) },
    Row { res: Res::Life, ..cast("paid: life", &[required(plain(leg::LIFE, 2))]) },
    cast("paid: a sacrifice", &[required(SAC)]),
    cast("paid: a discard", &[required(plain(leg::DISCARD, 1))]),
    cast("paid: an exile from the graveyard", &[required(EXILE_YARD)]),
    cast("paid: an exile from the hand", &[required(plain(spell_legs::EXILE_FROM_HAND, 1))]),
    cast("paid: a return to the hand", &[required(of(leg::MOVE, 1, ty::CREATURE))]),
    cast("paid: a required tap", &[required(TAP)]),
    said(
        "paid: conspire's tap",
        "601.2b, 601.2g, 601.2h, 702.78a",
        &[rec(flag::KICK, [0; 8], TAP_TWO)],
    ),
    said("paid: a kicker's sacrifice", "601.2b, 601.2g, 601.2h", &[rec(flag::KICK, [0; 8], SAC)]),
    said("paid: an alternative tap", "601.2b, 601.2g, 601.2h", &[rec(flag::ALTERNATIVE, generic(1), TAP)]),
    said("paid: an alternative sacrifice", "601.2b, 601.2g, 601.2h", &[rec(flag::ALTERNATIVE, generic(1), SAC)]),
    Row { yard: true, ..cast("paid: a flashback tap", &[rec(flag::FLASHBACK, generic(1), TAP)]) },
    Row { splice: Some(TAP), ..cast("paid: a spliced card's tap", &[]) },
    // CR 702.51b, 702.126b, 702.66b: these three pay for mana of the total, see `Row::given`.
    Row {
        cost: generic(2),
        rule: "601.2g, 601.2h, 702.51b",
        given: Some(SAC),
        ..cast("paid: convoke's tap", &[tap_pay([1, 1, 1, 1, 1, 0, 0, 1], ty::CREATURE)])
    },
    Row {
        cost: generic(2),
        rule: "601.2g, 601.2h, 702.126b",
        given: Some(SAC_ARTIFACT),
        ..cast("paid: improvise's tap", &[tap_pay(generic(1), ty::ARTIFACT)])
    },
    Row {
        cost: generic(2),
        rule: "601.2g, 601.2h, 702.66b",
        given: Some(EXILE_YARD),
        ..cast("paid: delve's exile", &[rec(flag::DELVE, [0; 8], plain(0, 0))])
    },
    Row { pool: 1, cost: generic(2), res: Res::Mana, ..act("paid: an ability's mana", &[]) },
    Row { tap: true, ..act("paid: an ability's {T}", &[]) },
    act("paid: an ability's tap of another", &[TAP]),
    act("paid: an ability's sacrifice", &[SAC]),
    act("paid: an ability's sacrifice of its source", &[plain(leg::SACRIFICE_SELF, 1)]),
    act("paid: an ability's discard", &[plain(leg::DISCARD, 1)]),
    act("paid: an ability's exile from the graveyard", &[EXILE_YARD]),
    Row { res: Res::Life, ..act("paid: an ability's life", &[plain(leg::LIFE, 2)]) },
];

/// Whether mana abilities may be used at all: exactly when the total has mana in it (CR 601.2g),
/// also while the pool already pays it.
const CHANCE: &[(Row, bool)] = &[
    (Row { name: "chance: a cast the pool does not pay", res: Res::Mana, ..ROW }, true),
    (Row { name: "chance: a cast the pool pays", pool: 1, res: Res::Mana, ..ROW }, true),
    (
        Row {
            name: "chance: a cast with no mana in its cost",
            rule: "601.2g, 118.9",
            cost: generic(9),
            res: Res::Life,
            ..cast("", &[rec(flag::ALTERNATIVE, [0; 8], plain(leg::LIFE, 2))])
        },
        false,
    ),
    (Row { name: "chance: an activation the pool does not pay", res: Res::Mana, ..ACT }, true),
    (Row { name: "chance: an activation the pool pays", pool: 1, res: Res::Mana, ..ACT }, true),
    (
        Row {
            name: "chance: an activation with no mana in its cost",
            cost: [0; 8],
            ..act("", &[SAC])
        },
        false,
    ),
];

struct Book {
    add: [Op; 2],
    row: Row,
    splice: [Casting; 1],
    given: [Leg; 1],
}

impl Book {
    fn new(row: Row) -> Self {
        let mut add = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut splice = rec(flag::SPLICE, [0; 8], row.splice.unwrap_or(plain(0, 0)));
        splice.per_types = ty::SORCERY;
        Self {
            add,
            row,
            splice: [splice],
            given: [row.given.unwrap_or(plain(0, 0))],
        }
    }
    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost = match card {
            SPELL => self.row.cost,
            // Never castable by itself.
            RIDER => generic(99),
            _ => return None,
        };
        let mut s = Spell::EMPTY;
        s.cost = cost;
        (s.ops, s.regs, s.routine) = (&self.add[1..], 1, card);
        Some(s)
    }
    fn ability_of(&self, card: u16) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        a.effect.routine = 100 + card;
        match card {
            MIRE => {
                (a.tap, a.mana) = (true, mana_bit(false, true, false, false));
                (a.effect.ops, a.effect.consts) = (&self.add, &C);
            }
            PIT => {
                (a.costs, a.mana) = (&self.given, mana_bit(false, true, false, false));
                (a.effect.ops, a.effect.consts) = (&self.add, &C);
            }
            TOOL if self.row.activated => {
                (a.tap, a.cost, a.costs) = (self.row.tap, self.row.cost, self.row.costs);
                (a.effect.ops, a.effect.regs) = (&self.add[1..], 1);
            }
            _ => return None,
        }
        Some(a)
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let mut f = Face::default();
        match card {
            VOLE => (f.types, f.colours, f.power, f.toughness) = (ty::CREATURE, 1 << 4, 2, 2),
            PLATE | TOOL => f.types = ty::ARTIFACT,
            MIRE => f.types = ty::LAND,
            PIT => f.types = ty::ENCHANTMENT,
            _ => f.types = ty::SORCERY,
        }
        f.name = u32::from(card);
        f
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r)
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        match (card, face) {
            (SPELL, 0) => self.row.recs,
            (RIDER, 0) => &self.splice,
            _ => &[],
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (i == 0).then(|| self.ability_of(card)).flatten()
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability_of(r.checked_sub(100)?)
    }
}

type St = n4::Store;
type Dv = n4::Derived;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    autopay: bool,
    /// The board's objects that are no land, each with its zone as placed.
    held: Vec<(usize, u8)>,
}

/// What one play showed.
#[derive(Default, Debug)]
struct Seen {
    /// A mana ability was offered before the cost was paid.
    before: bool,
    /// A mana ability was offered after the cost was paid.
    after: bool,
    /// The question of CR 601.2b came before any mana ability was offered.
    said: bool,
    /// What the second source of [`Row::given`] could take after the payment was given an object:
    /// only objects not given.
    spares: Option<bool>,
    /// The decisions and the answers, for the failure's text.
    trace: Vec<String>,
}

impl World {
    fn new(row: Row, autopay: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(row),
            autopay,
            held: Vec::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        w.with(|cx| {
            // Lands: no one else has a decision of its own to take on the way.
            let decks = [&[MIRE; 20][..]; 4];
            let setup = game::Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, game::Options { autopay }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Undo, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put(&mut self, id: u32, card: u16, z: u8) -> usize {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, id, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_controller(0);
        s.status &= !status::SICK;
        usize::from(o.slot)
    }

    /// The board of every row: three lands, two creatures and an artifact, a card in the
    /// graveyard and one in the hand, and the row's spell or ability. Returns its code.
    fn board(&mut self) -> u32 {
        let (bf, hand, yard) = (zone::battlefield(4), zone::hand(0), zone::graveyard(0));
        let row = self.book.row;
        // One more land for each mana the row floats first.
        for k in 0..3 + u32::from(row.pool) {
            self.put(300 + k, MIRE, bf);
        }
        let extra = if row.splice.is_some() { RIDER } else { VOLE };
        for (k, (card, z)) in [(VOLE, bf), (VOLE, bf), (PLATE, bf), (VOLE, yard), (extra, hand)]
            .into_iter()
            .enumerate()
        {
            let si = self.put(310 + k as u32, card, z);
            self.held.push((si, z));
        }
        if row.given.is_some() {
            self.put(330, PIT, bf);
            // One more object of each kind, so the second source has one to take.
            for (id, card, z) in [(331, PLATE, bf), (332, VOLE, yard)] {
                let si = self.put(id, card, z);
                self.held.push((si, z));
            }
        }
        if row.activated {
            let si = self.put(320, TOOL, bf);
            self.held.push((si, bf));
            code(class::ACTIVATE, activate::operand(si as u16, 0))
        } else {
            let (z, how) = if row.yard { (yard, 8) } else { (hand, 0) };
            let si = self.put(320, SPELL, z);
            code(class::CAST, cast::operand(si as u16, 0, how))
        }
    }

    /// Whether the row's cost is paid now (`start`: its mana and life at the start).
    fn paid(&mut self, (mana0, life0): (u32, i32), peak: &mut u32) -> bool {
        let units = self.pool();
        *peak = (*peak).max(units).max(mana0);
        match self.book.row.res {
            Res::Mana => units < *peak,
            Res::Life => self.g.seats[0].life < life0,
            Res::Objects => self.held.iter().any(|&h| !self.left(h)),
        }
    }

    /// Whether a held object is untapped where it was placed.
    fn left(&self, (si, z): (usize, u8)) -> bool {
        let s = &self.g.slots[si];
        s.zone == z && s.status & status::TAPPED == 0
    }

    fn pool(&mut self) -> u32 {
        self.with(|cx| {
            let cells = gx_core::mana::pool(cx.g, 0);
            cells.iter().map(|&w| u32::from(mana::count(w))).sum()
        })
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            (0..u32::from(d.count))
                .map(|i| legal::nth(cx, f, d.kind, i).unwrap())
                .collect()
        })
    }

    fn step(&mut self) -> Decision {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(step::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut log, &mut env).unwrap())
    }

    fn apply(&mut self, d: &Decision, i: usize) -> Decision {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let r = apply::<Undo, (), St, StoreRng>(
            &mut self.g, &mut self.d, &mut log, &mut env, d.tag, i as u16,
        );
        decision(r.unwrap())
    }

    /// Plays the row's spell or ability from the seat's first main phase until priority is
    /// back, using a mana ability only where the payment needs one.
    fn play(mut self) -> Seen {
        let want = self.board();
        let mut d = self.step();
        while !(d.kind == DecisionKind::Priority
            && d.seat == 0
            && self.g.turn_plan.active == 0
            && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1)
        {
            d = self.apply(&d, 0);
        }
        for _ in 0..self.book.row.pool {
            let codes = self.codes(&d);
            let land = codes.iter().position(|&c| class_of(c) == class::MANA);
            d = self.apply(&d, land.unwrap());
        }
        let d0 = d;
        let codes = self.codes(&d0);
        let name = self.book.row.name;
        let i = codes.iter().position(|&c| c == want);
        let i = i.unwrap_or_else(|| panic!("{name}: the play is not offered: {codes:x?}"));
        let start = (self.pool(), self.g.seats[0].life);
        let (mut peak, mut seen) = (start.0, Seen::default());
        let (mut picked, mut pit) = (None, false);
        let mut d = self.apply(&d0, i);
        for _ in 0..40 {
            if d.kind == DecisionKind::Priority {
                // Automatic payment asks nothing on the way, so only the play's end shows it.
                let stacked = self.g.slots.iter().any(|s| s.zone == zone::stack(4));
                assert!(stacked, "{name}: undone: {seen:?}");
                assert!(self.autopay || self.paid(start, &mut peak), "{name}: never paid: {seen:?}");
                return seen;
            }
            let codes = self.codes(&d);
            let paid = self.paid(start, &mut peak);
            let find = |f: &dyn Fn(u32) -> bool| codes.iter().position(|&c| f(c));
            let done = find(&|c| c == code(class::DONE, 0));
            let is_pit = |c| {
                let slot = usize::from(activate::split(arg_of(c)).0);
                class_of(c) == class::MANA && self.g.slots[slot].card == PIT
            };
            if std::mem::take(&mut pit) {
                let ok = |&c: &u32| {
                    let left = self.held.iter().filter(|&&h| self.left(h));
                    left.map(|h| code(class::CHOOSE, OBJECT_BASE + h.0 as u32)).any(|o| o == c)
                };
                seen.spares = Some(!codes.is_empty() && codes.iter().all(ok));
            }
            let i = if d.topic == Topic::Mana {
                if codes.iter().any(|&c| class_of(c) == class::MANA) {
                    seen.before |= !paid;
                    seen.after |= paid;
                }
                // Convoke, improvise or delve first, then the pool, then a land.
                let open = find(&|c| class_of(c) == class::CHOOSE).filter(|_| !paid);
                if paid && seen.spares.is_none() && self.book.row.given.is_some() {
                    let at = find(&is_pit);
                    pit = at.is_some();
                    at.or(done).unwrap_or(0)
                } else {
                    open.or(done).unwrap_or(0)
                }
            } else if picked == Some(d.frame) && done.is_some() {
                done.unwrap()
            } else {
                let is_object = |c| class_of(c) == class::CHOOSE && arg_of(c) >= OBJECT_BASE;
                // A card of the board, before one drawn on the way.
                let ours = |c| is_object(c) && self.held.iter().any(|h| code(class::CHOOSE, OBJECT_BASE + h.0 as u32) == c);
                let object = find(&ours).or(find(&is_object));
                if object.is_none() {
                    seen.said |= !seen.before && !seen.after;
                } else {
                    picked = Some(d.frame);
                }
                // Yes to a cost: the last option.
                object.unwrap_or(codes.len() - 1)
            };
            seen.trace.push(format!(
                "{:?} {codes:x?} answer {i}, paid before it: {paid}",
                d.topic
            ));
            d = self.apply(&d, i);
        }
        panic!("{name}: no end: {seen:?}")
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Checks `wrong` (name, text) against the entries of [`KNOWN`] whose name starts with `part`.
fn judge(part: &str, wrong: &[(&str, String)]) {
    let fresh: Vec<_> = (wrong.iter())
        .filter(|(n, _)| !KNOWN.iter().any(|(k, _)| k == n))
        .map(|(n, t)| format!("{n}: {t}"))
        .collect();
    let gone: Vec<_> = (KNOWN.iter())
        .filter(|(k, _)| k.starts_with(part) && !wrong.iter().any(|(n, _)| n == k))
        .collect();
    assert!(
        fresh.is_empty(),
        "out of the order of the rules (never add to KNOWN):\n{}",
        fresh.join("\n")
    );
    assert!(gone.is_empty(), "right now, delete from KNOWN: {gone:?}");
}

/// CR 601.2b, 601.2g, 601.2h, 602.2b: a cost is announced before, and paid after, the chance to
/// use mana abilities.
#[test]
fn every_kind_of_cost_is_paid_after_the_mana_abilities() {
    let mut wrong = Vec::new();
    for &row in PAID {
        let s = World::new(row, false).play();
        let mut bad = Vec::new();
        if row.given.is_some() {
            match s.spares {
                Some(true) => {}
                Some(false) => bad.push("a mana ability may take what the payment was given"),
                None => bad.push("the second source is not offered, so the row tests nothing"),
            }
        } else if s.after {
            bad.push("a mana ability is offered after the cost is paid");
        }
        if !s.before && !s.after {
            bad.push("no mana ability is offered at all");
        }
        if row.announced && !s.said {
            bad.push("the choice to pay it is not asked before the mana abilities");
        }
        if !bad.is_empty() {
            let text = format!("CR {}: {}\n    {}", row.rule, bad.join("; "), s.trace.join("\n    "));
            wrong.push((row.name, text));
        }
    }
    judge("paid:", &wrong);
}

/// CR 601.2g, 602.2b, 605.3a: mana abilities may be used exactly when the total cost has mana
/// in it, whatever is in the pool.
#[test]
fn mana_abilities_may_be_used_when_the_total_has_mana() {
    let mut wrong = Vec::new();
    for &(row, want) in CHANCE {
        let s = World::new(row, false).play();
        if (s.before || s.after) != want {
            let text = format!(
                "CR {}: mana abilities offered: {}, by the rules: {want}\n    {}",
                row.rule, !want, s.trace.join("\n    ")
            );
            wrong.push((row.name, text));
        }
    }
    judge("chance:", &wrong);
}

/// CR 601.2g, 605.3a: automatic payment answers for the payer, so no row of [`CHANCE`] asks a
/// question about mana.
#[test]
fn automatic_payment_asks_for_no_mana_ability() {
    for &(row, _) in CHANCE {
        let s = World::new(row, true).play();
        let asked = s.trace.iter().any(|t| t.starts_with("Mana"));
        assert!(!asked && !s.before && !s.after, "{}: {}", row.name, s.trace.join("\n    "));
    }
}
