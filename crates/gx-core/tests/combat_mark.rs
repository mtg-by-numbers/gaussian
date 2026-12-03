//! #437: a combat payment's undo mark replays. CR 508.1a opens the mark
//! before the first declare-attackers decision and CR 508.1h-508.1j close it
//! when the cost is paid, so a decision and an answer both sit under an open
//! mark (03 "Undo marks", "Savepoints"; 10 "Combat"). The record is a
//! `gx-log` record, so every decision replays to the live store, and the
//! mark's open, the savepoint lines and the close are the rows that make it
//! match. Every engine call runs armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support as cs;
use cs::{DecisionKind, Full, ObjRef, Outcome, Rec};
use gx_state::event::EmitStore;
use gx_state::zone::Cause;

/// A [`cs::W`] whose `Full` log is a replayable record.
type W = cs::W<Full, Rec>;

impl W {
    /// Puts `card` onto the battlefield for `owner` through a logged
    /// `ZoneMove` alone: no store write outside a row, so the game replays.
    fn put(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next_slot();
        let ev = cs::Event::zone_move(
            0,
            u32::from(slot),
            cs::pack_dest(cs::zone::battlefield(cs::n4::N), cs::Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        gx_state::event::emit::<Full, Rec, cs::St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &ev,
            &[],
        )
        .unwrap()
    }
}

/// CR 508.1a, 508.1h-508.1j, 734.1: an attack cost `{W}` paid with a dual
/// source in the 508.1i mana window. The declaration's mark opens before the
/// first attacker decision and closes when the cost is paid, and every
/// decision in between replays.
#[test]
fn a_combat_payment_mark_replays() {
    let mut w = W::logged(13);
    let a = w.active();
    let def = cs::next_seat(a);
    let boar = w.put(cs::TOLL_BOAR_W, a);
    let dual = w.put(cs::DUAL_WR, a);
    assert_eq!(
        w.g.slots[boar.slot as usize].controller(),
        a,
        "the row set it"
    );

    // The boar attacks only once it is not summoning-sick (CR 302.6), so
    // step to a declaration that lists its ATTACK code.
    let code = cs::attack_code(boar, u32::from(def));
    let o = w.step();
    let Outcome::Decision(d) = w.until(o, |w, d| {
        d.kind == DecisionKind::DeclareAttackers && w.codes(d).contains(&code)
    }) else {
        panic!("expected a declare-attackers decision listing the boar");
    };

    // The mark is open at the decision: replay holds it (MarkOpen).
    assert_eq!(w.g.regions().mb.open_marks(), 1, "508.1a: the mark is open");
    assert_eq!(w.count(cs::EventKind::MarkOpen), 1);
    assert_replays(&w);

    let Outcome::Decision(d) = pick(&mut w, &d, code) else {
        panic!("expected the 508.1i mana window");
    };
    assert_eq!(d.kind, DecisionKind::Choose);
    // The mark stays open through the window, and the answer's savepoint
    // lines are logged (SaveLine: open, then back to the mark's line).
    assert_eq!(w.g.regions().mb.open_marks(), 1);
    assert!(w.count(cs::EventKind::SaveLine) >= 2, "one guard answered");
    assert_eq!(w.count(cs::EventKind::SaveLine) % 2, 0);
    assert_replays(&w);

    let white = cs::code(
        cs::class::MANA,
        gx_core::control::activate::operand(dual.slot, 0),
    );
    // Activating the source for {W} lets the frame pay at the 508.1j payment
    // step without a further window: the locked cost is paid and the mark
    // closes.
    let Outcome::Decision(_) = pick(&mut w, &d, white) else {
        panic!("expected the game after the payment");
    };
    assert_eq!(w.g.regions().mb.open_marks(), 0, "508.1j: the mark closed");
    assert_eq!(w.count(cs::EventKind::MarkClose), 1);
    assert_ne!(w.g.slots[boar.slot as usize].status & cs::status::TAPPED, 0);
    assert_ne!(w.g.slots[dual.slot as usize].status & cs::status::TAPPED, 0);
    assert_replays(&w);

    // The next step after the payment replays too, with no mark open.
    let _ = w.step();
    assert_eq!(w.g.regions().mb.open_marks(), 0, "no mark is left open");
    assert_replays(&w);
}

fn pick(w: &mut W, d: &cs::Decision, want: u32) -> Outcome {
    w.pick(d, want)
}

#[track_caller]
fn assert_replays(w: &W) {
    if let Err(e) = w.verify() {
        panic!(
            "the replay differs from the live store at {} rows: {e:?}",
            w.log.log.len()
        );
    }
}
