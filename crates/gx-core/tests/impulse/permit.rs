//! The permission `PERMIT` gives a player over one card, a row of the program (CR 601.3, 611.2a):
//! who it is for, how two of them on one card add up, a player who leaves, a full links pool.

use super::*;
use gx_prog::filter::cmp;
use gx_prog::side::{ONE_ROWS, Permit, price, until};
use gx_prog::spell::{tally::WATCH_FROM, turn_history};

const fn row(until: u8) -> Permit {
    Permit {
        until,
        ..Permit::PLAIN
    }
}

/// This turn; until the end of the player's next turn; during it; until their next end step; while
/// the card is there: with their own cost, with mana of any type, and once watch 0 has counted.
const CARD_ROWS: [Permit; 7] = [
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

/// One card of those exiled with the source, this turn.
const ONE_OF: Permit = Permit {
    exiled_with: true,
    one: true,
    ..Permit::PLAIN
};
/// The first row of [`ONE_OF`], and the row of a permission for each card exiled with the source.
const ONE: u8 = 7;
const EACH: u8 = ONE + ONE_ROWS as u8;

/// Those for one card, then the ones over the cards exiled with a source.
pub(super) static ROWS: [Permit; EACH as usize + 1] = {
    let mut rows = [ONE_OF; EACH as usize + 1];
    let mut i = 0;
    while i < CARD_ROWS.len() {
        rows[i] = CARD_ROWS[i];
        i += 1;
    }
    rows[EACH as usize].one = false;
    rows
};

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

impl World {
    /// `card` of the active player in exile, exiled with `source`.
    fn exiled_with(&mut self, source: ObjRef, card: u16) -> ObjRef {
        let owner = self.at().1;
        let o = self.put(card, owner, zone::exile(4), Pos::Top);
        let value = u32::from(link::tag(source.to_u32()));
        self.emit(Event::new(K::LinkSet, 0).with_a(o.to_u32()).with_b(value << 16));
        o
    }

    /// Poses the decision again after the store was written past it.
    fn repose(&mut self) {
        self.g.control.flags &= !gx_state::event::emit::DECISION_PENDING;
        legal::clear_tag(&mut self.x.legal_tag);
        self.dec = None;
        self.current();
    }

    /// Answers the current decision with `code`.
    fn play(&mut self, code: u32) {
        let d = self.current();
        let i = self.find_code(&d, code).expect("offered");
        self.dec = Some(self.apply_idx(&d, i));
    }
}

/// CR 601.3, 611.2a: each of two permissions of one source is for one card; a cast uses one up, and the
/// other stands. CR 607.2a: neither is for a card that another object exiled.
#[test]
fn each_permission_for_one_card_is_used_up_by_one_play() {
    let mut w = World::new();
    let you = w.main1().1;
    let source = w.put(BEAR, you, zone::battlefield(4), Pos::Top);
    let other = w.put(BEAR, you, zone::battlefield(4), Pos::Top);
    let cards = [0; 3].map(|_| w.exiled_with(source, FLASH));
    let foreign = w.exiled_with(other, FLASH);
    for _ in 0..2 {
        w.permit(source, you, ONE).expect("PERMIT runs");
    }
    w.pool(you);
    w.pool(you);
    w.pool(you);
    w.repose();
    let casts = w.casts(you);
    assert_eq!((w.permits(), casts.len()), (2, 3));
    assert!(!casts.contains(&exile_cast(foreign)));
    w.play(exile_cast(cards[0]));
    assert_eq!((w.permits(), w.casts(you).len()), (1, 2));
    w.play(exile_cast(cards[1]));
    assert_eq!((w.permits(), w.casts(you)), (0, vec![]));
}

/// CR 601.2, 734.1: a cast that is taken back gives the permission back with everything else, to the byte.
#[test]
fn a_play_taken_back_gives_its_permission_back() {
    let mut w = World::new();
    let you = w.main1().1;
    let source = w.put(BEAR, you, zone::battlefield(4), Pos::Top);
    let (card, land) = (w.exiled_with(source, FLASH), w.exiled_with(source, STUB_LAND));
    w.permit(source, you, ONE).expect("PERMIT runs");
    w.pool(you);
    w.repose();
    let before = w.g.clone();
    for code in [exile_cast(card), play_land(land)] {
        let h = gx_state::event::open_mark::<J, (), St>(&mut w.g, &()).expect("a mark");
        w.play(code);
        assert_eq!((w.permits(), w.casts(you).len()), (0, 0), "{code:#x}");
        gx_state::event::rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut [Event::ZERO; 64], &[]).expect("taken back");
        assert_eq!((w.permits(), &w.g.links, &w.g.links_free), (1, &before.links, &before.links_free));
        assert_eq!((w.casts(you).len(), w.lands(you).len()), (1, 1), "{code:#x}");
        w.repose();
    }
}

/// CR 607.2a, 608.2h: the permission is for the cards a source that is gone exiled. CR 611.2c: it is for a
/// card exiled after it began. One with no count is not used up, and ends with the turn (CR 514.2).
#[test]
fn a_permission_for_each_card_of_a_source_that_is_gone() {
    let mut w = World::new();
    let you = w.main1().1;
    let source = w.put(BEAR, you, zone::battlefield(4), Pos::Top);
    let first = w.exiled_with(source, FLASH);
    let to = pack_dest(zone::graveyard(usize::from(you)), Pos::Top);
    w.emit(Event::zone_move(0, source.to_u32(), to, Cause::Effect));
    w.permit(source, you, EACH).expect("PERMIT runs");
    let later = w.exiled_with(source, FLASH);
    w.pool(you);
    w.pool(you);
    w.repose();
    assert_eq!(w.casts(you).len(), 2);
    w.play(exile_cast(first));
    assert_eq!((w.permits(), w.casts(you)), (1, vec![exile_cast(later)]));
    w.turn_of((you + 1) % 4);
    assert_eq!((w.live(you), w.permits()), (false, 0));
}

/// CR 611.2a: each permission for one card is another, and one past the rows of its ability stops the
/// game with an error: it is never one with a permission that stands.
#[test]
fn a_permission_for_one_card_past_the_last_row_is_an_error() {
    let mut w = World::new();
    let you = w.main1().1;
    let source = w.put(BEAR, you, zone::battlefield(4), Pos::Top);
    for n in 1..=usize::from(ONE_ROWS) {
        w.permit(source, you, ONE).expect("PERMIT runs");
        assert_eq!(w.permits(), n);
    }
    w.permit(source, you, ONE).expect_err("no row");
    assert_eq!(w.permits(), usize::from(ONE_ROWS));
}
