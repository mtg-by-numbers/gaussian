//! A library pick (a search's find, a scry's card) encodes the card the
//! seat sees (CR 701.23a, 401.2): two picks of different cards are two
//! rows, two copies of one card are two rows by their place among the
//! known copies, and a seat that was not shown the cards learns nothing.

gx_alloc::install!();

use gx_core::control::{activate, cast, land};
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic, frame_size};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_encode::SeatEncoder;
use gx_encode::kit;
use gx_encode::rows::{OPTION_W, Rows1};
use gx_encode::view::{Board, Named, Operand, Pending, SeatView};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

struct World {
    g: Box<St>,
    d: Box<Dv>,
}

impl World {
    fn new() -> Self {
        World {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
        }
    }

    fn apply(&mut self, ev: &Event) {
        assert!(emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), ev, &[]).is_ok());
    }

    /// Card `card` of `owner` at the bottom of its library, in slot `slot`.
    fn put(&mut self, slot: u32, owner: u8, card: u32) {
        let dest = pack_dest(zone::library(owner.into()), Pos::Bottom);
        self.apply(
            &Event::zone_move(0, slot, dest, Cause::Create).with_b(card | u32::from(owner) << 24),
        );
    }

    /// Seat `seat` looks at the card in `slot` (CR 701.22a).
    fn look(&mut self, slot: u16, seat: u8) {
        let incarnation = self.g.regions().slots[usize::from(slot)].incarnation;
        let o = ObjRef { slot, incarnation };
        self.apply(
            &Event::new(EventKind::LookAt, 0)
                .with_a(o.to_u32())
                .with_b(1 << seat),
        );
    }

    /// A `Choose` frame as the engine leaves it when it poses a library pick.
    fn pose(&mut self) -> u16 {
        let r = self.g.regions();
        let size = frame_size(FrameKind::Choose, r.slots.len(), 0);
        let at = usize::from(r.control.used);
        let f = r.frames.get_mut(at..at + size).expect("room for a frame");
        f.fill(0);
        f[frame::KIND] = FrameKind::Choose as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        r.control.used = (at + size) as u16;
        at as u16
    }

    fn view(&mut self, seat: u8) -> SeatView<'_> {
        SeatView::new(Board::new(&mut *self.g, None), seat)
    }
}

fn pick(frame: u16, answerer: u8, n: usize) -> Decision {
    Decision {
        seat: answerer,
        answerer,
        kind: DecisionKind::Choose,
        topic: Topic::Library,
        frame,
        count: n as u16,
        tag: 0,
    }
}

fn rows(w: &mut World, seat: u8, p: &Pending<'_>) -> Vec<Vec<i32>> {
    let w_ = usize::from(OPTION_W);
    let mut out = vec![0i32; w_ * p.codes.len()];
    assert_eq!(
        Rows1.encode_options(&w.view(seat), p, &mut out),
        Ok(p.codes.len())
    );
    out.chunks_exact(w_).map(<[i32]>::to_vec).collect()
}

/// Seat 1's library: slots 10 and 11 two different cards, 12 and 13 two
/// copies of one, 14 a card it was not shown. Seat 1 looked at 10 to 13.
fn world() -> World {
    let mut w = World::new();
    for (slot, card) in [(10, 301), (11, 302), (12, 303), (13, 303), (14, 304)] {
        w.put(slot, 1, card);
    }
    for slot in 10..14 {
        w.look(slot, 1);
    }
    w
}

#[test]
fn two_library_picks_of_different_cards_encode_differently() {
    let mut w = world();
    let at = w.pose();
    let codes = [code(class::CHOOSE, 10), code(class::CHOOSE, 11)];
    let d = pick(at, 1, 2);
    let p = Pending::of(&d, &codes);
    let o = w.view(1).options(&p).map(|o| o.operand());
    assert_eq!(o, Ok(Operand::Library));
    let r = rows(&mut w, 1, &p);
    assert_ne!(r[0], r[1], "two different cards share a row");
    assert_eq!((r[0][1], r[0][2]), (4, 301));
    assert_eq!((r[1][1], r[1][2]), (4, 302));
    // The other seats are refused the decision, so they read neither pick.
    for seat in [0u8, 2, 3] {
        assert!(w.view(seat).options(&p).is_err());
    }
}

#[test]
fn copies_of_one_card_are_told_apart_and_an_unseen_card_is_unlisted() {
    let mut w = world();
    let at = w.pose();
    let codes = [
        code(class::CHOOSE, 12),
        code(class::CHOOSE, 13),
        code(class::CHOOSE, 14),
    ];
    let d = pick(at, 1, 3);
    let p = Pending::of(&d, &codes);
    let r = rows(&mut w, 1, &p);
    assert_ne!(r[0], r[1], "two copies share a row");
    assert_eq!(r[0][2], 303);
    assert_eq!(r[1][2], 303 | 1 << 16);
    assert_eq!(
        (r[2][1], r[2][2]),
        (3, -1),
        "a card not shown names its identity"
    );
    // Every seat's kit pass: decode, hidden permutation, distinct rows.
    let rep = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p),
        3,
    );
    assert!(rep.is_ok(), "{rep:?}");
}

#[test]
fn another_seat_is_not_shown_the_cards() {
    let mut w = world();
    for seat in [0u8, 2, 3] {
        let v = w.view(seat);
        assert!(v.objects().all(|o| o.card == 0 || o.card < 300));
        let slots: Vec<Named> = [10u32, 12, 14]
            .iter()
            .map(|&s| {
                let at = 0xfff0u16;
                let c = [code(class::CHOOSE, s)];
                let d = pick(at, seat, 1);
                let p = Pending::of(&d, &c);
                v.options(&p)
                    .map(|o| o.get(0).map(|a| a.subject))
                    .ok()
                    .flatten()
                    .unwrap_or(Named::Unlisted)
            })
            .collect();
        assert!(slots.iter().all(|n| *n == Named::Unlisted), "{slots:?}");
    }
}

/// A search of library, hand and graveyard offers cards of all three zones in one `LIBRARY`
/// choice (CR 701.23a): the library card is named by card, the hand and graveyard cards are
/// listed objects, all three encode distinctly, the kit passes, and no other seat learns the
/// hand or library card.
#[test]
fn same_card_in_library_hand_and_graveyard_encodes_distinctly_and_hides_from_others() {
    let mut w = World::new();
    let put_in = |w: &mut World, slot: u32, z: u8| {
        let dest = pack_dest(z, Pos::Bottom);
        w.apply(&Event::zone_move(0, slot, dest, Cause::Create).with_b(305 | 1u32 << 24));
    };
    put_in(&mut w, 10, zone::library(1));
    put_in(&mut w, 11, zone::hand(1));
    put_in(&mut w, 12, zone::graveyard(1));
    w.look(10, 1);
    let at = w.pose();
    let codes = [
        code(class::CHOOSE, 10),
        code(class::CHOOSE, 11),
        code(class::CHOOSE, 12),
    ];
    let d = pick(at, 1, 3);
    let p = Pending::of(&d, &codes);
    let r = rows(&mut w, 1, &p);
    assert_ne!(r[0], r[1], "library and hand copy share a row");
    assert_ne!(r[0], r[2], "library and graveyard copy share a row");
    assert_ne!(r[1], r[2], "hand and graveyard copy share a row");
    // Library card is Named::Card (kind 4); hand and graveyard cards are Named::Object (kind 1).
    assert_eq!((r[0][1], r[0][2]), (4, 305));
    assert_eq!(r[1][1], 2);
    assert_eq!(r[2][1], 2);
    let rep = kit::check_seat(
        &Rows1,
        &mut *w.g,
        None::<&mut kit::Chars<'_, St, Dv>>,
        Some(&p),
        3,
    );
    assert!(rep.is_ok(), "{rep:?}");
    // Other seats see the graveyard card only, never the library or hand copy.
    for seat in [0u8, 2, 3] {
        let v = w.view(seat);
        let seen_305: Vec<_> = v.objects().filter(|o| o.card == 305).collect();
        assert_eq!(seen_305.len(), 1, "seat {seat} sees only graveyard copy");
        assert!(v.options(&p).is_err());
    }
}

/// An action on a card of a library or another hand that the seat may see names it, whatever the
/// action (CR 401.2, 402.3); one the seat may not see stays unlisted.
#[test]
fn every_action_names_a_known_hidden_card_and_hides_an_unknown_one() {
    let mut w = world();
    let hand = pack_dest(zone::hand(2), Pos::Bottom);
    for slot in [20u32, 21] {
        w.apply(&Event::zone_move(0, slot, hand, Cause::Create).with_b((slot + 300) | 2 << 24));
    }
    w.look(20, 1);
    let at = w.pose();
    let special = |kind: u32| move |slot: u16| code(class::SPECIAL, land::operand(slot, kind as u8));
    let actions: [&dyn Fn(u16) -> u32; 8] = [
        &special(land::action::PLAY_LAND),
        &special(land::action::SUSPEND),
        &special(land::action::FORETELL),
        &special(land::action::PLOT),
        &|slot| code(class::CAST, cast::operand(slot, 0, 0)),
        &|slot| code(class::MANA, activate::operand(slot, 0)),
        &|slot| code(class::ACTIVATE, activate::operand(slot, 0)),
        &|slot| code(class::CHOOSE, OBJECT_BASE + u32::from(slot)),
    ];
    for action in actions {
        for (slot, want) in [
            (11, Named::Card { card: 302, nth: 0 }),
            (13, Named::Card { card: 303, nth: 1 }),
            (14, Named::Unlisted),
            (20, Named::Card { card: 320, nth: 0 }),
            (21, Named::Unlisted),
        ] {
            let codes = [action(slot)];
            let d = Decision {
                topic: Topic::Hand,
                ..pick(at, 1, 1)
            };
            let p = Pending::of(&d, &codes);
            let guard = gx_alloc::check::arm();
            let got = w.view(1).options(&p).map(|o| o.get(0).map(|a| a.subject));
            assert_eq!(got, Ok(Some(want)), "action {:#x}", codes[0]);
            drop(guard);
            // The kit refuses an object choice that names nothing: no engine poses one.
            if want == Named::Unlisted {
                continue;
            }
            let rep = kit::check_seat(
                &Rows1,
                &mut *w.g,
                None::<&mut kit::Chars<'_, St, Dv>>,
                Some(&p),
                3,
            );
            assert!(rep.is_ok(), "{rep:?}");
        }
    }
}
