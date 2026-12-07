//! A mana ability limited to its controller's commander colour identity
//! (CR 903.4, 903.4f; docs/hld/05-cast-resolve.md "Mana potential"). Invented
//! cards: "Stub Twin Warden" (commander 401, white and blue), "Stub Mono
//! Warden" (commander 402, black) and "Stub Signet Rock" (card 64), a source
//! with one `{T}: add one mana` ability per colour, each carrying its colour's
//! bit. Four seats; every engine run is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::{activatable, potential};
use gx_core::control::commander;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::mana::{Supply, pays};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, mana_bit};
use gx_state::event::emit::commander as cmdr;
use gx_state::event::{Event, mana as unit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const ROCK: u16 = 64;
const TWIN: u16 = 401;
const MONO: u16 = 402;
const ROUTINES: u16 = 1000;
const W: u8 = 1;
const U: u8 = 1 << 1;
const B: u8 = 1 << 2;

/// A cost of one coloured pip: W U B R G C by index.
fn pip(i: usize) -> Pips {
    let mut p = [0u8; 8];
    p[i] = 1;
    p[GENERIC] = 0;
    p
}

struct Book {
    add: [Op; 3],
    words: [[u32; 1]; 5],
}

impl Book {
    fn new() -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut words = [[0u32; 1]; 5];
        for (i, w) in words.iter_mut().enumerate() {
            w[0] = unit::word(unit::key(0, i as u8, unit::GENERIC), 1);
        }
        Self { add, words }
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let w = self.words.get(usize::from(i))?;
        (card == ROCK).then(|| Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: w,
                routine: ROUTINES + card * 8 + u16::from(i),
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 1 << i,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
    fn identity(&self, card: u16) -> u8 {
        match card {
            TWIN => W | U,
            MONO => B,
            _ => 0,
        }
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

/// The slot of the rock created for `seat`.
fn rock(seat: u8) -> u32 {
    300 + 48 * u32::from(seat)
}

impl World {
    /// An empty store with the program, before any setup.
    fn shell() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        w
    }
    /// A Commander game whose seats have commanders `cmdrs`, then a rock
    /// owned by each seat in `rocks`.
    fn new(cmdrs: &[&[u16]; 4], rocks: &[u8]) -> Self {
        let mut w = Self::shell();
        w.start(cmdrs);
        for &s in rocks {
            w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, rock(s), to, Cause::Create)
                    .with_b(u32::from(ROCK) | u32::from(s) << 24);
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[rock(s) as usize].set_controller(s);
        }
        w
    }
    fn start(&mut self, cmdrs: &[&[u16]; 4]) {
        let decks: [&[u16]; 4] = [&DECK; 4];
        self.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            commander::start_with(cx, &setup, cmdrs, Options { autopay: false }).unwrap();
        });
    }
    fn with<T>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> T) -> T {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn identity(&self, seat: usize) -> u8 {
        cmdr::identity(&self.g.seats[seat])
    }
    /// Which of the rock's five abilities `seat` may activate (bit per colour).
    fn listed(&mut self, seat: u8, slot: u32) -> u8 {
        self.with(|cx| {
            (0..5u8)
                .filter(|&i| activatable(cx, seat, slot as u16, i, false))
                .fold(0, |m, i| m | 1 << i)
        })
    }
    fn potential(&mut self, seat: u8) -> (Supply, u32) {
        self.with(|cx| {
            let s = potential(cx, seat);
            (s, cx.env.mana_approx)
        })
    }
}

const NONE: &[u16] = &[];

/// CR 903.4: setup writes each seat's identity: the union of its
/// commanders' (two with partner), 0 for a seat with none (903.4f).
#[test]
fn setup_writes_the_seats_identity() {
    let mut w = World::shell();
    let armed = gx_alloc::check::arm();
    w.start(&[&[TWIN], NONE, &[MONO], &[TWIN, MONO]]);
    assert_eq!(armed.disarm(), 0);
    let got: Vec<u8> = (0..4).map(|s| w.identity(s)).collect();
    assert_eq!(got, [W | U, 0, B, W | U | B]);
}

/// CR 903.4, 903.4f: seat 0's commander is white and blue: its rock is
/// listed for the W and U abilities only, never B, R or G; it pays a white
/// spell and not a black, red or green one; and the potential counts one
/// flexible unit for it.
#[test]
fn the_rock_lists_only_the_commanders_colours() {
    let mut w = World::new(&[&[TWIN], NONE, &[MONO], NONE], &[0]);
    let armed = gx_alloc::check::arm();
    let listed = w.listed(0, rock(0));
    let (pot, approx) = w.potential(0);
    let pays_of = [0, 1, 2, 3, 4].map(|i| pays(&pot, &pip(i), 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(listed, W | U);
    assert_eq!(pays_of, [true, true, false, false, false]);
    assert_eq!((pot.flex.len, approx), (1, 0), "one unit for the rock");
}

/// CR 903.4f: a seat with no commander has an undefined identity, so the
/// rock adds nothing for it: no ability is listed, no mana counted.
#[test]
fn a_seat_with_no_commander_gets_no_mana() {
    let mut w = World::new(&[&[TWIN], NONE, &[MONO], NONE], &[1]);
    let armed = gx_alloc::check::arm();
    let listed = w.listed(1, rock(1));
    let (pot, _) = w.potential(1);
    let any = (0..5).any(|i| pays(&pot, &pip(i), 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(listed, 0);
    assert_eq!(pot.flex.len, 0);
    assert!(!any);
}

/// CR 903.4, 108.4a: a rock follows its controller's identity, not its
/// owner's: seat 3 (no commander) owns it, seat 0 (white and blue) controls
/// it and pays white with it; seat 3 cannot use it.
#[test]
fn a_stolen_rock_follows_its_controller() {
    let mut w = World::new(&[&[TWIN], NONE, &[MONO], NONE], &[3]);
    w.g.slots[rock(3) as usize].set_controller(0);
    let armed = gx_alloc::check::arm();
    let mine = w.listed(0, rock(3));
    let (pot, _) = w.potential(0);
    let (own, _) = w.potential(3);
    let ownlist = w.listed(3, rock(3));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(mine, W | U);
    assert!(pays(&pot, &pip(0), 0) && !pays(&pot, &pip(2), 0));
    assert_eq!((own.flex.len, ownlist), (0, 0));
    assert!(!pays(&own, &pip(0), 0));
}

/// The same rock under seat 2's control (black): it follows seat 2.
#[test]
fn a_rock_under_another_controller_follows_that_one() {
    let mut w = World::new(&[&[TWIN], NONE, &[MONO], NONE], &[3]);
    w.g.slots[rock(3) as usize].set_controller(2);
    let armed = gx_alloc::check::arm();
    let got = (w.listed(2, rock(3)), w.listed(0, rock(3)));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(got, (B, 0));
}

/// 03 "Undo marks": rolling back a game's setup clears the identity byte the
/// commander's `Designate` wrote.
#[test]
fn rollback_of_setup_clears_the_identity() {
    let mut w = World::shell();
    let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    w.start(&[&[TWIN], NONE, &[MONO], NONE]);
    assert_eq!((w.identity(0), w.identity(2)), (W | U, B));
    let mut keeps = [Event::ZERO; 4];
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!((0..4).map(|s| w.identity(s)).sum::<u8>(), 0);
}
