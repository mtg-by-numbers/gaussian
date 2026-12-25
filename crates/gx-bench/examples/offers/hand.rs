//! The hand-made first position: a board of two invented creatures in a
//! two-seat game, in which the listed activation of one cannot be paid.
//! The creature `ACT` has "{1}, {T}, tap an untapped creature you control:
//! gain 1 life"; `SPAWN` has "Sacrifice this creature: add {G}". The only way
//! to make the `{1}` sacrifices `SPAWN`, and then the only creature left is
//! `ACT` itself, tapped by its own `{T}` (CR 107.5, 601.2h, 602.2b): no
//! candidate for the tap leg. A listed activation here is a dead end.
//!
//! `Hand::under` is the first position of `--under` (#5170): `SRC` has "{T}, tap an untapped
//! creature you control: add {G}" beside a creature `HELP`, and the hand holds `SPELL`, whose
//! cost is {G}. The cast is payable (tap `HELP` for the cost, then `SRC` for {G}).

use core::mem::offset_of;

use gx_blob::StoreCodec as _;
use gx_compile::layout::types::INSTANT;
use gx_core::control::cast::{self, autopay};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id::MAIN1;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, activate, apply, step,
};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::emit::EmitStore;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::{FrameGame, FrameTurn};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};
use gx_view::chars::{casting_active, kw};

use gx_bench::real_cmdr::link::{self, List, Pool};

use super::Arena;

type St = n4::Store;
type Dv = n4::Derived;

/// The mode and the face nibble of a cast from the graveyard with escape, or for a cost of its own
/// (`gx_core::control::cast::origin::escape`).
const YARD: (u8, u8) = (9, 3);

const FILLER: u16 = 1;
const ACT: u16 = 2;
const SPAWN: u16 = 3;
const SRC: u16 = 4;
const HELP: u16 = 5;
const SPELL: u16 = 6;
const FILTER: u16 = 7;
const BASIC: u16 = 8;
const SAC: u16 = 9;
const GAIN: u16 = 10;
/// Board D of `restricted_pays_filter.rs` (#6402, #6454): `WRIGHT` has "{T}: add {C}{C}", spent
/// only on artifact spells or abilities of artifacts; `KILN`, an artifact, has "{2}, {T}, sacrifice
/// this: add {U}{R}".
const WRIGHT: u16 = 11;
const KILN: u16 = 12;
const ON_ARTIFACTS: u8 = 3 << 3 | 3;
const KWRIGHT: [u32; 2] = [mana::word(mana::key(ON_ARTIFACTS, 5, mana::GENERIC), 1); 2];
const KUR: [u32; 2] = [
    mana::word(mana::key(0, 1, mana::GENERIC), 1),
    mana::word(mana::key(0, 3, mana::GENERIC), 1),
];
const SAC_KILN: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
const UB: [u32; 2] = [
    mana::word(mana::key(0, 1, mana::GENERIC), 1),
    mana::word(mana::key(0, 2, mana::GENERIC), 1),
];
const GREEN: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const SAC_OTHER: [Leg; 1] = [creature_leg(leg::SACRIFICE_OTHER)];
const TAP_CREATURE: [Leg; 1] = [creature_leg(leg::TAP_UNTAPPED)];
const SAC_SELF: [Leg; 1] = [creature_leg(leg::SACRIFICE_SELF)];

const fn creature_leg(kind: u8) -> Leg {
    let mut f = Filter::ANY;
    if kind == leg::TAP_UNTAPPED || kind == leg::SACRIFICE_OTHER {
        let m = (gx_compile::layout::types::CREATURE as u128) << pf::sig::TYPES;
        (
            f.clauses[0].mask,
            f.clauses[0].want,
            f.clauses[0].patch,
            f.n,
        ) = (m, m, pf::patch::NONE, 1);
    }
    Leg {
        kind,
        n: if kind == leg::SACRIFICE_SELF { 0 } else { 1 },
        filter: f,
    }
}

/// The invented program (`ops`: add mana, gain life; each ends in `RET`).
struct Book([Op; 2], [Op; 3], bool, [Op; 3], bool);

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let mut f = Face::default();
        if card == KILN {
            f.types = gx_compile::layout::types::ARTIFACT;
        }
        if matches!(card, ACT | SPAWN | SRC | HELP | FILTER | BASIC | SAC | GAIN) {
            (f.types, f.power, f.toughness) = (gx_compile::layout::types::CREATURE, 1, 1);
        }
        f
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        if card != SPELL {
            return None;
        }
        Some(Spell {
            cost: if self.4 {
                [0, 1, 0, 1, 0, 0, 0, 0]
            } else if self.2 {
                [0, 1, 1, 0, 0, 0, 0, 0]
            } else {
                [0, 0, 0, 0, 1, 0, 0, 0]
            },
            timing: Timing::Instant,
            ops: &self.1,
            regs: 1,
            routine: 100 + SPELL,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r.checked_sub(100)?, 0)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        match (card, i) {
            (ACT, 0) => {
                (a.tap, a.cost[GENERIC], a.costs) = (true, 1, &TAP_CREATURE);
                (a.effect.ops, a.effect.regs, a.effect.timing) = (&self.1, 1, Timing::Instant);
            }
            (SPAWN, 0) => {
                (a.mana, a.costs) = (mana_bit(false, true, false, false), &SAC_SELF);
                (a.effect.ops, a.effect.consts) = (&self.0, &GREEN);
            }
            (SRC, 0) => {
                (a.tap, a.mana, a.costs) =
                    (true, mana_bit(false, true, false, false), &TAP_CREATURE);
                (a.effect.ops, a.effect.consts) = (&self.0, &GREEN);
            }
            (FILTER, 0) => {
                (a.tap, a.cost[GENERIC]) = (true, 1);
                a.mana = mana_bit(false, true, false, false);
                (a.effect.ops, a.effect.consts) = (&self.3, &UB);
            }
            (GAIN, 0) => {
                (a.tap, a.cost[GENERIC]) = (true, 1);
                (a.effect.ops, a.effect.regs, a.effect.timing) = (&self.1, 1, Timing::Instant);
            }
            (WRIGHT, 0) => {
                (a.tap, a.mana) = (true, mana_bit(false, true, false, false));
                (a.effect.ops, a.effect.consts) = (&self.3, &KWRIGHT);
            }
            (KILN, 0) => {
                (a.tap, a.cost[GENERIC], a.costs) = (true, 2, &SAC_KILN);
                a.mana = mana_bit(false, true, false, false);
                (a.effect.ops, a.effect.consts) = (&self.3, &KUR);
            }
            (SAC, 0) => {
                (a.mana, a.costs) = (mana_bit(false, true, false, false), &SAC_OTHER);
                (a.effect.ops, a.effect.consts) = (&self.0, &GREEN);
            }
            (BASIC, 0) => {
                (a.tap, a.mana) = (true, mana_bit(false, true, false, false));
                (a.effect.ops, a.effect.consts) = (&self.0, &GREEN);
            }
            _ => return None,
        }
        a.effect.routine = 100 + card;
        Some(a)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(r.checked_sub(100)?, 0, 0)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.4,
            ..Features::NONE
        }
    }
    fn has_restricted_mana(&self) -> bool {
        self.4
    }
}

/// The most abilities of one card `Arena::activations` reads.
const ABILITIES: u8 = 32;

/// The two-seat game with the board put in by hand.
pub struct Hand {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Box<dyn Program>,
}

/// A real-card position of `--under` (#5170): cards of the release by Oracle id (the names are
/// stand-ins), the shape of the issue named. Each is a payable cast that the listing must offer.
/// (board, hand, graveyard): `bard` is #4440 (a source of two mana, each of any colour, spent on
/// Elementals), `wood` is #4455 (a source that taps another permanent), `parents` and `tender`
/// are #3783 (tap two creatures, exile a card of the graveyard), `gate` is #4314 (a source of
/// whole bundles, "{W/B}, {T}: {W}{W}, {W}{B} or {B}{B}").
const BOARDS: [(&str, [&[&str]; 3]); 5] = [
    ("bard", [&[BARD, WOODS], &[CAT], &[]]),
    ("wood", [&[WOODS, WASTE, POLLINATOR], &[ENFORCER], &[]]),
    ("parents", [&[PARENTS, OX], &[SHIELDMATE], &[]]),
    ("tender", [&[TENDER], &[SHIELDMATE], &[OX]]),
    ("gate", [&[SWAMP, HEATH], &[AETHERBORN], &[]]),
];
const BARD: &str = "c552bd73-ce75-40fd-9d80-9e90b6f45274";
const CAT: &str = "b3f609b5-fb4e-4e66-a70a-53bbe0fa2b9a";
const WOODS: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const WASTE: &str = "05d24b0c-904a-46b6-b42a-96a4d91a0dd4";
const POLLINATOR: &str = "0a356d04-2e86-435b-9766-27b93b468a61";
const ENFORCER: &str = "be8d3788-709b-4d10-861c-a6f27d4b63a6";
const PARENTS: &str = "b1266feb-516e-4b44-b750-7988ca6e6e55";
const TENDER: &str = "9a39ca64-e1a9-42ef-8efd-6aa3edde3d93";
const OX: &str = "19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8";
const SHIELDMATE: &str = "0a1a0911-dcd5-4a2f-8deb-abb5b273b0fb";
const SWAMP: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";
const HEATH: &str = "42bf259d-4bb9-49c3-b4ec-223dca62f4d6";
const AETHERBORN: &str = "0c6a6587-2b3f-40d1-a5f2-06128da0d52e";

impl Hand {
    /// The game at the first priority decision (seat 1, the first active seat), with `ACT` and
    /// `SPAWN` on seat 1's battlefield, neither summoning sick.
    pub fn start() -> (Self, Decision) {
        Self::with(&[ACT, SPAWN], &[], false)
    }

    /// The first position of `--under`: see the module's text.
    pub fn under() -> (Self, Decision) {
        Self::with(&[SRC, HELP], &[SPELL], false)
    }

    /// The sacrifice position of `--under`: `SAC` has "Sacrifice another creature: add {G}"
    /// beside `HELP`, and `SPELL` costs {G}.
    pub fn sac() -> (Self, Decision) {
        Self::with(&[SAC, HELP], &[SPELL], false)
    }

    /// The filter position of `--under`: `FILTER` has "{1}, {T}: add {U}{B}", `BASIC` has
    /// "{T}: add {G}", and `SPELL` costs {U}{B}: payable only through `BASIC`, then `FILTER`.
    pub fn filter() -> (Self, Decision) {
        Self::with(&[FILTER, BASIC], &[SPELL], true)
    }

    /// The position of the activation check (#6350): `GAIN` has "{1}, {T}: gain 1 life" beside
    /// `BASIC`, so the activation is payable.
    pub fn act() -> (Self, Decision) {
        Self::with(&[GAIN, BASIC], &[], false)
    }

    /// The real-card position `which` of [`BOARDS`]; `None` without the card-data release, or
    /// for a name that is not one. Both decks are one land, so no draw adds an action.
    pub fn real(which: &str) -> Option<(Self, Decision)> {
        let zones = BOARDS.iter().find(|b| b.0 == which)?.1;
        let mut ids: Vec<&str> = zones.iter().flat_map(|z| z.iter().copied()).collect();
        ids.push(SWAMP);
        let mut distinct = ids.clone();
        distinct.sort_unstable();
        distinct.dedup();
        let list = List {
            main: distinct.iter().map(|&c| (c.to_owned(), 1)).collect(),
            commanders: vec![],
        };
        let pool = Pool::load().map_err(|e| eprintln!("pool: {e:?}")).ok()?;
        let l = link::link(&pool, &[list])
            .map_err(|r| eprintln!("link: {:?}", r.by_reason))
            .ok()?;
        let id = |c: &str| l.decks[0][distinct.iter().position(|&x| x == c).unwrap()];
        let at = [zone::battlefield(4), zone::hand(1), zone::graveyard(1)];
        let put: Vec<(u16, u8)> = (0..3)
            .flat_map(|k| zones[k].iter().map(move |&c| (c, k)))
            .map(|(c, k)| (id(c), at[k]))
            .collect();
        Self::main(Box::new(l.book), id(SWAMP), &put, 20)
    }

    /// The game of `book` (every deck `deck`, `life` each) with `put` created, at seat 1's first
    /// main-phase priority decision, where sorcery-speed casts are listed; `None` if no pass gets
    /// there.
    pub fn main(
        book: Box<dyn Program>,
        deck: u16,
        put: &[(u16, u8)],
        life: u32,
    ) -> Option<(Self, Decision)> {
        Self::main_with(book, deck, put, life, (false, false))
    }

    /// [`Hand::main`] with automatic payment on or off (`Options::autopay`, #6499), and `bare`:
    /// seat 1 holds only the hand cards of `put`, not its opening seven (#6751).
    pub fn main_with(
        book: Box<dyn Program>,
        deck: u16,
        put: &[(u16, u8)],
        life: u32,
        flags: (bool, bool),
    ) -> Option<(Self, Decision)> {
        let (mut h, mut d) = Self::build(book, deck, put, life, flags);
        while h.g.regions().turn_plan.cursor != MAIN1 {
            let pass = (h.list(&d).iter()).position(|&c| class_of(c) == class::PASS)?;
            let Outcome::Decision(n) = h.answer(&d, pass as u16).ok()? else {
                return None;
            };
            d = n;
        }
        Some((h, d))
    }

    /// The game at its first priority decision with `board` on seat 1's battlefield, neither
    /// summoning sick, and `hand` in its hand.
    fn with(board: &[u16], hand: &[u16], filter: bool) -> (Self, Decision) {
        Self::with_book(board, hand, (filter, false), false)
    }

    /// Board D's position (`WRIGHT`, `KILN` and a cast of {U}{R}), with automatic payment on or
    /// off: the cast is payable by the restricted pair paying `KILN`'s `{2}` and `KILN`'s
    /// `{U}{R}` paying the spell (CR 106.6, 605.1a). Automatic payment floats nothing the cast
    /// cannot spend itself, so on a build with #6454 open it poses a mana question with one
    /// option (#6499).
    pub fn wright(autopay: bool) -> (Self, Decision) {
        Self::with_book(&[WRIGHT, KILN], &[SPELL], (false, true), autopay)
    }

    fn with_book(
        board: &[u16],
        hand: &[u16],
        (filter, restricted): (bool, bool),
        autopay: bool,
    ) -> (Self, Decision) {
        let (mut add, mut gain) = ([Op::ZERO; 2], [Op::ZERO; 3]);
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut two = [Op::ZERO; 3];
        assemble(
            "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET",
            &mut two,
        )
        .unwrap();
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain).unwrap();
        let book = Book(add, gain, filter, two, restricted);
        let put: Vec<(u16, u8)> = (board.iter().map(|&c| (c, zone::battlefield(4))))
            .chain(hand.iter().map(|&c| (c, zone::hand(1))))
            .collect();
        Self::build(Box::new(book), FILLER, &put, 20, (autopay, false))
    }

    /// The game of `program`, every deck of `deck`, with each card of `put` created in its zone.
    fn build(
        book: Box<dyn Program>,
        deck: u16,
        put: &[(u16, u8)],
        life: u32,
        (autopay, mut bare): (bool, bool),
    ) -> (Self, Decision) {
        let mut h = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        h.g.set_rng(&Xoshiro256::from_seed(7));
        let cards = [deck; 20];
        let decks: [&[u16]; 2] = [&cards; 2];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*h.book, &mut *h.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut h.g, &mut h.d, &mut log, &mut env);
        game::start_with(
            &mut cx,
            &Setup {
                decks: &decks,
                life,
                format: 0,
            },
            Options { autopay },
        )
        .unwrap();
        for &(card, to) in put {
            let slot = (0..cx.g.slots.len())
                .find(|&i| zone::bit(&cx.g.free, i))
                .unwrap();
            let ev = Event::new(K::ZoneMove, 0)
                .with_a(slot as u32)
                .with_b(u32::from(card) | 1 << 24)
                .with_c(pack_dest(to, Pos::Top))
                .with_cause(Cause::Create as u8);
            let o = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[usize::from(o.slot)].status &= !status::SICK;
        }
        let mut o =
            step::<NoJournal, (), St, StoreRng>(&mut h.g, &mut h.d, &mut (), &mut env).unwrap();
        loop {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                if !core::mem::take(&mut bare) {
                    return (h, d);
                }
                // The opening seven go under the library, and the decision is posed again.
                let mut log = ();
                let mut cx =
                    Ctx::<NoJournal, (), St, StoreRng>::new(&mut h.g, &mut h.d, &mut log, &mut env);
                for _ in 0..7 {
                    let held = (0..cx.g.slots.len() as u16).find(|&i| {
                        let s = &cx.g.slots[usize::from(i)];
                        s.zone == zone::hand(1) && s.card == deck
                    });
                    let slot = held.unwrap();
                    let incarnation = cx.g.slots[usize::from(slot)].incarnation;
                    let o = ObjRef { slot, incarnation };
                    let to = pack_dest(zone::library(1), Pos::Bottom);
                    let ev = Event::zone_move(0, o.to_u32(), to, Cause::Effect);
                    cx.emit_with(&ev, &[]).unwrap();
                }
                o = step::<NoJournal, (), St, StoreRng>(&mut h.g, &mut h.d, &mut (), &mut env)
                    .unwrap();
                continue;
            }
            o = apply::<NoJournal, (), St, StoreRng>(
                &mut h.g,
                &mut h.d,
                &mut (),
                &mut env,
                d.tag,
                0,
            )
            .unwrap();
        }
    }

    /// Runs `f` over this game's context.
    fn cx<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*self.book, &mut *self.x);
        let mut log = ();
        f(&mut Ctx::new(&mut self.g, &mut self.d, &mut log, &mut env))
    }

    /// What the payment judge says of the payment this game stands in, or of each option of its question
    /// (`--judged`); nothing for any other question.
    pub fn told(&mut self) -> Vec<activate::Said> {
        let mut out = vec![];
        self.cx(|cx| activate::told(cx, &mut |s| out.push(s)));
        out
    }

    /// The payment judge's question for the play `code` at priority decision `d` (`shadow.rs`).
    pub fn ask(
        &mut self,
        d: &Decision,
        code: u32,
        way: u8,
    ) -> Result<gx_core::control::question::Asked, gx_core::control::question::Skip> {
        self.cx(|cx| gx_core::control::question::play(cx, d.seat, code, way))
    }

    /// Whether `code` is listed with mana for the locked total `pips` in the pool: when not,
    /// something else than its cost keeps it out.
    pub fn with_total(&self, d: &Decision, code: u32, pips: &[u8; 8]) -> bool {
        let mut units = [0u8; gx_state::event::mana::TYPES];
        for (i, &n) in pips.iter().enumerate() {
            let at = if i < 6 { i } else { 5 };
            units[at] = units[at].saturating_add(n);
        }
        super::under::with_pool(&self.g, &self.d, &*self.book, d, units).contains(&code)
    }

    /// A game over the position of another one of the program `book`.
    pub fn at(book: Box<dyn Program>, (g, d): (&St, &Dv)) -> Self {
        Self {
            g: Box::new(*g),
            d: Box::new(*d),
            x: Box::new(Scratch::ZERO),
            book,
        }
    }

    /// Takes the position of another game of the same program.
    pub fn take(&mut self, (g, d): (&St, &Dv)) {
        (*self.g, *self.d) = (*g, *d);
    }

    /// Taps the first permanent of card `card`.
    pub fn tap(&mut self, card: u16) {
        self.cx(|cx| {
            let mut on = cx.g.slots.iter();
            let field = zone::battlefield(4);
            let Some(i) = on.position(|s| s.zone == field && s.card == card) else {
                return;
            };
            let obj = u32::from(cx.g.slots[i].incarnation) << 16 | i as u32;
            cx.emit_with(&Event::tap(0, obj), &[]).unwrap();
        });
    }

    /// Turns automatic payment on.
    pub fn autopay(&mut self) {
        use gx_state::event::verify;
        let f = &mut self.g.regions().header.seat_fields;
        f[offset_of!(gx_state::store::d13_multiplayer::SeatHeader, flags)] |= verify::AUTOPAY;
    }

    /// The mana abilities seat 1's sources print, as `code:shape` (`--windows`): `t` for `{T}`,
    /// `c` for a mana cost, then the kind of each other cost.
    pub fn mana_shapes(&self) -> Vec<String> {
        let mut out = vec![];
        for &s in self.g.zone_slots(zone::battlefield(4)) {
            let card = self.card(s);
            for (i, a) in (0..ABILITIES).map_while(|i| Some((i, self.book.ability(card, 0, i)?))) {
                if a.mana {
                    let code = legal::code(class::MANA, u32::from(s) << 8 | u32::from(i));
                    let legs: String = a.costs.iter().map(|l| format!("/{}", l.kind)).collect();
                    let (t, c) = (
                        if a.tap { "t" } else { "" },
                        if a.cost == [0; 8] { "" } else { "c" },
                    );
                    out.push(format!("{code:x}:{t}{c}{legs}"));
                }
            }
        }
        out
    }

    /// Begins ability `i` of the object in `slot` for `seat` with the listing's mana test left
    /// out (#6350): the begin's checks (control, zone, timing, restrictions, `{T}`, the cost
    /// parts that are not mana) run over a copy of the position with a pool flooded as
    /// `under::flood`'s, and the frame opens over the position as it was, so the payment window
    /// alone must make the mana (CR 601.2g, 602.2b, 605.3a), and a payment that fails rolls back
    /// to it.
    fn unpriced(&mut self, seat: u8, slot: u16, i: u8) -> Result<(), StepError> {
        let (g, d) = (Box::new(*self.g), Box::new(*self.d));
        let r = self.cx(|cx| {
            for ty in 0..mana::TYPES as u8 {
                let key = mana::key(0, ty, mana::GENERIC);
                gx_core::mana::add(cx, seat, key, super::under::POOL)?;
            }
            activate::prepare(cx, seat, slot, i)
        });
        (*self.g, *self.d) = (*g, *d);
        let r = r?;
        self.cx(|cx| activate::open(cx, r))
    }
}

impl Arena for Hand {
    fn restore(&mut self, from: &Self) {
        *self.g = *from.g;
        *self.d = *from.d;
        // The list it holds is of another position, whose tag can be the same number.
        legal::clear_tag(&mut self.x.legal_tag);
        super::monitors::copied();
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else {
            return vec![];
        };
        let mut out = vec![0; usize::from(d.count)];
        legal::enumerate(&mut cx, f, d.kind, &mut legal::Sink::all(&mut out));
        out
    }
    fn flooded(&mut self, d: &Decision) -> Vec<u32> {
        super::under::flood(&self.g, &self.d, &*self.book, d)
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*self.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .map_err(|e| format!("{e:?}"))
    }
    /// Begins `code` as the answer does once the listing has accepted it (`priority::resume`: the
    /// decision's answer, then the frame's begin; the loop counters left out), without the
    /// listing, and runs to the next decision; the error text on a refusal. An activation begins
    /// with the listing's mana test left out ([`Hand::unpriced`]).
    fn force(&mut self, d: &Decision, code: u32) -> Result<Outcome, String> {
        let e = |e: StepError| format!("{e:?}");
        let arg = legal::arg_of(code);
        let cast = class_of(code) == class::CAST;
        self.cx(|cx| {
            cx.answer(d.frame, code)?;
            if cast {
                gx_core::control::cast::begin(cx, d.seat, arg)?;
            }
            Ok(())
        })
        .map_err(e)?;
        if !cast {
            let (slot, i) = activate::split(arg);
            self.unpriced(d.seat, slot, i).map_err(e)?;
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*self.book, &mut *self.x);
        step::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).map_err(e)
    }
    fn activations(&mut self, d: &Decision) -> Vec<u32> {
        let seat = usize::from(d.seat);
        let mut out = vec![];
        let bare = self.g.zone_slots(zone::stack(4)).is_empty();
        for &s in self.g.zone_slots(zone::graveyard(seat)) {
            let card = self.g.slots[usize::from(s)].card;
            let row = self.book.face(card, 0);
            // CR 117.1a: over a trigger only an instant, or a card with flash (702.8a), is cast.
            let now = bare || row.types & INSTANT != 0 || row.keywords & kw::FLASH != 0;
            if now && casting_active(&*self.book, card, 0).any(|c| c.legged()) {
                out.push(legal::code(class::CAST, cast::operand(s, YARD.1, YARD.0)));
            }
        }
        for z in [
            zone::battlefield(4),
            zone::hand(seat),
            zone::graveyard(seat),
        ] {
            for &s in self.g.zone_slots(z) {
                let sl = &self.g.slots[usize::from(s)];
                if z == zone::battlefield(4) && usize::from(sl.controller()) != seat {
                    continue;
                }
                // The front face's own abilities (numbered first); granted ones are left out.
                for i in 0..ABILITIES {
                    let Some(a) = self.book.ability(sl.card, 0, i) else {
                        break;
                    };
                    if !a.mana {
                        out.push(legal::code(
                            class::ACTIVATE,
                            u32::from(s) << 8 | u32::from(i),
                        ));
                    }
                }
            }
        }
        out
    }
    fn free_mana(&self, code: u32) -> bool {
        let legal::operand::Action::Mana { slot, ability } = legal::operand::decode(code) else {
            return false;
        };
        let card = self.g.slots[usize::from(slot)].card;
        (self.book.ability(card, 0, ability))
            .is_some_and(|a| autopay::mechanical_admit(&a, u128::MAX) != 0)
    }
    fn key(&mut self) -> Option<(u128, usize)> {
        let mut g = self.g.clone();
        for r in [
            offset_of!(FrameGame, forced)..offset_of!(FrameGame, reserve),
            offset_of!(FrameGame, ring)..FrameGame::SIZE,
        ] {
            g.frames[r].fill(0);
        }
        // The turn's count of answers (CR 733.3).
        let n = FrameGame::SIZE + offset_of!(FrameTurn, choices);
        g.frames[n..n + 2].fill(0);
        let mut out = vec![0; 1 << 20];
        let n = g.encode(&mut out).ok()?;
        Some((gx_blob::codec::hash(&out[..n]), n))
    }
    fn same(&self, other: &Self) -> bool {
        // The loop detection's counters (CR 733.4), which an undone cast resets, are no part of
        // the position: `forced`, `ring_n`, `ring_at` and `ring` of the bottom frame.
        let mut o = other.g.clone();
        for r in [
            offset_of!(FrameGame, forced)..offset_of!(FrameGame, reserve),
            offset_of!(FrameGame, ring)..FrameGame::SIZE,
        ] {
            o.frames[r.clone()].copy_from_slice(&self.g.frames[r]);
        }
        *self.g == *o
    }
    fn card(&self, slot: u16) -> u16 {
        self.g.slots[usize::from(slot)].card
    }
    fn board(&self) -> String {
        let bf = self.g.zone_slots(zone::battlefield(4));
        let one = |&s: &u16| {
            let sl = &self.g.slots[usize::from(s)];
            format!(
                "{}{}",
                sl.card,
                if sl.status & status::TAPPED != 0 {
                    "T"
                } else {
                    ""
                }
            )
        };
        format!(
            "battlefield {}",
            bf.iter().map(one).collect::<Vec<_>>().join(" ")
        )
    }
    fn field(&self) -> Vec<super::order::Obj> {
        let bf = self.g.zone_slots(zone::battlefield(4));
        bf.iter()
            .map(|&slot| {
                let sl = &self.g.slots[usize::from(slot)];
                super::order::Obj {
                    slot,
                    incarnation: sl.incarnation,
                    tapped: sl.status & status::TAPPED != 0,
                }
            })
            .collect()
    }
}
