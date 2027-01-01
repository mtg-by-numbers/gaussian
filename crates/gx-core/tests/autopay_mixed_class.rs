//! One source, several restriction classes: a land with `{T}: add {C}`
//! (class 0) and `{T}: add {W}` / `{T}: add {U}` (class 64, the first entry of
//! `Program::mana_only`) is one exact counted bucket in `Supply::multi`
//! (3 alternatives, 1 unit) in the potential and one unit per class in
//! automatic payment's flexible step, so a `{W}` spell of that subtype is
//! listed and paid while a two-pip `{1}{W}` spell is not falsely listed
//! (#1459 item 34, #444 D-AP1; CR 106.6, 601.2g, 601.2h, 605.3a).
//! A source whose abilities share one class stays one unit with a type mask.
//!
//! Invented cards only: a `{W}` instant of subtype 1 ("Nest Passage"), a land
//! "Mixed Well" and a land "Twin Well". Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::activate::{Bar, potential};
use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

/// The `{W}` spell, printed subtype 1.
const SPELL: u16 = 1;
/// Mixed Well: `{T}: add {C}` (class 0); `{T}: add {W}`; `{T}: add {U}`
/// (class 64).
const MIXED: u16 = 2;
/// Twin Well: `{T}: add {W}`; `{T}: add {U}` (both class 64).
const TWIN: u16 = 3;

/// The one restricted-mana subtype (`Program::mana_only`).
const SUB1: u16 = 1;
/// Class `64 + 0`: the first entry of `Program::mana_only` (CR 106.6).
const CLASS_SUB1: u8 = 64;

/// Mana type nibbles (CR 106.1 order W, U, B, R, G, C).
const U: u8 = 1;
const C: u8 = 5;

const fn unit_word(class: u8, ty: u8) -> u32 {
    mana::word(mana::key(class, ty, mana::GENERIC), 1)
}

const KW: [u32; 1] = [unit_word(CLASS_SUB1, 0)];
const KU: [u32; 1] = [unit_word(CLASS_SUB1, U)];
const KC: [u32; 1] = [unit_word(0, C)];

/// `{W}`.
const COST_W: Pips = [1, 0, 0, 0, 0, 0, 0, 0];

const DECK: [u16; 20] = [SPELL; 20];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { spell, add }
    }

    fn mana(&self, consts: &'static [u32], routine: u16) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (MIXED, 0) => Some(self.mana(&KC, 20)),
            (MIXED, 1) => Some(self.mana(&KW, 21)),
            (MIXED, 2) => Some(self.mana(&KU, 22)),
            (TWIN, 0) => Some(self.mana(&KW, 23)),
            (TWIN, 1) => Some(self.mana(&KU, 24)),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let card_types = match card {
            SPELL => types::INSTANT,
            MIXED | TWIN => types::LAND,
            _ => 0,
        };
        Face {
            types: card_types,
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
        if card != SPELL {
            return None;
        }
        Some(Spell {
            cost: COST_W,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: 30,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 30).then(|| self.spell(SPELL, 0)).flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [MIXED, TWIN]
            .iter()
            .flat_map(|&c| (0..3).map(move |i| (c, i)))
            .filter_map(|(c, i)| self.ability_of(c, i))
            .find(|a| a.effect.routine == r)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        match card {
            SPELL => [SUB1, 0, 0, 0, 0, 0],
            _ => [0; SUBTYPE_CELLS],
        }
    }
    fn mana_only(&self) -> &[gx_prog::mana_only::Row] {
        use gx_prog::mana_only::{Row, of_subtype};
        const { &[Row::spells(of_subtype(SUB1))] }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// A started game whose seat `seat` controls `cards`, in that order from
    /// slot `300 + 4 * seat`.
    fn new(autopay: bool, cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let ev = Event::zone_move(b, src(s as u8, k as u32), to, Cause::Create)
                        .with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s as u8);
            }
        }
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

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }

    /// Drives the game to the active seat's first cast offer.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.find(&d, class::CAST).is_some() {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }

    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn src(seat: u8, k: u32) -> u32 {
    300 + 4 * u32::from(seat) + k
}

/// The bucket a supply holds for `(class, type mask)`, with its unit count.
fn bucket(s: &gx_core::mana::Supply, cls: u8, mask: u8) -> Option<u8> {
    (0..usize::from(s.flex.len))
        .find(|&i| {
            let key = s.flex.keys.get(i).copied().unwrap_or(0);
            // A bucket's type nibble holds `mana::NO_TYPE`; its mask holds types.
            mana::class(key) == cls && s.flex.masks.get(i).copied() == Some(mask)
        })
        .and_then(|i| s.flex.counts.get(i).copied())
}

fn fixed_units(s: &gx_core::mana::Supply) -> u32 {
    s.cells
        .iter()
        .map(|&c| u32::from(mana::count(c)))
        .sum::<u32>()
}

/// CR 106.6, 601.2g, 605.3a (#1459 item 34, #444 D-AP1): Mixed Well's `{C}`
/// unit is unrestricted and its `{W}`/`{U}` units are class 64, so the source
/// lands in `Supply::multi` as one exact counted bucket of three alternatives
/// (`sup.units() == 1`, `mana_approx == 0`): it pays `{W}` under class 64 and
/// `{C}` unrestricted, never over-counting its one tap to pay `{1}{W}`, and
/// automatic payment taps it for a `{W}` spell with its `{W}` ability.
#[test]
fn a_mixed_class_source_pays_or_can_pay() {
    let mut w = World::new(true, &[MIXED]);
    let armed = gx_alloc::check::arm();
    let (sup, approx) = w.with(|cx| {
        let s = potential(cx, 0);
        (s, cx.env.mana_approx)
    });
    assert_eq!(
        fixed_units(&sup),
        0,
        "mixed-class source lands in multi, none is merged as a fixed unit"
    );
    assert_eq!(sup.flex.len, 0, "exact multi bucket, not over-counted flex");
    assert_eq!(approx, 0);
    assert_eq!(
        (sup.multi.len, sup.multi.count[0], sup.multi.n_alts[0]),
        (1, 1, 3)
    );
    assert_eq!(sup.units(), 1, "one tap yields at most one unit");
    assert!(
        gx_core::mana::pays(&sup, &COST_W, 1u128 << CLASS_SUB1),
        "pays {{W}} under class 64"
    );
    let cost_c: Pips = [0, 0, 0, 0, 0, 1, 0, 0];
    assert!(
        gx_core::mana::pays(&sup, &cost_c, 0),
        "pays {{C}} unrestricted"
    );
    let cost_1w: Pips = [1, 0, 0, 0, 0, 0, 0, 1];
    assert!(
        !gx_core::mana::pays(&sup, &cost_1w, 1u128 << CLASS_SUB1),
        "one tap must not over-count to pay {{1}}{{W}}"
    );

    let got = w.with(|cx| autopay::next_except(cx, 0, &COST_W, Bar::NONE, 1u128 << CLASS_SUB1));
    assert_eq!(got, Auto::Ask, "a source of two classes is left to the search");

    let d = w.until_cast();
    let seat = d.seat;
    let cast = w.find(&d, class::CAST).expect("the {W} spell is offered");
    let p = decision(w.apply(&d, cast));
    let allocs = armed.disarm();
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(w.tapped(src(seat, 0)), "the mixed land paid the {{W}}");
    assert_eq!(w.pool_units(seat as usize), 0);
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
    assert_eq!(allocs, 0);
}

/// CR 106.6, 601.2g, 605.3a: Twin Well's two abilities share class 64, so
/// they stay one unit whose mask holds both types: the per-class change does
/// not fan every source out into one unit per type.
#[test]
fn a_uniform_source_still_merges() {
    let mut w = World::new(true, &[TWIN]);
    let armed = gx_alloc::check::arm();
    let sup = w.with(|cx| potential(cx, 0));
    assert_eq!(
        fixed_units(&sup),
        0,
        "a source with two cost-free abilities is a flexible unit"
    );
    assert_eq!(sup.flex.len, 1, "one class, one unit");
    assert_eq!(
        bucket(&sup, CLASS_SUB1, 1 << 0 | 1 << U),
        Some(1),
        "one unit paying either of its types"
    );
    assert_eq!(sup.units(), 1);

    let got = w.with(|cx| autopay::next_except(cx, 0, &COST_W, Bar::NONE, 1u128 << CLASS_SUB1));
    let allocs = armed.disarm();
    assert_eq!(
        got,
        Auto::Activate(src(0, 0) as u16, 0),
        "the plan taps the source's {{W}} ability"
    );
    assert_eq!(allocs, 0);
}
