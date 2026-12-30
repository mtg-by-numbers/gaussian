//! `gx-core::control::replace::entry::tucked`: the order of the cards of a merged or melded permanent that goes
//! into its owner's library (CR 731.3a, 713.8a).
//!
//! Its owner says it before the batch is written, once the replacements have settled where the permanent
//! goes. [`stage`] marks the move itself ([`pile::ORDER_WAITS`]), so no row is added; the frame's entry stage
//! then asks its owner for the uppermost card, then the next, each a word-kind choice among the cards left
//! in the order of the pile ([`pile::Tucked`]). The fold puts them so, and only their owner knows them there.

use gx_state::event::emit::pile::{self, ORDER_WAITS, ORIG_DEST, Tucked};
use gx_state::event::emit::seen;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, Flow, FrameRef, GameStore, Off, StepError, choose, packed};
use super::{frame_row, pending_mark};
use crate::replace::Rows;

/// The link that stands for such a move in [`pending_mark`]: no mark row has it.
pub(super) const TAG: u16 = 0xFFFD;

/// How many cards of the permanent that `ev` moves its owner puts into their library, and that player.
fn tucked<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> Option<(u32, u8)> {
    if ev.kind != K::ZoneMove as u8 {
        return None;
    }
    let (r, (piles, _)) = g.regions_piles();
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))?;
    let s = r.slots.get(usize::from(si))?;
    let p = piles.get(usize::from(s.pile.checked_sub(1)?))?;
    Some((pile::cards_tucked(p, ev, r.n), s.owner()))
}

/// Whether some move of `evs` puts several cards of one permanent into its owner's library. Costs a game
/// without such a permanent one test a batch.
#[inline(always)]
pub(crate) fn any<G: EmitStore + ?Sized>(g: &mut G, evs: &[Event]) -> bool {
    let (_, (piles, free)) = g.regions_piles();
    pile::any(piles, free) && any_cold(g, evs)
}

#[cold]
#[inline(never)]
fn any_cold<G: EmitStore + ?Sized>(g: &mut G, evs: &[Event]) -> bool {
    evs.iter()
        .any(|ev| tucked(g, ev).is_some_and(|(k, _)| k > 1))
}

/// Marks each move of `rows` for whose cards an order is to be said, and answers whether there is one. A move
/// whose library is shuffled in the same batch has none, nor one in a random order.
#[cold]
#[inline(never)]
pub(crate) fn stage<G: EmitStore + ?Sized>(g: &mut G, rows: &mut Rows<'_>) -> bool {
    // Engine point (CR 731.3a): wrong, the cards go there as they lay.
    if gx_state::mutant::on("tucked-cards-keep-their-order") {
        return false;
    }
    let mut any = false;
    for i in 0..rows.n {
        let Some(&ev) = rows.rows().get(i) else {
            break;
        };
        let Some((k, own)) = tucked(g, &ev).filter(|&(k, _)| k > 1) else {
            continue;
        };
        let shuffled =
            (rows.rows().iter().skip(i)).any(|e| e.kind == K::Shuffle as u8 && e.seat() == own);
        let home = ev.b & ORIG_DEST != 0;
        let random = !home && ev.b & seen::RANDOM != 0;
        // Engine point (CR 731.3a, 903.9b): wrong, four cards or more keep their order when a commander goes home.
        let many =
            home && k > 3 && gx_state::mutant::on("many-tucked-beside-a-commander-keep-order");
        let asks = !(shuffled || random || many);
        any |= asks;
        if let Some(e) = rows.ev.get_mut(i) {
            // What an instruction said there of who sees the card (`seen`) gives way to the order.
            let row = Tucked::default().put(ev);
            *e = row.with_b(row.b | (u32::from(asks) * ORDER_WAITS));
        }
    }
    any
}

/// How many cards are left to name in the question that `f` asks now; `None` for any other.
pub(in crate::control) fn options<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u8> {
    let (row, _) = pending_mark(cx, f).filter(|&(_, link)| link == TAG)?;
    let ev = frame_row(cx, f, &Off::at(G::SLOTS), row);
    let (k, _) = tucked(cx.g, &ev)?;
    u8::try_from(k.saturating_sub(Tucked::of(&ev).step(k))).ok()
}

/// Asks the owner of the permanent that row `row` of `f` moves for the next card.
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Result<Flow, StepError> {
    let ev = frame_row(cx, f, &Off::at(G::SLOTS), row);
    let who = tucked(cx.g, &ev).map(|(_, own)| own);
    let live = cx.live_mask();
    let Some(seat) = who.filter(|&s| choose::has(live, s)) else {
        return answer(cx, f, row, None).map(|()| Flow::Continue);
    };
    let spec = choose::Spec {
        kind: choose::kind::WORD,
        seat,
        min: 1,
        max: 1,
        apnap: false,
        dest: f.at,
        reg: 0,
    };
    packed::ask(cx, f, &spec)?;
    Ok(Flow::Continue)
}

/// Takes the card named, `None` when its owner left the game, into row `row` of `f`; the last one goes
/// without saying.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    value: Option<u16>,
) -> Result<(), StepError> {
    let o = Off::at(G::SLOTS);
    let ev = frame_row(cx, f, &o, row);
    let k = tucked(cx.g, &ev).map_or(0, |(k, _)| k);
    let said = Tucked::of(&ev);
    let step = said.step(k);
    let left = k.saturating_sub(step);
    let (row_said, more) = match value.map(u32::from).filter(|&v| v < left) {
        Some(v) => (said.named(v, left).put(ev), step + 2 < k),
        None => (ev, false),
    };
    let b = row_said.b & !ORDER_WAITS | (u32::from(more) * ORDER_WAITS);
    let at = packed::spot(cx.g, f, &o, row)?;
    if row_said.c() != ev.c() {
        // Bytes 12 to 15 of the row: its `c` and its flag and seat byte.
        let w = row_said.to_bytes();
        let word = u32::from_le_bytes([w[12], w[13], w[14], w[15]]);
        cx.set(at + 12, 4, u64::from(word))?;
    }
    cx.set(at + 8, 4, u64::from(b))
}
