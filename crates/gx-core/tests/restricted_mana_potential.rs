//! A restricted mana ability's `ready` answer is its own: the per-`{T}`-shape
//! cache in `gx-core::control::activate::potential` must not hand it the
//! answer computed for an unrestricted ability on the same source (CR 605.1a,
//! 602.5), in either ability order. Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::ARTIFACT;
use gx_core::control::activate::potential;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, step};
use gx_core::mana::Supply;
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, EventKind as K, mana as unit};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Two mana abilities: the unrestricted one adds one `{G}`, then the
/// restricted one adds `{G}{G}` only while its controller has three
/// permanents (CR 605.1a, 602.5).
const GW: u16 = 1;
/// The same two abilities in the other order: restricted `{G}{G}` first,
/// unrestricted `{G}` second.
const WG: u16 = 2;
/// A third permanent, so the restriction holds.
const FILLER: u16 = 3;

const R_G: u16 = 100;
const R_RESTRICTED_G: u16 = 101;

const DECK: [u16; 20] = [FILLER; 20];

fn requires_three() -> Leg {
    Leg {
        kind: leg::REQUIRES_CONTROL,
        n: 3,
        filter: Filter::ANY,
    }
}

struct Book {
    one_g: [Op; 3],
    one_g_const: [u32; 1],
    two_g: [Op; 3],
    two_g_const: [u32; 1],
    restricted: [Leg; 1],
}

impl Book {
    fn new() -> Self {
        let mut one_g = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut one_g).unwrap();
        let mut two_g = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut two_g).unwrap();
        let g = unit::key(0, 4, unit::GENERIC);
        Self {
            one_g,
            one_g_const: [unit::word(g, 1)],
            two_g,
            two_g_const: [unit::word(g, 2)],
            restricted: [requires_three()],
        }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let (ops, consts, costs) = match routine {
            R_G => (&self.one_g, &self.one_g_const, &[][..]),
            R_RESTRICTED_G => (&self.two_g, &self.two_g_const, &self.restricted[..]),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                consts,
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: ARTIFACT,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let routine = match (card, i) {
            (GW, 0) | (WG, 1) => R_G,
            (GW, 1) | (WG, 0) => R_RESTRICTED_G,
            _ => return None,
        };
        self.by_routine(routine)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.by_routine(routine)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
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
        let _ = w.step();
        w
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    /// Puts a new `card` owned by seat 0 on the battlefield.
    fn put(&mut self, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card))
            .with_c(pack_dest(zone::battlefield(4), Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    fn supply(&mut self) -> (Supply, u32) {
        let _ = self.step();
        self.with(|cx| {
            let s = potential(cx, 0);
            (s, cx.env.mana_approx)
        })
    }
}

fn fixed(s: &Supply, ty: u8) -> u32 {
    s.cells
        .iter()
        .filter(|&&c| unit::count(c) > 0 && unit::ty(unit::key_of(c)) == ty)
        .map(|&c| u32::from(unit::count(c)))
        .sum()
}

/// With two permanents the restriction fails. The two sources are the same
/// pair of abilities in both orders: the unrestricted `{G}` must count in
/// each, and the restricted `{G}{G}` in neither. Admitting the restriction
/// in `free` is not enough: if the restricted ability took the unrestricted
/// answer from the per-`{T}` cache, `WG` (restricted first) would lose its
/// `{G}`, and `GW` (unrestricted first) would count the restricted ability
/// and bump the approximation.
#[test]
fn a_restricted_answer_is_not_read_from_the_unrestricted_cache() {
    let mut w = World::new();
    let _gw = w.put(GW);
    let _wg = w.put(WG);

    let _guard = gx_alloc::check::arm();
    let (sup, approx) = w.supply();

    assert_eq!(
        fixed(&sup, 4),
        2,
        "one {{G}} from each unrestricted ability"
    );
    assert_eq!(
        sup.flex.len, 0,
        "no flexible unit: each source yields one type"
    );
    assert_eq!(sup.units(), 2, "the restricted {{G}}{{G}} is not counted");
    assert_eq!(
        approx, 0,
        "only the unrestricted answer was read per source"
    );
}

/// With a third permanent the restriction holds: both abilities count on each
/// source, and since both add the same key (`{G}`) with unequal amounts (1 vs
/// 2), each source keeps the larger `{G}{G}` yield (`fixed(&sup, 4) == 4`)
/// with `mana_approx == 0` (D-AP1, #444).
#[test]
fn the_restricted_ability_counts_once_its_condition_holds() {
    let mut w = World::new();
    let _gw = w.put(GW);
    let _wg = w.put(WG);
    let _filler = w.put(FILLER);

    let _guard = gx_alloc::check::arm();
    let (sup, approx) = w.supply();

    assert_eq!(
        fixed(&sup, 4),
        4,
        "both GW and WG keep the larger restricted {{G}}{{G}} yield"
    );
    assert_eq!(sup.multi.len, 0, "single dominating key merges into cells");
    assert_eq!(sup.units(), 4);
    assert_eq!(
        approx, 0,
        "constant-amount alternatives on one key are exact"
    );
}
