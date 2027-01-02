//! `gx-core::payment::search::eased`: the no of a play whose own parts pay for one another.
//!
//! A card that one part of a cost puts into the graveyard can pay for another part (CR 601.2h). The end of a
//! search counts one such pair of parts; where there are more ([`Feeds::More`]), that nothing pays is no answer.
//! Then the question is asked once more for a cost that asks for less: what such cards could pay is taken off
//! it, and no part pays for another. Who can pay the real cost can pay this one, so its no holds for both. Its
//! yes holds for neither, and the answer stays open.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::GENERIC;

use super::plan::Plan;
use super::unit::{at, bits};
use super::{Answer, Ask, Told, Why};
use crate::payment::table::{Feeds, Goes, OWN, Own, Play, Seat, Set, Sum};

/// Room for the parts of an eased play.
#[derive(Default)]
struct Room {
    own: [Own; OWN],
    sum: Option<Sum>,
}

/// `play` without what the cards that its own parts put into the graveyard could pay there.
fn eased<'b>(play: &Play<'b>, seat: &Seat, room: &'b mut Room) -> Play<'b> {
    // How many cards of `set` can come: any card of which the records do not say what it is there may be one.
    let come = |set: Set| -> u8 {
        let of = |p: &Own| (p.puts(seat) & (set | seat.go_open)).count_ones() as u8;
        play.own.iter().map(|p| p.n.min(of(p))).sum()
    };
    room.own.iter_mut().zip(play.own).for_each(|(to, p)| {
        *to = *p;
        if p.digs() {
            to.n = p.n.saturating_sub(come(p.set));
        } else if p.puts(seat) != 0 {
            to.goes = Goes::Away;
        }
    });
    let told = |p: &&Sum| !p.digs() || play.own.iter().all(|q| q.puts(seat) & seat.go_open == 0);
    room.sum = play.sum.filter(told).copied();
    if let Some(p) = room.sum.as_mut().filter(|p| p.digs()) {
        let puts = play.own.iter().fold(0, |s, q| s | q.puts(seat));
        let most = bits((puts & p.set).into()).map(|x| at(&p.of, x));
        let most = u16::from(most.max().unwrap_or(0));
        p.need = p.need.saturating_sub(most * u16::from(come(p.set)));
    }
    let mut total = play.total;
    if play.delve != 0 {
        total[GENERIC] = total[GENERIC].saturating_sub(come(play.delve));
    }
    Play {
        total,
        own: room.own.get(..play.own.len()).unwrap_or(&[]),
        sum: room.sum.as_ref(),
        ..*play
    }
}

/// What `one` says of `ask`, with the plan to write; where that is no answer as its own parts pay for one another,
/// a no to the eased play is one. No plan is wanted for that.
pub(super) fn or_eased(
    ask: &Ask,
    plan: Option<&mut Plan>,
    mut one: impl FnMut(&Ask, Option<&mut Plan>) -> Told,
) -> Told {
    let told = one(ask, plan);
    if told.answer != Answer::Limit(Why::Size) || ask.play.feeds(ask.seat) != Feeds::More {
        return told;
    }
    let mut room = Room::default();
    let play = eased(ask.play, ask.seat, &mut room);
    let less = one(
        &Ask {
            play: &play,
            ..*ask
        },
        None,
    );
    Told {
        answer: match less.answer {
            Answer::No => Answer::No,
            _ => told.answer,
        },
        positions: told.positions.saturating_add(less.positions),
    }
}
