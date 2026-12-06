//! Multi-tap alternative costs (CR 601.2b, 601.2g, 601.2h; Issue #2984):
//! `alt_cast::leg_payable` and `costs::list` test the tapped permanents as a
//! set rather than one or two at a time.
//!
//! Invented cards:
//! - "Stub Trio": a sorcery costing `{5}{G}` with alternative cost `{G}` and
//!   tap three untapped creatures you control.
//! - "Stub Pair": a sorcery costing `{5}{G}` with alternative cost `{G}` and
//!   tap two untapped creatures you control.
//! - "Stub Elf": a creature with `{T}: add {G}`.
//! - "Stub Bear": a creature with no mana ability.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code, operand};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const TRIO: u16 = 2;
const PAIR: u16 = 3;
const ELF: u16 = 4;
const BEAR: u16 = 5;

const R_TRIO: u16 = 100;
const R_PAIR: u16 = 101;
const R_ELF: u16 = 102;

/// `{5}{G}` and `{G}` (W=0, U=1, B=2, R=3, G=4, C=5, S=6, generic=7).
const FIVE_GREEN: Pips = [0, 0, 0, 0, 1, 0, 0, 5];
const GREEN: Pips = [0, 0, 0, 0, 1, 0, 0, 0];
const GREEN_WORD: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const CONSTS: [u32; 1] = [GREEN_WORD];

const CREATURE_FILTER: Filter = Filter {
    atoms: [
        Atom {
            kind: atom::TYPE_ANY,
            cmp: cmp::EQ,
            value: CREATURE as i16,
            clauses: 0,
        },
        Atom {
            kind: 0,
            cmp: 0,
            value: 0,
            clauses: 0,
        },
        Atom {
            kind: 0,
            cmp: 0,
            value: 0,
            clauses: 0,
        },
        Atom {
            kind: 0,
            cmp: 0,
            value: 0,
            clauses: 0,
        },
    ],
    atoms_n: 1,
    ..Filter::ANY
};

struct Book {
    ret: [Op; 2],
    add_g: [Op; 3],
    trio_alt: [Casting; 1],
    pair_alt: [Casting; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add_g = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_g).unwrap();
        Self {
            ret,
            add_g,
            trio_alt: [Casting {
                flags: flag::ALTERNATIVE,
                pips: GREEN,
                alt: Leg {
                    kind: leg::TAP_UNTAPPED,
                    n: 3,
                    filter: CREATURE_FILTER,
                },
                ..Default::default()
            }],
            pair_alt: [Casting {
                flags: flag::ALTERNATIVE,
                pips: GREEN,
                alt: Leg {
                    kind: leg::TAP_UNTAPPED,
                    n: 2,
                    filter: CREATURE_FILTER,
                },
                ..Default::default()
            }],
        }
    }

    fn elf_ability(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add_g,
                consts: &CONSTS,
                routine: R_ELF,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }

    fn sorcery(&self, routine: u16) -> Spell<'_> {
        Spell {
            cost: FIVE_GREEN,
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            ELF | BEAR => CREATURE,
            _ => 0,
        };
        Face {
            types,
            power: 1,
            toughness: 1,
            name: u32::from(card) + 1,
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
        match card {
            TRIO => Some(self.sorcery(R_TRIO)),
            PAIR => Some(self.sorcery(R_PAIR)),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            R_TRIO | R_PAIR => Some(self.sorcery(r)),
            _ => None,
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ELF && i == 0).then(|| self.elf_ability())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == R_ELF).then(|| self.elf_ability())
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            TRIO => &self.trio_alt,
            PAIR => &self.pair_alt,
            _ => &[],
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    placed: [u32; 4],
}

fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

fn in_hand(seat: u8, k: u32) -> u32 {
    480 + 10 * u32::from(seat) + k
}

fn hand_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, 0))
}

fn choose_code(o: ObjRef) -> u32 {
    code(class::CHOOSE, u32::from(o.slot) + operand::OBJECT_BASE)
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            placed: [0; 4],
        };
        w.g.set_rng(&Xoshiro256::from_seed(11));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn em(&mut self, ev: impl FnOnce(u16) -> Event) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), &[]).unwrap()
        })
    }

    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.em(|b| {
            Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24)
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    fn board(&mut self, seat: u8, cards: &[u16]) -> Vec<ObjRef> {
        let bf = zone::battlefield(4);
        cards
            .iter()
            .map(|&c| {
                let k = self.placed[usize::from(seat)];
                self.placed[usize::from(seat)] += 1;
                let o = self.put(at(seat, k), c, seat, bf);
                // Clear summoning sickness so the mana creatures can tap now.
                self.g.slots[usize::from(o.slot)].status &= !zone::status::SICK;
                o
            })
            .collect()
    }

    fn hand(&mut self, seat: u8, k: u32, card: u16) -> u32 {
        let z = zone::hand(usize::from(seat));
        u32::from(self.put(in_hand(seat, k), card, seat, z).slot)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn has_code_armed(&mut self, d: &Decision, want: u32) -> bool {
        let posing = d.frame;
        let armed = gx_alloc::check::arm();
        let mut found = false;
        for i in 0..d.count {
            let c = self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
            });
            if c == want {
                found = true;
            }
        }
        assert_eq!(armed.disarm(), 0);
        found
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }

    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let codes = self.codes(d);
        codes.iter().position(|&c| c == want).map(|i| i as u16)
    }

    /// Advances until seat 0 holds priority in its own first main phase
    /// (sorcery timing, empty stack).
    fn until_seat0_main1(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..4000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority
                && d.seat == 0
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("seat 0 main1 not reached");
    }

    fn zone_of(&self, slot: u32) -> u8 {
        self.g.slots[slot as usize].zone
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 601.2b, 601.2g, 601.2h: alternative cost `{G}` + tap 3 untapped creatures
/// when the seat has 3 green mana creatures and no other green source. Tapping
/// any single one leaves `{G}`, but tapping all 3 leaves none, so the card is
/// not listed castable.
#[test]
fn three_tap_alt_cost_is_not_castable_when_all_three_are_only_green_sources() {
    let mut w = World::new();
    let _elves = w.board(0, &[ELF, ELF, ELF]);
    let slot = w.hand(0, 0, TRIO);
    let d = w.until_seat0_main1();

    let offered = w.has_code_armed(&d, hand_code(slot));
    assert!(
        !offered,
        "no 3-set of creatures leaves a green source untapped"
    );
    assert!(
        w.codes(&d).iter().all(|&c| class_of(c) != class::CAST),
        "no cast should be offered"
    );
}

/// CR 601.2b, 601.2g, 601.2h: adding a 4th creature that is not a mana source
/// makes `{G}` + tap 3 untapped creatures payable; after picking two mana
/// creatures, the 3rd pick offers only the non-mana creature (never the last
/// green source), and the spell reaches the stack.
#[test]
fn three_tap_alt_cost_with_fourth_non_mana_creature_offers_only_paying_picks() {
    let mut w = World::new();
    let creatures = w.board(0, &[ELF, ELF, ELF, BEAR]);
    let (e0, e1, e2, bear) = (creatures[0], creatures[1], creatures[2], creatures[3]);
    let slot = w.hand(0, 0, TRIO);
    let d = w.until_seat0_main1();

    let cast_idx = w
        .index_of(&d, hand_code(slot))
        .expect("castable with a 4th non-mana creature");

    // Printed cost {5}{G} is unpayable, so the alternative is taken directly
    // and the first tap pick is posed.
    let armed = gx_alloc::check::arm();
    let p1 = decision(w.apply(&d, cast_idx));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(p1.kind, DecisionKind::Choose);
    let i0 = w.index_of(&p1, choose_code(e0)).expect("e0 completable");
    let armed = gx_alloc::check::arm();
    let p2 = decision(w.apply(&p1, i0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(p2.kind, DecisionKind::Choose);
    let i1 = w.index_of(&p2, choose_code(e1)).expect("e1 completable");
    let armed = gx_alloc::check::arm();
    let p3 = decision(w.apply(&p2, i1));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(p3.kind, DecisionKind::Choose);
    assert!(
        w.has_code_armed(&p3, choose_code(bear)),
        "non-mana creature completes a paying set"
    );
    assert!(
        !w.has_code_armed(&p3, choose_code(e2)),
        "last green source must not be offered for the final tap"
    );
    let ib = w.index_of(&p3, choose_code(bear)).expect("bear offered");
    let armed = gx_alloc::check::arm();
    let after = decision(w.apply(&p3, ib));
    assert_eq!(armed.disarm(), 0);
    // Autopay activates the remaining elf for {G} and commits the spell.
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.zone_of(slot), zone::stack(4), "spell cast on stack");
}

/// CR 601.2b, 601.2g, 601.2h: 2-tap `leg_payable` case — alternative cost `{G}`
/// and tap 2 untapped creatures when the seat has only 2 green mana creatures.
/// Each single tap leaves `{G}`, but no completing pair exists, so the card is
/// not listed castable.
#[test]
fn two_tap_alt_cost_is_not_castable_when_no_completing_pair_exists() {
    let mut w = World::new();
    let _elves = w.board(0, &[ELF, ELF]);
    let slot = w.hand(0, 0, PAIR);
    let d = w.until_seat0_main1();

    let offered = w.has_code_armed(&d, hand_code(slot));
    assert!(
        !offered,
        "no 2-set of creatures leaves a green source untapped"
    );
}
