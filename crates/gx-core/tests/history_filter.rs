//! The damage-history filter's mask read (M1S-7; CR 120.2a, 510.2): the
//! shared `target::mark_of` fills `FilterCx::mark` from the source's per-turn
//! damage record for a filter that carries the atom, and reads nothing (the
//! store untouched, the mask 0) for any other filter. Armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act;
use gx_core::exec;
use gx_core::target::mark_of;
use gx_prog::filter::{self, Atom, Candidate, Filter, FilterCx, atom, cmp, sig};
use gx_state::event::Event;
use gx_state::journal::{FullLog, FullLogError, FullMark};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// The card id of [`Faces`]' one creature face.
const FIGHTER: u16 = 1;

/// A program whose one face is a creature (02-signature `types` bit 3).
struct Faces;

impl Program for Faces {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            ..Default::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

/// Keeps every emitted row.
struct Rows {
    rows: [Event; 64],
    n: usize,
}

impl FullLog for Rows {
    fn append(&mut self, ev: &Event) {
        if let Some(r) = self.rows.get_mut(self.n) {
            *r = *ev;
        }
        self.n += 1;
    }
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

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Rows,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Rows {
                rows: [Event::ZERO; 64],
                n: 0,
            },
            next: 0,
        }
    }

    /// Card `card` onto the battlefield under `owner`.
    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, to, Cause::Create)
            .with_b(u32::from(card) | (owner as u32) << 24);
        let mut quiet = Rows {
            rows: [Event::ZERO; 64],
            n: 0,
        };
        gx_state::event::emit::<gx_state::journal::NoJournal, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut quiet,
            &ev,
            &[],
        )
        .unwrap()
    }

    /// One `act` call over `rows`; returns the rows it emitted.
    fn act(&mut self, rows: &[Event]) -> u32 {
        let mut pcx = PullCx::new(&Faces, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<gx_state::journal::NoJournal, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            rows,
            &[],
            &[],
        )
        .expect("act");
        assert_eq!(armed.disarm(), 0, "act allocated");
        match r {
            act::Acted::Done { emitted, .. } => u32::from(emitted),
            other => panic!("{other:?}"),
        }
    }
}

/// The compiled history filter, and one that never reads the mask.
fn filters() -> (Filter, Filter) {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::DEALT_TO_CONTROLLER,
        cmp: cmp::EQ,
        value: 1,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    (f.with_reads(), Filter::ANY)
}

/// The mask follows the record: empty before any damage, the damaged seat's
/// bit after, and only for the source that dealt it (CR 510.2).
#[test]
fn the_mask_is_the_sources_damage_record() {
    let mut t = Game::new();
    let (hist, _) = filters();
    let src = t.bf(FIGHTER, 0);
    let other = t.bf(FIGHTER, 0);
    let armed = gx_alloc::check::arm();
    assert_eq!(mark_of(&mut *t.g, &hist, src.to_u32()), 0);
    assert_eq!(armed.disarm(), 0);
    t.act(&[exec::damage(src.to_u32(), 1, 2, true)]);
    let armed = gx_alloc::check::arm();
    assert_eq!(mark_of(&mut *t.g, &hist, src.to_u32()), 0b10);
    assert_eq!(mark_of(&mut *t.g, &hist, other.to_u32()), 0);
    assert_eq!(armed.disarm(), 0);
}

/// A filter without the atom never reads the record: the mask stays 0 even
/// where the source has damaged a seat, so a game whose cards name no history
/// atom pays nothing.
#[test]
fn a_filter_without_the_atom_reads_nothing() {
    let mut t = Game::new();
    let (_, plain) = filters();
    let src = t.bf(FIGHTER, 0);
    t.act(&[exec::damage(src.to_u32(), 1, 2, true)]);
    assert_eq!(mark_of(&mut *t.g, &plain, src.to_u32()), 0);
}

/// The mask feeds the atom: the damaged seat's permanent passes the filter
/// the shared helper's mask is tested against, and no other seat's does.
#[test]
fn the_mask_decides_which_controllers_pass() {
    let mut t = Game::new();
    let (hist, _) = filters();
    let src = t.bf(FIGHTER, 0);
    t.act(&[exec::damage(src.to_u32(), 1, 2, true)]);
    let cx = FilterCx {
        mark: mark_of(&mut *t.g, &hist, src.to_u32()),
        ..FilterCx::default()
    };
    let owned_by = |seat: u32| Candidate {
        sig: 1u128 << (sig::CTL + seat),
        ..Candidate::default()
    };
    assert!(filter::test(&hist, &owned_by(1), &cx));
    assert!(!filter::test(&hist, &owned_by(0), &cx));
}
