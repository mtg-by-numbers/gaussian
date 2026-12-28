//! A face-down permanent on the wire (CR 708.2, 708.5): every seat is sent
//! its face-down power and toughness (`"pt":[2,2]`) and no keyword of the
//! hidden face; only its controller is sent its card. Hand-built store and
//! program, no card data.

gx_alloc::install!();

use gx_server::json::Out;
use gx_server::session::{Dv, N, Scratch, St};
use gx_server::record::Happened;
use gx_server::view::{Defs, For, Numbers, PUBLIC, write_event, write_view_with};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;
use gx_view::sba_cand::ty;

/// The hidden card: a 5/4 flier.
const MORPH: u16 = 7;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: ty::CREATURE,
            keywords: kw::FLYING,
            power: 5,
            toughness: 4,
            name: u32::from(card),
            mana_value: 6,
            ..Face::default()
        }
    }
}

/// Seat 1's MORPH in slot 0 on the battlefield, face down when `down`; the
/// view line written for `seat`.
fn view_line(down: bool, seat: u8) -> String {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let em = |g: &mut St, d: &mut Dv, ev: Event| {
        emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("emit");
    };
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 0, to, Cause::Create).with_b(u32::from(MORPH) | 1 << 24),
    );
    if down {
        let o = g.obj(0).expect("live").to_u32();
        em(&mut g, &mut d, Event::new(K::TurnFaceDown, 0).with_a(o));
    }
    let mut c = Box::new(Dv::ZERO);
    chars::pull(&*g, &mut *c, &Prog, &mut *x).expect("chars");
    let mut defs = Defs::default();
    let nums = Numbers::of(&mut g);
    let mut f = For {
        g: &mut g,
        seat,
        defs: &mut defs,
        nums: &nums,
    };
    let mut o = Out::new();
    o.obj();
    write_view_with(&mut o, &mut f, Some(&c.view()));
    o.end_obj();
    o.finish()
}

/// The member list of the one object in a view line.
fn slot0(line: &str) -> &str {
    let at = line.find("{\"o\":").expect("it is listed");
    let end = line[at..].find('}').expect("closed");
    &line[at..at + end]
}

#[test]
fn a_face_down_permanents_public_numbers_reach_every_seat() {
    let up = view_line(false, 0);
    assert!(
        slot0(&up).contains("\"card\":7") && slot0(&up).contains("\"pt\":[5,4]"),
        "face up, the opponent is sent the card: {up}"
    );
    let flying = format!("\"kw\":{}", kw::FLYING);
    assert!(slot0(&up).contains(&flying), "{up}");

    let opp = view_line(true, 0);
    let o = slot0(&opp);
    assert!(!o.contains("\"card\""), "no card for the opponent: {o}");
    assert!(
        o.contains("\"pt\":[2,2]"),
        "the face-down 2/2 (CR 708.2a): {o}"
    );
    assert!(!o.contains("\"kw\""), "no keyword of the hidden face: {o}");

    let own = view_line(true, 1);
    let o = slot0(&own);
    assert!(
        o.contains("\"card\":7"),
        "the controller is sent it (CR 708.5): {o}"
    );
    assert!(o.contains("\"pt\":[2,2]"), "{o}");
}

/// The `"ty"` type bits of slot 0, when listed.
fn ty_of(line: &str) -> Option<i64> {
    let o = slot0(line);
    let at = o.find("\"ty\":")? + 5;
    let end = o[at..].find([',', '}']).map_or(o.len(), |e| at + e);
    o[at..end].parse().ok()
}

/// CR 708.2a: a face-down permanent's current types are public, so a client
/// that does not know its card can write its type line. Nothing else of the
/// hidden face (name, cost, text, colour, mana value) is on any seat's line,
/// and a face-up object carries no `"ty"` (its types are its card's).
#[test]
fn a_face_down_permanents_current_types_reach_every_seat() {
    let creature = i64::from(ty::CREATURE);
    for seat in [0u8, 1] {
        let line = view_line(true, seat);
        assert_eq!(ty_of(&line), Some(creature), "seat {seat}: {line}");
    }
    assert_eq!(ty_of(&view_line(false, 0)), None, "face up");

    let opp = view_line(true, 0);
    let o = slot0(&opp);
    for leak in ["card", "face", "name", "cost", "text", "mv", "col"] {
        assert!(
            !o.contains(&format!("\"{leak}\"")),
            "the opponent's line holds no {leak}: {o}"
        );
    }
    assert!(!o.contains(":7"), "no card id value anywhere: {o}");
}

/// What `seat` is sent when seat 1's `card` goes from its library to exile face
/// down for seat 2 to look at (CR 406.3): each event of the batch, the cards first
/// shown by them, and the view after it.
fn hidden_exile(card: u16, seat: u8) -> String {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let em = |g: &mut St, d: &mut Dv, ev: Event| {
        emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("emit");
    };
    let lib = pack_dest(zone::library(1), Pos::Top);
    let ev = Event::zone_move(0, 0, lib, Cause::Create);
    em(&mut g, &mut d, ev.with_b(u32::from(card) | 1 << 24));
    let from = g.obj(0).expect("live").to_u32();
    let exile = pack_dest(zone::exile(N), Pos::Top);
    let to = Event::zone_move(0, from, exile, Cause::Effect);
    em(&mut g, &mut d, to);
    let o = g.obj(0).expect("live").to_u32();
    let rows = [
        to,
        Event::new(K::TurnFaceDown, 0).with_a(o),
        Event::new(K::Conceal, 0).with_a(o).with_b(1 << 1),
        Event::new(K::LookAt, 0).with_a(o).with_b(1 << 2),
        Event::new(K::LinkSet, 0).with_a(o).with_b(0x7F58 | 2 << 16),
    ];
    for ev in &rows[1..] {
        em(&mut g, &mut d, *ev);
    }
    let mut c = Box::new(Dv::ZERO);
    chars::pull(&*g, &mut *c, &Prog, &mut *x).expect("chars");
    let mut defs = Defs::default();
    let nums = Numbers::of(&mut g);
    let mut f = For {
        g: &mut g,
        seat,
        defs: &mut defs,
        nums: &nums,
    };
    let mut out = Out::new();
    out.obj();
    out.arr_at("events");
    for ev in &rows {
        let obj = |v: u32| f.g.slots.get(usize::from(v as u16)).copied();
        let objs = [obj(ev.a), obj(ev.b)];
        let h = Happened { ev: *ev, objs, left: 0 };
        write_event(&mut out, &mut f, &h);
    }
    out.end_arr();
    out.end_obj();
    let mut view = Out::new();
    view.obj();
    write_view_with(&mut view, &mut f, Some(&c.view()));
    view.end_obj();
    format!("{} {} {:?}", out.finish(), view.finish(), defs.fresh)
}

/// CR 406.3: the events and the view sent to the card's owner, or to a seat with
/// no part in it, are the same whatever the card is; only the seat that may look
/// is sent it.
#[test]
fn a_card_exiled_for_one_seat_to_look_at_is_sent_to_no_other() {
    for seat in 0..4u8 {
        let (a, b) = (hidden_exile(MORPH, seat), hidden_exile(MORPH + 1, seat));
        assert_eq!(a == b, seat != 2, "seat {seat}: {a}");
        assert_eq!(a.contains("\"card\":7"), seat == 2, "seat {seat}: {a}");
    }
}

/// The store of a game in which seat 1 owns MORPH face down in slots 0 (the battlefield) and 1 (the
/// stack) and face up in slot 2 (their hand, once shown to all), seat 2 owns it face down in slot 3, and seat 1
/// owns it face down in exile, foretold in slot 4 and not in slot 5.
fn lying_down() -> (Box<St>, Box<Dv>) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let places = [
        (1u32, zone::battlefield(N)),
        (1, zone::stack(N)),
        (1, zone::hand(1)),
        (2, zone::battlefield(N)),
        (1, zone::exile(N)),
        (1, zone::exile(N)),
    ];
    for (slot, (owner, z)) in places.into_iter().enumerate() {
        let to = pack_dest(z, Pos::Bottom);
        let made = Event::zone_move(0, slot as u32, to, Cause::Create);
        let made = made.with_b(u32::from(MORPH) | owner << 24);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &made, &[]).expect("emit");
        let o = g.obj(slot as u16).expect("live").to_u32();
        let ev = if z == zone::hand(1) {
            Event::new(K::Reveal, 0).with_a(o).with_b(15)
        } else {
            Event::new(K::TurnFaceDown, 0).with_a(o)
        };
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("emit");
        if z == zone::exile(N) {
            let hide = Event::new(K::Conceal, 0).with_a(o).with_b(0b1101);
            emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &hide, &[]).expect("emit");
        }
        if slot == 4 {
            let foretold = gx_core::marks::link::FORETOLD;
            let mark = Event::new(K::LinkSet, 0).with_a(o).with_b(u32::from(foretold) | 1 << 16);
            emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mark, &[]).expect("emit");
        }
    }
    (g, d)
}

/// The events `rows` of [`lying_down`] as `seat` is sent them.
fn told(rows: &dyn Fn(&St) -> Vec<Event>, seat: u8) -> String {
    let (mut g, mut d) = lying_down();
    let rows = rows(&g);
    for ev in &rows {
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), ev, &[]).expect("emit");
    }
    let mut defs = Defs::default();
    let nums = Numbers::of(&mut g);
    let mut f = For {
        g: &mut g,
        seat,
        defs: &mut defs,
        nums: &nums,
    };
    let mut o = Out::new();
    o.obj();
    o.arr_at("events");
    for ev in &rows {
        let obj = |v: u32| f.g.slots.get(usize::from(v as u16)).copied();
        let objs = [obj(ev.a), obj(ev.b)];
        let h = Happened { ev: *ev, objs, left: 0 };
        write_event(&mut o, &mut f, &h);
    }
    o.end_arr();
    o.end_obj();
    o.finish()
}

/// CR 708.9, 702.143f (#7906): as the game ends, every seat and the spectator are sent the cards that lie face
/// down on the battlefield and the stack and the foretold one, and no other card of exile or of a hand.
#[test]
fn the_end_of_the_game_names_what_lay_face_down() {
    for seat in [0, 2, 3, PUBLIC] {
        let line = told(&|_| vec![Event::new(K::GameOver, 0).with_b(1)], seat);
        let shown = &line[line.find("\"shown\":").expect("a list")..];
        for slot in [0, 1, 3, 4] {
            assert!(shown.contains(&format!("{{\"o\":{slot},\"card\":7")), "{seat}: {line}");
        }
        for slot in [2, 5] {
            assert!(!line.contains(&format!("\"o\":{slot},")), "{seat}: {line}");
        }
    }
}

/// CR 708.9, 800.4a (#7906): as a player leaves a game that goes on, the others are sent what that
/// player owned face down; a card of the hand goes unseen, and so does another player's face-down card.
#[test]
fn a_player_who_leaves_names_what_they_owned_face_down() {
    let leave = |g: &St| {
        let to = pack_dest(zone::NONE, Pos::Top);
        let gone = |i| Event::zone_move(0, g.obj(i).expect("live").to_u32(), to, Cause::Cease);
        // The departure names the cards that lie face down (`gx-core::control::leave`).
        let down = |i| gone(i).with_b(u32::from(MORPH));
        vec![Event::new(K::SeatLeaves, 0).with_b(1 << 1), down(0), down(1), gone(2)]
    };
    for seat in [0, 2, 3, PUBLIC] {
        let line = told(&leave, seat);
        for slot in [0, 1] {
            assert!(line.contains(&format!("{{\"o\":{slot},\"card\":7")), "{seat}: {line}");
        }
        assert!(line.contains("{\"o\":2,\"own\""), "{seat}: {line}");
        assert!(!line.contains("\"o\":3,"), "{seat}: {line}");
    }
}
