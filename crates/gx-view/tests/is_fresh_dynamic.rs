//! #1375 item 18: [`derive::is_fresh`] must agree with [`derive::pull`]'s
//! fast path. A `ce` build that recorded a dynamic static condition (CR
//! 611.3a, the store's `DYN` bit) never takes it, because the condition may
//! read a facet no stamp carries (`SOURCE_UNTAPPED` reads `TAPPED`), so
//! `is_fresh` says `false` for `ce` and `chars` even while every stamp they
//! do read is current. A program without such a condition is unaffected.

gx_alloc::install!();

use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, static_cond};
use gx_view::derive::{self, Buffer, Pull, ViewId};

/// A 1/1 with "+2/+2 to this" while untapped.
const SENTRY: u16 = 1;

const STATICS: [Static; 1] = [Static {
    routine: 40,
    parts: 1,
    zones: 0,
}];

/// The permanent with the conditional static ("while untapped").
struct Gated;

/// The same permanent, its static unconditional.
struct Plain;

struct World<P> {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    p: P,
}

fn face() -> Face {
    Face {
        types: gx_compile::layout::types::CREATURE,
        power: 1,
        toughness: 1,
        ..Face::default()
    }
}

fn part(i: u8) -> Option<Part> {
    (i == 0).then_some(Part {
        ext: 0,
        layer: layer::L7C,
        op: Op::ModPt,
        arg: 0,
        p: 2,
        t: 2,
        from_regs: false,
        cda: false,
        filter: Filter::SELF,
    })
}

impl Program for Gated {
    fn face(&self, _card: u16, _face: u8) -> Face {
        face()
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == SENTRY { &STATICS } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 40).then(|| part(i)).flatten()
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        if card == SENTRY {
            static_cond::SOURCE_UNTAPPED
        } else {
            static_cond::NONE
        }
    }
}

impl Program for Plain {
    fn face(&self, _card: u16, _face: u8) -> Face {
        face()
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == SENTRY { &STATICS } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 40).then(|| part(i)).flatten()
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, _card: u16, _face: u8, _i: u8) -> u8 {
        static_cond::NONE
    }
}

impl<P: Program> World<P> {
    /// The permanent on the battlefield, then one `ce` pull with its program.
    fn new(p: P) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            p,
        };
        let ev = Event::zone_move(
            0,
            0,
            pack_dest(zone::battlefield(N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(SENTRY));
        emit::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &ev, &[]).expect("create");
        let armed = gx_alloc::check::arm();
        let r = derive::pull(&*w.g, &mut *w.d, &w.p, &mut *w.w, ViewId::Ce);
        assert_eq!(armed.disarm(), 0);
        assert!(matches!(r, Ok(Pull::Refreshed { .. })), "{r:?}");
        w
    }

    fn tap(&mut self) {
        let o = self.g.obj(0).expect("live").to_u32();
        let ev = Event::new(EventKind::Tap, 0).with_a(o);
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("tap");
    }

    fn is_fresh(&mut self, v: ViewId) -> bool {
        let parts = self.d.parts();
        derive::is_fresh(&parts.dr, v)
    }

    fn fresh_bit(&self, bit: u32) -> bool {
        self.d.fresh_mask() & bit != 0
    }

    fn pull_ce(&mut self) -> Pull {
        derive::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w, ViewId::Ce).expect("pull")
    }

    fn pull_chars(&mut self) -> Pull {
        derive::pull(&*self.g, &mut *self.d, &self.p, &mut *self.w, ViewId::Chars).expect("pull")
    }
}

/// CR 611.3a: the pull of `ce` after a tap of a `SOURCE_UNTAPPED` source
/// refreshes (its condition reads `TAPPED`), so `is_fresh` must say so for
/// `ce` and every view over it, or a caller trusts a stale `ce`.
#[test]
fn a_dynamic_static_keeps_ce_and_chars_from_reading_fresh() {
    let mut w = World::new(Gated);
    assert!(w.fresh_bit(derive::DYN), "the `ce` build recorded one");
    w.tap();
    assert!(
        w.fresh_bit(u32::from(ViewId::Ce.bit())),
        "no stamp `ce` reads moved"
    );
    assert!(!w.is_fresh(ViewId::Ce), "`ce` claims to be current");
    assert!(!w.is_fresh(ViewId::Chars), "`chars` claims to be current");
    assert!(matches!(w.pull_ce(), Pull::Refreshed { .. }));
}

/// The same tap with no dynamic static: every stamp `ce` reads is current,
/// so `is_fresh` names the pull's own answer (`Fresh`).
#[test]
fn a_tap_leaves_a_program_without_dynamic_statics_fresh() {
    let mut w = World::new(Plain);
    assert!(!w.fresh_bit(derive::DYN), "no dynamic static condition");
    w.tap();
    assert!(w.fresh_bit(u32::from(ViewId::Ce.bit())));
    assert!(w.is_fresh(ViewId::Ce));
    assert_eq!(w.pull_ce(), Pull::Fresh);
}

/// #1457 item 12 (CR 611.3a): a `GainLife`/`LoseLife` on a board with no
/// `LIFE_AT_LEAST` static (even while a `SOURCE_UNTAPPED` static is on the
/// battlefield) must not defeat the fast path for `Chars`.
#[test]
fn a_life_change_does_not_defeat_the_fast_path() {
    let mut w = World::new(Gated);
    let _ = w.pull_chars();
    let gain = Event::gain_life(0, 0, 5, 0);
    emit::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &gain, &[]).expect("gain life");
    let armed = gx_alloc::check::arm();
    let after_gain = w.pull_chars();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        after_gain,
        Pull::Fresh,
        "CR 611.3a: GainLife with no LIFE_AT_LEAST static must stay Pull::Fresh"
    );

    let lose = Event::lose_life(0, 0, 2, 0);
    emit::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &lose, &[]).expect("lose life");
    assert_eq!(
        w.pull_chars(),
        Pull::Fresh,
        "CR 611.3a: LoseLife with no LIFE_AT_LEAST static must stay Pull::Fresh"
    );
}

/// #1457 item 12 (CR 611.3a): `DYN` reflects the dynamic static conditions
/// actually active on the board, not the program's card pool. A dynamic card
/// sitting in a library never sets `DYN`.
#[test]
fn a_dynamic_card_off_board_never_sets_dyn() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let ev = Event::zone_move(0, 0, pack_dest(zone::library(0), Pos::Top), Cause::Create)
        .with_b(u32::from(SENTRY));
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("create in library");
    let armed = gx_alloc::check::arm();
    let r = derive::pull(&*g, &mut *d, &Gated, &mut *w, ViewId::Ce);
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(r, Ok(Pull::Refreshed { .. })), "{r:?}");
    assert_eq!(
        d.fresh_mask() & derive::DYN,
        0,
        "CR 611.3a: a dynamic card in a library must leave DYN clear"
    );
    assert!(derive::is_fresh(&d.parts().dr, ViewId::Ce));
    assert_eq!(
        derive::pull(&*g, &mut *d, &Gated, &mut *w, ViewId::Ce).expect("second pull"),
        Pull::Fresh
    );
}
