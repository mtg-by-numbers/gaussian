//! Listing activated abilities does not walk the mana potential again for each
//! one (`gx_core::control::activate::afford::less`; CR 601.2h, 602.2b, 118.10).
//!
//! With `T` sources, one "tapped for mana" trigger, one source whose ability costs
//! mana and `A` activated abilities with `{T}` (whose permanents are sources
//! too), one priority list reads the book in `O(T + A)` ability reads. A walk of
//! the whole potential for each ability asked would read `O(T x A)`.
//! Every run is armed: zero allocations.

gx_alloc::install!();

use core::sync::atomic::{AtomicUsize, Ordering};
use gx_view::ce::part::features::Features;

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, On, Spell, Trigger, mana_bit, seat, this};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type J = Undo;
type Dv = n4::Derived;

/// "`{T}`: add `{C}`."
const SOURCE: u16 = 2;
/// "Whenever you tap a permanent for `{C}`, add `{C}`."
const ECHO: u16 = 3;
/// "`{1}`, `{T}`: add `{G}{G}`."
const COUPLED: u16 = 4;
/// "`{T}`: add `{C}`" and "`{1}`, `{T}`: do nothing."
const WORKER: u16 = 5;

const BASE_SLOT: u16 = 300;
const ROUTINES: u16 = 100;
const ECHO_ROUTINE: u16 = 900;
const DECK: [u16; 20] = [1; 20];

const C: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
const GG: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 2)];

struct Book {
    add: [Op; 3],
    nothing: [Op; 1],
    ability_reads: AtomicUsize,
}

impl Book {
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let routine = ROUTINES + 8 * card + u16::from(i);
        let mut cost = [0u8; 8];
        let (mana, consts): (bool, &'static [u32]) = match (card, i) {
            (SOURCE | WORKER, 0) => (true, &C),
            (COUPLED, 0) => {
                cost[GENERIC] = 1;
                (true, &GG)
            }
            (WORKER, 1) => {
                cost[GENERIC] = 1;
                (false, &[])
            }
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost,
            tap: true,
            mana: mana && mana_bit(false, true, false, false),
            effect: Spell {
                ops: if mana { &self.add } else { &self.nothing },
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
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
        self.ability_reads.fetch_add(1, Ordering::Relaxed);
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == ECHO && i == 0).then_some(Trigger {
            on: On::Tapped,
            seat: seat::YOU,
            this: this::FOR_MANA,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.add,
                consts: &C,
                routine: ECHO_ROUTINE,
                ..Spell::EMPTY
            },
        })
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == ECHO_ROUTINE).then(|| self.trigger(ECHO, 0, 0)).flatten()
    }
    fn has_mana_trigger(&self) -> bool {
        true
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

/// The ability reads of one priority list of seat 0 on a board of `t` sources
/// and `a` workers, and the activations it offers.
fn reads(t: usize, a: usize) -> (usize, usize) {
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let mut book = Book {
        add: [Op::ZERO; 3],
        nothing: [Op::ZERO; 1],
        ability_reads: AtomicUsize::new(0),
    };
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut book.add).unwrap();
    assemble("RET", &mut book.nothing).unwrap();
    g.set_rng(&Xoshiro256::from_seed(3));
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &book, &mut *x);
    let mut log = ();
    {
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let decks: [&[u16]; 4] = [&DECK; 4];
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start_with(&mut cx, &setup, Options { autopay: false }).unwrap();
        let cards = [ECHO, COUPLED]
            .into_iter()
            .chain(core::iter::repeat_n(SOURCE, t))
            .chain(core::iter::repeat_n(WORKER, a));
        for (k, card) in cards.enumerate() {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, u32::from(BASE_SLOT) + k as u32, to, Cause::Create)
                .with_b(u32::from(card));
            let o = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[usize::from(o.slot)].set_controller(0);
        }
    }
    let mut o = step::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let posed = loop {
        let p = decision(o);
        if p.kind == DecisionKind::Priority && p.seat == 0 {
            break p;
        }
        o = apply::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, p.tag, 0).unwrap();
    };
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    let f = cx.frame(posed.frame).unwrap();
    let armed = gx_alloc::check::arm();
    book.ability_reads.store(0, Ordering::Relaxed);
    let n = gx_core::legal::fill(&mut cx, f, posed.kind);
    let read = book.ability_reads.load(Ordering::Relaxed);
    assert_eq!(armed.disarm(), 0);
    let offered = cx.env.legal[..n as usize]
        .iter()
        .filter(|&&c| class_of(c) == class::ACTIVATE)
        .count();
    (read, offered)
}

/// CR 601.2h, 602.2b: the list reads the book `O(T + A)` times, not `O(T x A)`,
/// and offers the `{1}, {T}` ability of every worker (another source pays it).
#[test]
fn a_priority_list_reads_the_book_in_sources_plus_abilities() {
    let (small, offered_small) = reads(8, 8);
    let (large, offered_large) = reads(24, 24);
    assert_eq!((offered_small, offered_large), (8, 24));
    // Three times the board: linear is at most 3.5 times the reads, quadratic is 9.
    assert!(
        large * 2 <= small * 7,
        "expected O(T + A) reads: 8+8 took {small}, 24+24 took {large}"
    );
}
