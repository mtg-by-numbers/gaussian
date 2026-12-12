//! "Any type that a permanent could produce" (`spell_legs::COULD_PRODUCE`,
//! CR 106.7, 602.5b) through `step` and `apply`: a mana ability that adds one
//! type is offered only while some permanent passing the leg's filter has a
//! mana ability that could add it. Tapped state is ignored, the filter's
//! controller is read for the activator, and two such lands facing each other
//! add nothing. Every card in a library is one instant costing `{R}`. Every
//! run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::LAND;
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, mana_bit};
use gx_prog::spell_legs::COULD_PRODUCE;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// The `{R}` instant every library holds.
const SPELL: u16 = 1;
/// A land with `{R}` gated on an opponent's land that could make `{R}`.
const PRISM_OPP: u16 = 10;
/// A land with `{R}` gated on a land its controller controls that could.
const PRISM_YOU: u16 = 11;
/// A land: `{T}`: add `{R}`.
const MTN: u16 = 12;
/// A land: `{T}`: add `{G}`.
const FOREST: u16 = 13;
const R_SPELL: u16 = 99;
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const DECK: [u16; 20] = [SPELL; 20];

/// Lands, with the controller relation `p` ([`patch`]).
fn lands(p: u8) -> Filter {
    let ty = u128::from(LAND) << sig::TYPES;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: ty,
        want: ty,
        patch: p,
    };
    f.n = 1;
    f.with_reads()
}

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    opp: [Leg; 1],
    you: [Leg; 1],
}

impl Book {
    fn new() -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let leg = |p| Leg {
            kind: COULD_PRODUCE,
            n: 3,
            filter: lands(p),
        };
        Self {
            spell,
            add,
            opp: [leg(patch::CTRL_NE)],
            you: [leg(patch::CTRL_EQ)],
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            ops: &self.spell,
            timing: Timing::Instant,
            regs: 1,
            routine: R_SPELL,
            ..Spell::EMPTY
        }
    }

    fn by_card(&self, card: u16) -> Option<Ability<'_>> {
        static R: [u32; 1] = [RED];
        static G: [u32; 1] = [GREEN];
        let (consts, costs, tap): (&'static [u32], &[Leg], bool) = match card {
            PRISM_OPP => (&R, &self.opp, true),
            PRISM_YOU => (&R, &self.you, true),
            MTN => (&R, &[], true),
            FOREST => (&G, &[], true),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine: 200 + card,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if card >= PRISM_OPP { LAND } else { 0 },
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
        (card == SPELL).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == R_SPELL).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.by_card(card).filter(|_| i == 0)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.by_card(r.checked_sub(200)?)
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&DECK; 2];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, NoLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    /// Puts a new `card` owned by `seat` on the battlefield.
    fn put(&mut self, seat: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(zone::battlefield(4), Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, NoLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut NoLog,
            &mut env,
            dec.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn find_code(&mut self, dec: &Decision, want: u32) -> Option<u16> {
        let (posing, kind) = (dec.frame, dec.kind);
        (0..dec.count).find(|&i| {
            self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                legal::nth(cx, f, kind, u32::from(i)).unwrap()
            }) == want
        })
    }

    fn main1(&mut self) -> Decision {
        let mut dec = self.step();
        for _ in 0..400 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == 0
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return dec;
            }
            // No attack and no block: every creature stays where it is.
            let idx = if matches!(
                dec.kind,
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers
            ) {
                self.find_code(&dec, code(class::DONE, 0))
                    .expect("declaring none is offered")
            } else {
                0
            };
            dec = self.apply_idx(&dec, idx);
        }
        panic!("never reached seat 0's main phase");
    }

    /// Whether `o`'s ability 0 is offered as a mana ability.
    fn mana_offered(&mut self, dec: &Decision, o: ObjRef) -> bool {
        self.find_code(dec, code(class::MANA, activate::operand(o.slot, 0)))
            .is_some()
    }

    /// Whether some spell is offered to cast.
    fn castable(&mut self, dec: &Decision) -> bool {
        (0..dec.count).any(|i| {
            self.with(|cx| {
                let f = cx.frame(dec.frame).unwrap();
                legal::class_of(legal::nth(cx, f, dec.kind, u32::from(i)).unwrap())
            }) == class::CAST
        })
    }

    fn tap(&mut self, o: ObjRef) {
        self.g.slots[usize::from(o.slot)].status |= status::TAPPED;
    }
}

/// A world with `cards` (owner, card) on the battlefield, at seat 0's first
/// main phase; `tapped` of them tapped.
fn at_main(cards: &[(u8, u16)], tapped: &[usize]) -> (World, [ObjRef; 4], Decision) {
    let mut w = World::new();
    let mut objs = [ObjRef::from_u32(0); 4];
    for (o, &(seat, card)) in objs.iter_mut().zip(cards) {
        *o = w.put(seat, card);
    }
    for &t in tapped {
        w.tap(objs[t]);
    }
    let dec = w.main1();
    (w, objs, dec)
}

/// CR 106.7: an opponent's land that could make `{R}` lets the prism make it,
/// tapped or not; the prism alone then pays for the `{R}` spell.
#[test]
fn an_opponents_land_that_could_make_the_type_enables_it() {
    for tapped in [&[][..], &[1][..]] {
        let (mut w, [prism, ..], dec) = at_main(&[(0, PRISM_OPP), (1, MTN)], tapped);
        let guard = gx_alloc::check::arm();
        assert!(w.mana_offered(&dec, prism), "tapped: {tapped:?}");
        assert!(w.castable(&dec), "castable with only the prism");
        drop(guard);
    }
}

/// CR 106.7: no opponent land, or one that cannot make the type, enables
/// nothing; the activator's own lands are not an opponent's.
#[test]
fn another_type_or_your_own_land_does_not() {
    for cards in [
        &[(0, PRISM_OPP)][..],
        &[(0, PRISM_OPP), (1, FOREST)][..],
        &[(0, PRISM_OPP), (0, MTN)][..],
    ] {
        let (mut w, [prism, ..], dec) = at_main(cards, &[]);
        let guard = gx_alloc::check::arm();
        assert!(!w.mana_offered(&dec, prism), "{cards:?}");
        drop(guard);
    }
    let (mut w, _, dec) = at_main(&[(0, PRISM_OPP), (1, FOREST)], &[]);
    assert!(!w.castable(&dec), "nothing could pay the {{R}}");
}

/// A filter that reads the activator's own lands: another land of its own
/// that could make the type counts, the prism itself does not.
#[test]
fn a_filter_naming_your_lands_counts_them_but_not_the_source() {
    let (mut w, [prism, ..], dec) = at_main(&[(0, PRISM_YOU)], &[]);
    assert!(!w.mana_offered(&dec, prism), "its own ability adds nothing");
    let (mut w, [prism, ..], dec) = at_main(&[(0, PRISM_YOU), (0, MTN)], &[]);
    assert!(w.mana_offered(&dec, prism));
}

/// CR 106.7: two such lands facing each other make nothing.
#[test]
fn two_prisms_facing_each_other_add_nothing() {
    let (mut w, [mine, theirs, ..], dec) = at_main(&[(0, PRISM_OPP), (1, PRISM_OPP)], &[]);
    let guard = gx_alloc::check::arm();
    assert!(!w.mana_offered(&dec, mine));
    assert!(!w.mana_offered(&dec, theirs));
    assert!(!w.castable(&dec));
    drop(guard);
}

/// The opponent's prism reads its own opponents: seat 0's land that could make
/// `{R}` lets seat 1's prism, and so seat 0's prism, make it.
#[test]
fn a_prism_is_followed_for_its_own_controller() {
    let (mut w, [mine, ..], dec) = at_main(&[(0, PRISM_OPP), (1, PRISM_OPP), (0, MTN)], &[]);
    assert!(w.mana_offered(&dec, mine));
    let (mut w, [mine, ..], dec) = at_main(&[(0, PRISM_OPP), (1, PRISM_OPP), (0, FOREST)], &[]);
    assert!(!w.mana_offered(&dec, mine));
}
