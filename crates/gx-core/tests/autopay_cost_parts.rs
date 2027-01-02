//! Automatic payment pays every kind of cost part (CR 601.2g, 601.2h, 602.2b, 605.3a, 118.12).
//!
//! The mana of a cost is paid for by itself whatever else the cost takes: an object that is given up,
//! counters, life, a tap. So each kind of [`gx_prog::part::PARTS`] stands here beside `{2}`, in an
//! activated ability, in both kinds of a spell's own cost, and in a payment that a resolving ability
//! makes. The player has exactly the sources that make that mana, three sets of them: two lands; a land
//! and a permanent that is sacrificed for mana; a land and one that costs mana itself. With automatic
//! payment on each must end paid, and the player is never asked for mana.
//!
//! A new kind is in the test by being in the table: it is paid, or it has to be named in [`NONE_SUCH`].

gx_alloc::install!();

use core::mem::offset_of;

use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND};
use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, cast, step};
use gx_core::legal::{self, class, class_of, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::part;
use gx_prog::spell::{Ability, FlexKind, FlexPip, GENERIC, Leg, Pips, Spell, Timing, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind, designation, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
/// The permanent with the ability whose cost has the part.
const SOURCE: u16 = 2;
/// `{T}`: add `{C}`.
const FIELD: u16 = 3;
/// `{T}`, sacrifice this: add `{C}`.
const CHEST: u16 = 4;
/// `{1}`, `{T}`: add `{C}{C}`.
const FILTER: u16 = 5;
const BEAST: u16 = 6;
/// A spell with the part as an additional cost, and one with it in its alternative cost.
const ADDED: u16 = 7;
const OTHER: u16 = 8;
/// `{0}`: pay the cost; if it was paid, draw a card.
const TOLL: u16 = 9;
/// The same, and it is sacrificed for that ability.
const SPENT: u16 = 10;
/// A spell for `{C}{C}{C}`.
const THREE: u16 = 11;
/// Sacrifice a creature: add `{C}`.
const ALTAR: u16 = 12;
/// `{T}`, discard a card: add `{C}`. Automatic payment leaves that one to the player.
const SPILL: u16 = 13;

const ROUTINES: u16 = 100;
const COLOURLESS: u16 = mana::key(0, 5, mana::GENERIC);
const ONE: [u32; 1] = [mana::word(COLOURLESS, 1)];
const TWO: [u32; 1] = [mana::word(COLOURLESS, 2)];
const MUCH: [u32; 1] = [mana::word(COLOURLESS, 3)];
const ITSELF: [Leg; 1] = [Leg {
    kind: part::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

const CREATURE_ONLY: Filter = Filter {
    atoms: [
        Atom {
            kind: atom::TYPE_ANY,
            cmp: cmp::EQ,
            value: CREATURE as i16,
            clauses: 0,
        },
        NO_ATOM,
        NO_ATOM,
        NO_ATOM,
    ],
    atoms_n: 1,
    ..Filter::ANY
};
const NO_ATOM: Atom = Atom {
    kind: 0,
    cmp: 0,
    value: 0,
    clauses: 0,
};
const A_CREATURE: [Leg; 1] = [Leg {
    kind: part::SACRIFICE,
    n: 1,
    filter: CREATURE_ONLY,
}];

const A_CARD: [Leg; 1] = [Leg {
    kind: part::DISCARD,
    n: 1,
    filter: Filter::ANY,
}];

/// How the part is used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Use {
    /// The cost of an activated ability.
    Ability,
    /// An additional cost of a spell, and its alternative cost.
    Added,
    Other,
    /// What a resolving ability makes a player pay, its source there or gone.
    Resolving,
    Gone,
    /// The cost of a mana ability, used by hand for a spell that costs what it makes.
    Inside,
}

/// The sources, each making `{C}{C}` in all.
const SOURCES: [(&str, &[u16]); 3] = [
    ("lands", &[FIELD, FIELD]),
    ("sacrificed", &[FIELD, CHEST]),
    ("filter", &[FIELD, FILTER]),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum End {
    Paid,
    /// The player is asked for mana.
    Asked,
    /// The play is taken back.
    Undone,
    /// It is not listed: no such cost is offered in this use.
    Unlisted,
}

/// The part of kind `k` that the board can pay.
fn part_of(k: u8, of: Use) -> Leg {
    let n = match k {
        part::ADD_COUNTERS_SELF | part::REMOVE_COUNTERS_SELF => 1 | u16::from(counter::PLUS_ONE) << 8,
        part::GET_COUNTERS => 1 | u16::from(gx_state::event::counter::POISON) << 8,
        // One or more of them.
        part::REMOVE_COUNTERS_SELF_X => 1 | u16::from(counter::PLUS_ONE) << 8,
        part::REMOVE_COUNTERS_FROM | part::REMOVE_COUNTERS_AMONG => 1 | (atom::ANY_COUNTER as u16) << 8,
        // A change of the total by nothing: where its number is counted, or none.
        part::MANA_CHANGE => 1 + u16::from(of == Use::Inside),
        part::LESS_BY_OWN_COST | part::RECORD_PAID => 0,
        part::REQUIRES_OPPONENT => spell_legs::OPP_POISON,
        part::COULD_PRODUCE => 5,
        part::FORAGE => 3,
        part::FLEX_PIP => FlexPip {
            kind: FlexKind::Phyrexian,
            a: 0,
            b: 0,
        }
        .pack(),
        _ => 1,
    };
    Leg {
        kind: k,
        n,
        filter: match k {
            part::REMOVE_COUNTERS_FROM | part::REMOVE_COUNTERS_AMONG => CREATURE_ONLY,
            _ => Filter::ANY,
        },
    }
}

struct Book {
    of: Use,
    part: [Leg; 1],
    records: [[Casting; 1]; 2],
    add: [Op; 4],
    ret: [Op; 3],
    toll: [Op; 8],
}

fn generic(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

impl Book {
    fn new(k: u8, of: Use) -> Self {
        let (mut add, mut ret, mut toll) = ([Op::ZERO; 4], [Op::ZERO; 3], [Op::ZERO; 8]);
        // Behind the end of each stands the number, 0, that a change of the total counts.
        assemble("ADD_MANA ctx.controller, k0\nRET\nLOAD r0, #0", &mut add).unwrap();
        assemble("RET\nLOAD r0, #0", &mut ret).unwrap();
        let text = "PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nJUMP_IF_NOT r0, #4\n\
                    DRAW ctx.controller, #3\nRET";
        assemble(text, &mut toll).unwrap();
        let record = |flags, pips| {
            [Casting {
                flags,
                pips,
                alt: part_of(k, of),
                ..Default::default()
            }]
        };
        Self {
            of,
            part: [part_of(k, of)],
            records: [
                record(flag::ADDITIONAL, [0; 8]),
                record(flag::ALTERNATIVE, generic(2)),
            ],
            add,
            ret,
            toll,
        }
    }

    /// `{2}` and the part; where the part is the source's own mana cost, that is `{1}` of it.
    fn priced(&self) -> Ability<'_> {
        let own = u8::from(self.part[0].kind == part::MANA_COST_OF_SOURCE);
        let mana = self.of == Use::Inside;
        Ability {
            cost: generic(2 - own),
            costs: if self.part[0].kind == 0 { &[] } else { &self.part },
            mana: mana && mana_bit(false, true, false, false),
            effect: Spell {
                ops: if mana { &self.add } else { &self.ret },
                consts: if mana { &MUCH } else { &[] },
                timing: Timing::Instant,
                regs: 1,
                routine: ROUTINES + SOURCE,
                ..Spell::EMPTY
            },
            ..Ability::default()
        }
    }

    fn mana(&self, card: u16) -> Ability<'_> {
        Ability {
            cost: generic(u8::from(card == FILTER)),
            tap: card != ALTAR,
            mana: mana_bit(false, true, false, false),
            costs: match card {
                CHEST => &ITSELF,
                ALTAR => &A_CREATURE,
                SPILL => &A_CARD,
                _ => &[],
            },
            effect: Spell {
                ops: &self.add,
                consts: if card == FILTER { &TWO } else { &ONE },
                routine: ROUTINES + card,
                ..Spell::EMPTY
            },
            ..Ability::default()
        }
    }

    fn of(&self, card: u16) -> Option<Ability<'_>> {
        match card {
            FIELD | CHEST | FILTER | ALTAR | SPILL => Some(self.mana(card)),
            SOURCE => Some(self.priced()),
            TOLL | SPENT => Some(Ability {
                costs: if card == SPENT { &ITSELF } else { &[] },
                effect: Spell {
                    ops: &self.toll,
                    timing: Timing::Instant,
                    regs: 1,
                    routine: ROUTINES + card,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            }),
            _ => None,
        }
    }

    fn sorcery(&self, card: u16) -> Spell<'_> {
        Spell {
            // Nothing pays the printed cost of the one with another.
            cost: generic(match card {
                SOURCE => 1,
                OTHER => 9,
                THREE => 3,
                _ => 2,
            }),
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine: ROUTINES + card,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            FIELD => LAND,
            BEAST => CREATURE,
            SOURCE | CHEST | FILTER | TOLL | SPENT | ALTAR | SPILL => ARTIFACT,
            _ => 0,
        };
        let hosted = matches!(card, SOURCE | TOLL) && self.part[0].kind == part::TAP_HOST;
        Face {
            types,
            power: 3,
            toughness: 9,
            mana_value: 2,
            name: u32::from(card) + 1,
            attach: if hosted { attach::EQUIPMENT } else { 0 },
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        matches!(card, SOURCE | ADDED | OTHER | THREE).then(|| self.sorcery(card))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r.checked_sub(ROUTINES)?, 0)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.of(card).filter(|_| i == 0)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.of(r.checked_sub(ROUTINES)?)
    }
    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        [ROUTINES + TOLL, ROUTINES + SPENT].contains(&key).then(|| self.priced())
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            ADDED => &self.records[0],
            OTHER => &self.records[1],
            _ => &[],
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u32,
    /// The first creature, if there is one.
    beast: Option<ObjRef>,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl World {
    /// The first seat has `sources`, three creatures with a counter each, three cards in its graveyard
    /// and two in its hand, and what each use needs, for the part of kind `k`.
    fn new(k: u8, of: Use, sources: &[u16]) -> (Self, ObjRef, Option<ObjRef>) {
        Self::with_beasts((k, of), sources, 3, true)
    }

    /// The same with `n` creatures, and with automatic payment or without.
    fn with_beasts(
        (k, of): (u8, Use),
        sources: &[u16],
        n: usize,
        autopay: bool,
    ) -> (Self, ObjRef, Option<ObjRef>) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(k, of),
            next: 300,
            beast: None,
        };
        w.g.set_rng(&Xoshiro256::from_seed(17));
        let deck = [FILL; 40];
        let decks: [&[u16]; 4] = [&deck; 4];
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        w.with(|cx| game::start_with(cx, &setup, Options { autopay }).unwrap());
        w.g.seats[0].energy = 5;
        let field = zone::battlefield(4);
        let play = match of {
            Use::Ability => w.put(SOURCE, field),
            Use::Added => w.put(ADDED, zone::hand(0)),
            Use::Other => w.put(OTHER, zone::hand(0)),
            Use::Resolving => w.put(TOLL, field),
            Use::Gone => w.put(SPENT, field),
            Use::Inside => w.put(THREE, zone::hand(0)),
        };
        // The permanent with the part's cost, if one has it.
        let has = match of {
            Use::Added | Use::Other => None,
            Use::Inside => Some(w.put(SOURCE, field)),
            _ => Some(play),
        };
        for &s in sources {
            w.put(s, field);
        }
        let beasts: Vec<ObjRef> = (0..n).map(|_| w.put(BEAST, field)).collect();
        for _ in 0..3 {
            w.put(FILL, zone::graveyard(0));
        }
        for _ in 0..2 {
            w.put(FILL, zone::hand(0));
        }
        let loyal = [part::LOYALTY_REMOVE, part::LOYALTY_REMOVE_X, part::LOYALTY_ADD].contains(&k);
        for o in beasts.iter().copied().chain(has) {
            let kind = if loyal { counter::LOYALTY } else { counter::PLUS_ONE };
            let ev = Event::new(EventKind::AddCounters, 9).with_a(o.to_u32());
            w.emit(&ev.with_c(u32::from(kind) | 5 << 8));
        }
        w.beast = beasts.first().copied();
        if k == part::LIFE_IDENTITY {
            // CR 903.4: a commander with one colour.
            let o = w.put(FILL, zone::command(4));
            let mark = u32::from(designation::COMMANDER) | 1 << 8 | 1 << 16;
            let ev = Event::new(EventKind::Designate, 9).with_a(o.to_u32());
            w.emit(&ev.with_c(mark));
        }
        if let Some(o) = has.filter(|_| k == part::TAP_HOST) {
            let ev = Event::new(EventKind::Attach, 9).with_a(o.to_u32());
            w.emit(&ev.with_b(beasts[0].to_u32()));
        }
        (w, play, has)
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }

    fn emit(&mut self, ev: &Event) {
        self.with(|cx| cx.emit_with(ev, &[]).unwrap());
    }

    fn put(&mut self, card: u16, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(z, Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_controller(0);
        s.status &= !status::SICK;
        o
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let (g, d_) = (&mut *self.g, &mut *self.d);
        decision(apply::<J, (), St, StoreRng>(g, d_, &mut (), &mut env, d.tag, i).unwrap())
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let nth = |i| legal::nth(cx, f, d.kind, u32::from(i)).unwrap();
            (0..d.count).map(nth).collect()
        })
    }

    /// Activates `play` at the priority `d`, whether that lists it or not.
    fn begin(&mut self, d: &Decision, play: ObjRef) -> Decision {
        self.with(|cx| {
            cx.answer(d.frame, 0).unwrap();
            gx_core::control::activate::begin(cx, 0, play.slot, 0).unwrap();
        });
        self.step()
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let to = step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env);
        decision(to.unwrap())
    }

    /// The priority of the first seat in its first main phase.
    fn main_phase(&mut self) -> Decision {
        let mut d = self.step();
        for _ in 0..4000 {
            let t = &self.g.turn_plan;
            let there = t.active == 0 && t.cursor == gx_core::control::step::id::MAIN1;
            if d.kind == DecisionKind::Priority && d.seat == 0 && there {
                return d;
            }
            d = self.apply(&d, 0);
        }
        panic!("no main phase");
    }

    fn len(&self, z: u8) -> u16 {
        self.g.zones[usize::from(z)].len
    }

    /// Plays `play` and pays for it: every pick is the first one that is listed. `has` is the permanent
    /// with the part's cost.
    fn play(&mut self, (k, of): (u8, Use), play: ObjRef, has: Option<ObjRef>) -> End {
        let mut d = self.main_phase();
        let begin = if on_card(of) {
            code(class::CAST, cast::operand(play.slot, 0, 0))
        } else {
            code(class::ACTIVATE, operand(play.slot, 0))
        };
        // CR 107.6, 118.3: what is untapped as a cost, the source or another permanent, has to be tapped, which
        // it is now, after its untap step.
        let tapped = match k {
            part::UNTAP_SELF => has,
            part::UNTAP => self.beast,
            _ => None,
        };
        if let Some(o) = tapped {
            self.emit(&Event::new(EventKind::Tap, 9).with_a(o.to_u32()));
        }
        let library = self.len(zone::library(0));
        let (mut asked, mut inside) = (false, false);
        if tapped.is_some() && of == Use::Ability {
            // The list that is posed is of the board before the tap.
            d = self.begin(&d, play);
        } else {
            let Some(i) = self.codes(&d).iter().position(|&c| c == begin) else {
                return End::Unlisted;
            };
            d = self.apply(&d, i as u16);
        }
        for _ in 0..60 {
            if d.kind == DecisionKind::Priority {
                let stack = self.len(zone::stack(4)) != 0;
                if !matches!(of, Use::Resolving | Use::Gone) {
                    return if stack { End::Paid } else { End::Undone };
                }
                if !stack {
                    return match (self.len(zone::library(0)) < library, asked) {
                        (true, _) => End::Paid,
                        (false, true) => End::Undone,
                        // CR 118.12: a cost that cannot be paid is not asked for.
                        (false, false) => End::Unlisted,
                    };
                }
                d = self.apply(&d, 0);
                continue;
            }
            let codes = self.codes(&d);
            if d.topic == Topic::Mana {
                let by = has.map(|o| code(class::MANA, operand(o.slot, 0)));
                let i = codes.iter().position(|&c| Some(c) == by);
                let (Use::Inside, false, Some(i)) = (of, inside, i) else {
                    return End::Asked;
                };
                inside = true;
                d = self.apply(&d, i as u16);
                continue;
            }
            let yes = d.topic == Topic::YesNo;
            asked |= yes;
            d = self.apply(&d, pick(k, yes, &codes));
        }
        panic!("the play never ended");
    }
}

/// The answer to a question about anything but mana: the end of a list, X as 1 or yes, else the first.
fn pick(k: u8, yes: bool, codes: &[u32]) -> u16 {
    let at = |c: u32| codes.iter().position(|&x| x == c);
    let end = codes.iter().position(|&c| class_of(c) == class::DONE);
    let i = match k {
        // CR 107.3a: X is mana here, and there is none for it.
        part::X_MANA if !yes => at(code(class::CHOOSE, 0)),
        _ => end.or_else(|| at(code(class::CHOOSE, 1))),
    };
    i.unwrap_or(0) as u16
}

fn on_card(of: Use) -> bool {
    matches!(of, Use::Added | Use::Other | Use::Inside)
}

fn played(k: u8, of: Use, sources: &[u16]) -> End {
    let (mut w, play, has) = World::new(k, of, sources);
    w.play((k, of), play, has)
}

/// The kinds that no cost of that use has. A kind that is neither here nor paid fails the test, a new one
/// too.
const NONE_SUCH: [(Use, &[u8]); 6] = [
    // Unattaching is a part of a given ability alone, with no mana beside it (`gx-compile` `layout::granted`).
    // For the cost of a spell alone.
    (Use::Ability, &[part::UNATTACH, part::BLIGHT_X, part::DISCARD_X, part::EXILE_GY_X, part::REVEAL_HAND, ]),
    // About the permanent whose ability it is, a limit on using one, or a word that only the cost of an
    // ability has.
    (Use::Added, &[part::UNATTACH, part::GET_COUNTERS, part::SACRIFICE_SELF, part::LOYALTY_ADD, part::LOYALTY_REMOVE, part::ONCE_PER_TURN, part::INSTANT_ONLY, part::REQUIRES_CONTROL, part::LIFE_IDENTITY, part::ADD_COUNTERS_SELF, part::REMOVE_COUNTERS_SELF, part::REQUIRES_SAME_NAME, part::FLEX_PIP, part::X_MANA, part::DISCARD_RANDOM, part::MOVE_SELF, part::MOVE_SELF_EXILE, part::MOVE_SELF_BOTTOM, part::UNTAP_SELF, part::LOYALTY_REMOVE_X, part::LIFE_HALF, part::ONCE_EVER, part::DISCARD_HAND, part::LIFE_VALUE, part::COULD_PRODUCE, part::TAP_UNTAPPED_X, part::CRAFT_EXILE_X, part::REQUIRES_POWER_SUM, part::REQUIRES_POWERS, part::REQUIRES_YARD, part::PAY_ENERGY, part::EXERT_SELF, part::MAX_PER_TURN, part::TAP_HOST, part::MANA_COST_OF_SOURCE, part::REQUIRES_OPPONENT, part::SACRIFICE_ALL, part::EXILE_GRAVEYARD, part::REVEAL_X, part::PAY_ENERGY_X, part::REMOVE_COUNTERS_SELF_X]),
    // An alternative cost with a part of another kind is not compiled, and the engine reads none there.
    (Use::Other, &[part::UNATTACH, part::BLIGHT_X, part::GET_COUNTERS, part::REMOVE_COUNTERS_AMONG, part::SACRIFICE_SELF, part::SACRIFICE_OTHER, part::LOYALTY_ADD, part::LOYALTY_REMOVE, part::ONCE_PER_TURN, part::INSTANT_ONLY, part::REQUIRES_CONTROL, part::LIFE_IDENTITY, part::SACRIFICE_OTHER_POWER, part::TAP_POWER, part::MANA_CHANGE, part::ADD_COUNTERS_SELF, part::REMOVE_COUNTERS_SELF, part::REQUIRES_SAME_NAME, part::FLEX_PIP, part::X_MANA, part::DISCARD_RANDOM, part::SACRIFICE_POWER, part::SACRIFICE_TOUGHNESS, part::SACRIFICE_OTHER_TOUGHNESS, part::SACRIFICE_MANA_VALUE, part::MOVE_SELF, part::MOVE_SELF_EXILE, part::MOVE_SELF_BOTTOM, part::UNTAP_SELF, part::LOYALTY_REMOVE_X, part::BEHOLD, part::LIFE_HALF, part::ONCE_EVER, part::SACRIFICE_OTHER_MANA_VALUE, part::LESS_BY_OWN_COST, part::RECORD_PAID, part::DISCARD_HAND, part::COULD_PRODUCE, part::TAP_UNTAPPED_X, part::CRAFT_EXILE_X, part::REQUIRES_POWER_SUM, part::REQUIRES_POWERS, part::REQUIRES_YARD, part::PAY_ENERGY, part::SACRIFICE_X, part::COLLECT_EVIDENCE, part::BLIGHT, part::FORAGE, part::EXERT_SELF, part::REMOVE_COUNTERS_FROM, part::MAX_PER_TURN, part::TAP_HOST, part::TAP_POWER_SADDLE, part::LIFE_VALUE, part::DISCARD_X, part::EXILE_GY_X, part::PUT_FROM_HAND_TOP, part::CRAFT_EXILE, part::MANA_COST_OF_SOURCE, part::REQUIRES_OPPONENT, part::SACRIFICE_ALL, part::EXILE_GRAVEYARD, part::HELPED, part::REVEAL_X, part::PAY_ENERGY_X, part::REMOVE_COUNTERS_SELF_X]),
    // CR 606.1: a loyalty cost is that of an ability of its permanent.
    (Use::Resolving, &[part::UNATTACH, part::BLIGHT_X, part::LOYALTY_ADD, part::LOYALTY_REMOVE, part::LOYALTY_REMOVE_X, part::DISCARD_X, part::EXILE_GY_X, part::REVEAL_HAND, ]),
    // CR 118.3, 400.7: what is gone can't be tapped, untapped, given up or marked, and "its mana cost" is asked
    // of the object itself.
    (Use::Gone, &[part::UNATTACH, part::BLIGHT_X, part::MANA_COST_OF_SOURCE, part::SACRIFICE_SELF, part::LOYALTY_ADD, part::LOYALTY_REMOVE, part::ADD_COUNTERS_SELF, part::REMOVE_COUNTERS_SELF, part::MOVE_SELF, part::MOVE_SELF_EXILE, part::MOVE_SELF_BOTTOM, part::UNTAP_SELF, part::LOYALTY_REMOVE_X, part::EXERT_SELF, part::TAP_HOST, part::DISCARD_X, part::EXILE_GY_X, part::REVEAL_HAND, part::REMOVE_COUNTERS_SELF_X]),
    // CR 605.1a, 605.3a: an ability with a loyalty cost makes no mana, and one that is used as an instant
    // is no part of a payment. The others are not in the list of a payment window.
    (Use::Inside, &[part::UNATTACH, part::BLIGHT_X, part::LOYALTY_ADD, part::LOYALTY_REMOVE, part::LOYALTY_REMOVE_X, part::DISCARD_X, part::EXILE_GY_X, part::REVEAL_HAND, part::INSTANT_ONLY, part::FLEX_PIP, part::DISCARD_RANDOM, part::UNTAP_SELF, part::DISCARD_HAND, part::MANA_COST_OF_SOURCE]),
];

/// CR 601.2g, 601.2h, 602.2b, 605.3a, 118.12: automatic payment makes the mana of a cost that the
/// sources just pay, whatever else the cost has.
#[test]
fn every_kind_of_cost_part_leaves_its_mana_to_automatic_payment() {
    let mut wrong = 0;
    for (of, none) in NONE_SUCH {
        for k in 0..part::COUNT as u8 {
            if k != 0 && part::of(k) == part::NONE || none.contains(&k) {
                continue;
            }
            let ends = SOURCES.map(|s| played(k, of, s.1));
            println!("{of:?} {k} {:?} {ends:?}", part::of(k).does);
            wrong += usize::from(ends != [End::Paid; 3]);
        }
    }
    assert_eq!(wrong, 0, "kinds whose mana is not paid by itself");
}

/// CR 601.2g, 601.2h, 118.3, 734.1: a cost takes a counter off a creature, and the one creature there
/// is can be sacrificed for the mana of that cost; the other way is to discard for it, which is the
/// player's to choose. Automatic payment makes the mana, finds nothing left for the counter and takes all
/// of it back: the player is asked, and the store is that of a game without automatic payment to the last
/// byte, its random numbers and what waits to trigger included.
#[test]
fn mana_that_takes_what_the_rest_of_the_cost_needs_is_taken_back() {
    let asked = |autopay| {
        let of = (part::REMOVE_COUNTERS_FROM, Use::Ability);
        let (mut w, play, _) = World::with_beasts(of, &[FIELD, ALTAR, SPILL], 1, autopay);
        let d = w.main_phase();
        let mut d = w.begin(&d, play);
        while d.topic != Topic::Mana {
            assert_eq!(d.kind, DecisionKind::Choose, "not at the payment");
            d = w.apply(&d, 0);
        }
        (w, d)
    };
    let ((mut by_itself, a), (by_hand, b)) = (asked(true), asked(false));
    // With a creature more the same plan stands.
    let of = (part::REMOVE_COUNTERS_FROM, Use::Ability);
    let (mut more, play, _) = World::with_beasts(of, &[FIELD, ALTAR, SPILL], 2, true);
    assert_eq!(more.play(of, play, None), End::Paid);
    assert_eq!((a.seat, a.count, a.frame), (b.seat, b.count, b.frame));
    // The option itself.
    let option = offset_of!(SeatHeader, flags);
    by_itself.g.header.seat_fields[option] = by_hand.g.header.seat_fields[option];
    assert!(*by_itself.g == *by_hand.g, "something is left of the plan");
}
