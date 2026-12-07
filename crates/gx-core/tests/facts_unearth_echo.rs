//! The unearth and echo marks live in the facts word (D-ARCH1, ARCH1-m2; CR
//! 702.84a, 702.30a, 400.7). The exec and act halves are pinned where their
//! harnesses are: `unearth.rs` (the `UNEARTH` op sets bit `UNEARTHED` and
//! writes no link row) and `echo.rs` (`ECHO_SEAT` then `ECHO_ASKED`, no
//! `LinkSet`). This file pins the view half: `repl_index` lists the unearth
//! exile redirect from the facts word alone, with no live link row at all.

gx_alloc::install!();

use gx_core::replace::{self, Phase1, Rows};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::facts;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, unpack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::PullCx;
use gx_view::repl_index;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: gx_compile::layout::types::CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }

    fn em(&mut self, ev: Event) {
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }

    fn creature(&mut self) -> ObjRef {
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        self.em(Event::zone_move(0, 0, to, Cause::Create).with_b(1));
        self.g.obj(0).expect("live")
    }

    fn designate(&mut self, obj: ObjRef, id: u8) {
        self.em(Event::new(K::Designate, 0)
            .with_a(obj.to_u32())
            .with_seat(SEAT_NONE)
            .with_c(u32::from(id)));
    }

    /// The zone a destroy of `obj` ends in after phase 1.
    fn destroyed_to(&mut self, obj: ObjRef) -> u8 {
        let die = Event::zone_move(
            0,
            obj.to_u32(),
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Destroy,
        );
        let mut ev = [Event::ZERO; replace::MAX_ROWS];
        let mut app = [repl_index::EMPTY; replace::MAX_ROWS];
        let mut rows = Rows {
            ev: &mut ev,
            applied: &mut app,
            n: 0,
            result: 0,
        };
        rows.push(die).unwrap();
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        let out = replace::phase1(&mut *self.g, &mut *self.d, &mut pcx, &mut rows, 0, None)
            .expect("phase1");
        assert_eq!(out, Phase1::Done);
        unpack_dest(rows.rows()[0].c()).0
    }
}

/// (c) The view lists the unearth redirect after a `Designate` of `UNEARTHED`
/// and no link row anywhere: the destroy goes to exile, not the graveyard.
#[test]
fn the_view_lists_the_redirect_from_the_facts_word() {
    let mut w = World::new();
    let obj = w.creature();
    assert!(
        gx_core::control::step::none_used(w.g.links_free.as_slice(), w.g.links.len()),
        "no live link row"
    );
    assert_eq!(
        w.destroyed_to(obj),
        zone::graveyard(0),
        "not unearthed: a plain destroy"
    );

    w.designate(obj, facts::id::UNEARTHED);
    assert!(gx_core::control::step::none_used(
        w.g.links_free.as_slice(),
        w.g.links.len()
    ));
    assert_eq!(
        w.destroyed_to(obj),
        zone::exile(4),
        "unearthed: exiled instead (CR 702.84a)"
    );
}
