//! CR 101.4: what a player chose secretly is known to that player, and to who controls them (CR 724.4), until all is
//! revealed. Two games that differ in such an answer alone are one to every other seat: in the copy a blob is redacted
//! to, in the key that joins positions, in the encoder's view, and in the worlds a search deals.

gx_alloc::install!();

use gx_core::control::loops::fingerprint_redacted;
use gx_encode::view::{Board, SeatView};
use gx_prog::spell::tally::Clamp;
use gx_search::determinise::{Redeal, draw_answers};
use gx_state::event::emit::{LINK_APPEND, SECRET_LINK, secret};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::seat_view;

#[path = "secret_answers/trees.rs"]
mod trees;

const N: usize = 4;

fn put(g: &mut St, d: &mut Dv, ev: Event) -> Result<u32, String> {
    let o = emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).map_err(|e| format!("{e:?}"))?;
    Ok(o.to_u32())
}

fn chose(owner: u32, value: u16) -> Event {
    Event::new(K::LinkSet, 1)
        .with_a(owner)
        .with_b(u32::from(SECRET_LINK) | u32::from(value) << 16)
        .with_cause(LINK_APPEND)
}

/// A game in which seat 1 chose `answer` for an object on the stack and seat 2 chose 4.
fn game(answer: u32, shown: bool) -> (Box<St>, Box<Dv>) {
    game_by(1, answer, shown)
}

/// [`game`] in which `by` chose seat 1's answer.
fn game_by(by: u8, answer: u32, shown: bool) -> (Box<St>, Box<Dv>) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    for (s, life) in [20, 33, 7, 12].into_iter().enumerate() {
        g.seats[s].life = life;
    }
    let to = pack_dest(zone::stack(N), Pos::Top);
    let made = Event::zone_move(1, 10, to, Cause::Create).with_b(7);
    let owner = put(&mut g, &mut d, made).unwrap();
    for (seat, by, n) in [(1, by, answer), (2, 2, 4)] {
        let row = secret::row(seat, by, n).unwrap() | if shown { secret::SHOWN } else { 0 };
        put(&mut g, &mut d, chose(owner, row)).unwrap();
    }
    (g, d)
}

fn answers(g: &mut St) -> Vec<(u8, u16)> {
    let rows = g.regions().links.iter().filter(|l| l.link == SECRET_LINK);
    rows.map(|l| (secret::seat(l.value), l.value & secret::ANSWER))
        .collect()
}

/// What `seat` gets of `g`: its copy's rows, the key of the position, and the encoder's marks of the stack object.
fn seen(g: &St, seat: u8) -> (Vec<(u8, u16)>, u64, String) {
    let mut copy = Box::new(*g);
    seat_view::redact_links(&mut copy.links, (&g.slots, &g.seat_facts), seat, N);
    let mut keyed = Box::new(*g);
    let key = fingerprint_redacted(&mut *keyed, &Clamp::MASKED, seat, N);
    let mut marks = String::new();
    let mut encoded = Box::new(*g);
    let v = SeatView::new(Board::new(&mut *encoded, None), seat);
    v.object_marks(0, |m| marks += &format!("{m:?} "));
    (answers(&mut copy), key, marks)
}

#[test]
fn an_answer_is_known_to_who_chose_it_and_who_controls_them() {
    for ctl in [None, Some(3)] {
        for shown in [false, true] {
            let two = [5, 9].map(|n| {
                let mut g = game(n, shown).0;
                if let Some(c) = ctl {
                    g.seat_facts[1].ctl_by = c + 1;
                }
                g
            });
            for seat in 0..N as u8 {
                let [a, b] = [&two[0], &two[1]].map(|g| seen(g, seat));
                let knows = shown || seat == 1 || ctl == Some(seat);
                assert_eq!(a.0 == b.0, !knows, "the copy of seat {seat}: {a:?} {b:?}");
                assert_eq!(a.1 == b.1, !knows, "the key of seat {seat}");
                assert_eq!(
                    a.2 == b.2,
                    !knows,
                    "the view of seat {seat}: {} {}",
                    a.2,
                    b.2
                );
                // That both have chosen is no secret.
                assert_eq!(
                    a.0.iter().map(|x| x.0).collect::<Vec<_>>(),
                    [1, 2],
                    "seat {seat}"
                );
            }
        }
    }
}

/// Another player chose for one who left (CR 800.4g): the chooser knows the answer, who left doesn't.
#[test]
fn an_answer_chosen_for_another_is_known_to_who_chose_it() {
    for by in [0, 3] {
        let two = [5, 9].map(|n| game_by(by, n, false).0);
        for seat in 0..N as u8 {
            let [a, b] = [&two[0], &two[1]].map(|g| seen(g, seat));
            let knows = seat == by;
            assert_eq!(a.0 == b.0, !knows, "the copy of seat {seat}: {a:?} {b:?}");
            assert_eq!(a.1 == b.1, !knows, "the key of seat {seat}");
            assert_eq!(
                a.2 == b.2,
                !knows,
                "the view of seat {seat}: {} {}",
                a.2,
                b.2
            );
        }
        // Its own search deals it as it is.
        let mut g = game_by(by, 9, false).0;
        Redeal::new().blank_hidden_links(&mut g, by);
        draw_answers(&mut g, &trees::Book::new(), by, 7);
        assert_eq!(answers(&mut g)[0], (1, 9));
    }
}

/// The control ends, and with it what the former controller could read.
#[test]
fn an_answer_is_hidden_again_from_who_controls_the_player_no_more() {
    let mut g = game(9, false).0;
    g.seat_facts[1].ctl_by = 4;
    assert_eq!(seen(&g, 3).0, [(1, 9), (2, 0)]);
    g.seat_facts[1].ctl_by = 0;
    assert_eq!(seen(&g, 3).0, [(1, 0), (2, 0)]);
}

/// A world of seat 0 gives seats 1 and 2 any number from 0 to the highest life total, whatever they chose; what seat 2
/// chose stays in a world of its own.
#[test]
fn a_dealt_world_draws_the_answers_the_searcher_does_not_know() {
    let book = trees::Book::new();
    let mut met = [0u32; 34];
    for ws in 0..3_400u64 {
        let drawn = [5, 250].map(|n| {
            let mut g = game(n, false).0;
            Redeal::new().blank_hidden_links(&mut g, 0);
            draw_answers(&mut g, &book, 0, ws);
            answers(&mut g)
        });
        assert_eq!(drawn[0], drawn[1], "the world tells what was chosen");
        met[usize::from(drawn[0][0].1)] += 1;
        let mut own = game(5, false).0;
        Redeal::new().blank_hidden_links(&mut own, 2);
        draw_answers(&mut own, &book, 2, ws);
        assert_eq!(answers(&mut own)[1], (2, 4));
    }
    // A hundred each on average.
    assert!(met.iter().all(|&n| (55..=150).contains(&n)), "{met:?}");
}

/// Equal answers of one seat are a row each, and with the pool full the next one is refused and none is lost.
#[test]
fn a_full_pool_refuses_an_answer_by_name_and_drops_none() {
    let (mut g, mut d) = game(4, false);
    let owner = g.regions().links[0].owner;
    let row = secret::row(1, 1, 4).unwrap();
    let room = g.links.len() - 2;
    for k in 0..room {
        put(&mut g, &mut d, chose(owner, row)).unwrap_or_else(|e| panic!("row {k}: {e}"));
    }
    let full = answers(&mut g);
    assert_eq!(full.len(), g.links.len());
    let e = put(&mut g, &mut d, chose(owner, row)).unwrap_err();
    assert!(e.contains("Links"), "{e}");
    assert_eq!(answers(&mut g), full);
}
