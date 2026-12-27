//! The permission `PERMIT` gives a player over one card, a row of the program (CR 601.3, 611.2a):
//! who it is for, how two of them on one card add up, a player who leaves, a full links pool.

use super::*;
use gx_prog::filter::cmp;
use gx_prog::side::{Permit, price, until};
use gx_prog::spell::{tally::WATCH_FROM, turn_history};

const fn row(until: u8) -> Permit {
    Permit {
        until,
        ..Permit::PLAIN
    }
}

/// This turn; until the end of the player's next turn; during it; until their next end step; while
/// the card is there: with their own cost, with mana of any type, and once watch 0 has counted.
pub(super) static ROWS: [Permit; 7] = [
    Permit::PLAIN,
    row(until::END_OF_YOUR_NEXT_TURN),
    row(until::DURING_YOUR_NEXT_TURN),
    row(until::YOUR_NEXT_END_STEP),
    row(until::WHILE_THERE),
    Permit {
        price: price::ANY_TYPE,
        ..row(until::WHILE_THERE)
    },
    Permit {
        cond: turn_history(WATCH_FROM, cmp::GE, 1),
        ..row(until::WHILE_THERE)
    },
];

impl World {
    /// `card` of the active player in exile, with permission `at` for `seat`.
    fn permitted(&mut self, card: u16, seat: u8, at: u8) -> ObjRef {
        let owner = self.at().1;
        let o = self.put(card, owner, zone::exile(4), Pos::Top);
        self.permit(o, seat, at).expect("PERMIT runs");
        o
    }

    fn permit(&mut self, o: ObjRef, seat: u8, at: u8) -> Result<(), ExecError> {
        self.run_on(seat, o.to_u32(), &format!("PERMIT ctx.self, ctx.controller, #{at}"))
    }

    fn permits(&self) -> usize {
        self.rows_of(link::PLAY_PERMIT)
    }

    /// Goes on to the main phase of `seat`'s next turn.
    fn turn_of(&mut self, seat: u8) {
        let now = self.at().0;
        self.go(|(n, a, s)| n > now && a == seat && s == gx_core::control::step::id::MAIN1);
    }
}

/// CR 601.3, 611.2a: the player it names alone, through the turns between and all of their next
/// turn, and no more after it, when the mark is gone too.
#[test]
fn a_permission_lasts_through_its_players_next_turn() {
    let mut w = World::new();
    let (_, active, _) = w.main1();
    let you = active;
    let o = w.permitted(FLASH, you, 1);
    for seat in 0..4 {
        assert_eq!(w.live(seat), seat == you, "seat {seat}");
    }
    w.turn_of((you + 1) % 4);
    assert!(w.live(you), "a turn between");
    w.turn_of(you);
    assert!(w.live(you), "the main phase of the next turn");
    w.go(|(_, a, s)| a == you && s == END);
    assert!(w.live(you), "its end step");
    w.turn_of((you + 1) % 4);
    assert!(!w.live(you), "the turn after it");
    assert_eq!((w.permits(), w.zone_of(o)), (0, zone::exile(4)));
}

/// Two permissions on one card are two marks, each with its own window; the same one twice says no
/// more than once (CR 611.2a). The card is offered once.
#[test]
fn two_permissions_on_one_card_each_keep_their_window() {
    let mut w = World::new();
    let you = w.main1().1;
    let o = w.permitted(FLASH, you, 0);
    w.permit(o, you, 1).expect("PERMIT runs");
    w.pool(you);
    assert_eq!((w.casts(you).len(), w.permits()), (1, 2));
    w.permit(o, you, 1).expect("PERMIT runs");
    assert_eq!(w.casts(you).len(), 1);
    w.turn_of(you);
    assert!(w.live(you), "the longer one goes on");
    w.turn_of((you + 1) % 4);
    assert_eq!((w.live(you), w.permits()), (false, 0));
}

/// CR 800.4a: the permission of a player who left ends, and another player's stays.
#[test]
fn a_player_who_leaves_takes_their_permission_along() {
    let mut w = World::new();
    let you = w.main1().1;
    let (gone, other) = ((you + 2) % 4, (you + 1) % 4);
    w.permitted(FLASH, gone, 1);
    let kept = w.permitted(FLASH, other, 1);
    w.run_op(gone, "LOSE_GAME ctx.controller").expect("a player loses");
    w.turn_of(other);
    assert_eq!(w.permits(), 1);
    assert!(w.live(other));
    assert!(w.g.links.iter().any(|l| l.link == link::PLAY_PERMIT && l.owner == kept.to_u32()));
}

/// A permission that finds no room in the links pool stops with an error; it is never dropped in
/// silence, and no other record is lost.
#[test]
fn a_permission_with_no_room_is_an_error() {
    let mut w = World::new();
    let you = w.main1().1;
    let o = w.permitted(FLASH, you, 0);
    let filler = w.put(BEAR, you, zone::battlefield(4), Pos::Top);
    let used = |w: &World| {
        let free: u32 = w.g.links_free.iter().map(|m| m.count_ones()).sum();
        w.g.links.len() - free as usize
    };
    let mut value = 0;
    while used(&w) < w.g.links.len() {
        w.emit(
            Event::new(K::LinkSet, 0)
                .with_a(filler.to_u32())
                .with_b(u32::from(link::RIOT) | value << 16)
                .with_cause(gx_state::event::emit::LINK_BY_VALUE),
        );
        value += 1;
    }
    w.permit(o, you, 1).expect_err("no room");
    assert_eq!((w.permits(), used(&w)), (1, w.g.links.len()));
    assert!(w.live(you), "the one it had");
}
