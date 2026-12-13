//! `gx-core::control::combat::reselect`: choosing again which player,
//! planeswalker or battle an attacking creature attacks (CR 508.7).
//!
//! `RESELECT creature` (`exec::reselect`) asks this module for the defenders the
//! creature may be pointed at and for the combat row it attacks now; the new
//! target is one `ReselectAttack` event (CR 508.7a: the creature stays attacking
//! and is not considered to have attacked again, so no `DeclareAttacker` row and
//! no "attacks" trigger).
//!
//! **The defenders offered** (CR 508.7c): each opponent of the attacking player
//! still in the game, each planeswalker such an opponent controls, and each
//! battle such an opponent protects. Gaussian plays every multiplayer game with
//! the attack-multiple-players option (CR 802.2), so CR 508.7d (the one defending
//! player of a game without it) never narrows the list, and the range of
//! influence (CR 508.7e, 801) does not exist in Commander: every opponent in
//! the game is in range. The attacking player and its own permanents are never
//! offered, nor a seat that has left the game (CR 800.4a). The creature's present
//! target is offered too: choosing it changes nothing.
//!
//! **What is not checked** (CR 508.7b): the requirements, restrictions and costs
//! of declaring attackers do not apply to the new defender.
//!
//! Order of the list: the seats in ascending order, then the permanents in slot
//! order; a choice index is a position in it.
//!
//! Cost: runs only when a `RESELECT` executes; two scans of the slot table.

use gx_state::event::EmitStore;
use gx_state::event::emit::{combat_role, protector_of};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::derive::Buffer;

use super::{n_rows, ty};
use crate::exec::{SEAT_LIMIT, seats};

/// The header byte of the `left` seat mask (13-seat-header.toml).
const LEFT_AT: usize = 4;

/// One defender an attacking creature may be reselected onto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Defender {
    /// The event's `b`: a seat index, or a planeswalker's or battle's `ObjRef`.
    pub target: u32,
    /// The seat attacked: the seat itself, a planeswalker's controller or a
    /// battle's protector.
    pub seat: u8,
}

/// The target of the attacking creature `o`'s combat row, `None` when `o` has no
/// attacker row (CR 508.7: only an attacking creature is reselected).
pub(crate) fn target_of<G: EmitStore + ?Sized>(g: &mut G, o: u32) -> Option<u32> {
    let n = n_rows(g);
    g.regions()
        .combatants
        .get(..n)?
        .iter()
        .find(|c| c.obj == o && c.flags & combat_role::MASK == combat_role::ATTACKER)
        .map(|c| c.target)
}

/// The defenders `attacking` may point a creature at (module docs): how many
/// there are, and the `want`-th of them in list order when it exists. Caller
/// pulled `ViewId::Chars` into `d`.
pub(crate) fn defenders<G: EmitStore, D: Buffer>(
    g: &mut G,
    d: &D,
    attacking: u8,
    want: usize,
) -> (usize, Option<Defender>) {
    let n = seats(g);
    let left = g
        .regions()
        .header
        .seat_fields
        .get(LEFT_AT)
        .copied()
        .unwrap_or(0);
    let mut total = 0usize;
    let mut found = None;
    let mut take = |x: Defender, total: &mut usize| {
        if *total == want {
            found = Some(x);
        }
        *total += 1;
    };
    let opponent = |s: usize| {
        (s != usize::from(attacking) || gx_state::mutant::on("reselect-offers-attacking-seat"))
            && s < n
            && left & (1u8 << (s & 7)) == 0
    };
    // Engine point (CR 508.7c): the seats are listed from the last to the
    // first, so a choice index names another defender.
    let last_first = gx_state::mutant::on("reselect-lists-seats-last-first");
    for s in (0..n)
        .map(|k| if last_first { n - 1 - k } else { k })
        .filter(|&s| opponent(s))
    {
        take(
            Defender {
                target: s as u32,
                seat: s as u8,
            },
            &mut total,
        );
    }
    let bf = zone::battlefield(g.regions().n);
    let v = d.view();
    let r = g.regions();
    for (si, s) in r.slots.iter().enumerate() {
        if s.zone != bf || s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = gx_view::chars::get(&v, si) else {
            continue;
        };
        let types = gx_view::chars::types(&e);
        let seat = if types & ty::BATTLE != 0 {
            protector_of(s.cmdr)
        } else if types & ty::PLANESWALKER != 0 {
            Some(e.controller())
        } else {
            None
        };
        if let Some(seat) = seat.filter(|&x| opponent(usize::from(x))) {
            let target = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32();
            debug_assert!(target >= SEAT_LIMIT);
            take(Defender { target, seat }, &mut total);
        }
    }
    (total, found)
}
