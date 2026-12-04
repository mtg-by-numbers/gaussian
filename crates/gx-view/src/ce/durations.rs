//! Continuous-effect duration watch (06 "Durations", CR 400.7, 611.2a, 611.2b, 511.3, 514.2).

use gx_state::store::d06_layers::CeRecord;

use crate::derive::{self, Facts, Source, View};

use super::{ce_scope, dur};

/// A point in the turn where durations end (CR 611.2b, 514.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Point {
    /// The cleanup step: "until end of turn" ends (514.2).
    Cleanup,
    /// Step `code` begins: "until <step>" with that code ends.
    StepBegins(u32),
    /// Seat `seat`'s turn begins: "until your next turn" of that seat ends.
    TurnBegins(u8),
    /// Any check: "for as long as" conditions that no longer hold end.
    Check,
    /// The combat phase ends: "until end of combat" ends (511.3).
    EndOfCombat,
}

/// What [`watch`] found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Watch {
    /// Indices written into `out`.
    pub written: usize,
    /// Records whose duration ends now. When it exceeds `written`, the
    /// caller ends the written ones and calls again for the rest (F11).
    pub total: usize,
}

fn ends_at(f: &Facts<'_>, v: &View<'_>, rec: &CeRecord, at: Point) -> bool {
    let on_bf = |r: u32| {
        f.resolve(r).filter(|&s| {
            f.slots
                .get(s)
                .is_some_and(|x| x.zone == gx_state::zone::battlefield(f.n))
        })
    };
    match (rec.dur_kind, at) {
        (dur::END_OF_TURN, Point::Cleanup) | (dur::END_OF_COMBAT, Point::EndOfCombat) => true,
        (dur::UNTIL_STEP, Point::StepBegins(code)) => rec.until == code,
        (dur::UNTIL_YOUR_NEXT_TURN, Point::TurnBegins(s)) => rec.controller() == s,
        (dur::WHILE_ON_BATTLEFIELD, _) => on_bf(rec.until).is_none(),
        // The controller is layer 2's, from `chars` (D12, 611.2b).
        (dur::WHILE_CONTROLLED, _) => !on_bf(rec.until)
            .and_then(|s| crate::chars::get(v, s))
            .is_some_and(|e| e.controller() == rec.controller()),
        // CR 400.7, 611.2a: an indefinite record scoped to a single object ends
        // once that object leaves its zone (new incarnation; phasing keeps it,
        // CR 702.26d). Unscoped (`NONE`) and locked-set (`SET..`) records stay
        // indefinite (CR 611.2c).
        (dur::INDEFINITE, _) => {
            rec.scope != ce_scope::NONE
                && ce_scope::set(rec.scope).is_none()
                && f.resolve(rec.scope).is_none()
        }
        _ => false,
    }
}

/// Whether some live record's duration reads the `chars` view: only
/// [`dur::WHILE_CONTROLLED`] does (the layer-2 controller, CR 611.2b, D12).
/// Every other kind reads the record and the store alone, so a caller of
/// [`watch`] pulls `chars` first only when this holds; otherwise the view it
/// passes may be stale and [`watch`] never reads it (#392). One pass over
/// the record table; nothing allocates.
pub fn reads_chars<G: Source + ?Sized>(g: &G) -> bool {
    let f = g.facts();
    f.ce.iter()
        .enumerate()
        .any(|(k, rec)| rec.dur_kind == dur::WHILE_CONTROLLED && !derive::has(f.ce_free, k))
}

/// The seats that control a live "until your next turn" record (CR 611.2b), as
/// of the last `ce` build.
pub fn next_turn_seats(v: &View<'_>) -> u8 {
    (super::special(v.ce_orders) >> super::head::special::NEXT_TURN_SHIFT) as u8
}

/// Whether a record was written since `ce` last built ([`derive::CE_RECORDS`]
/// against [`derive::CE_SEEN`]): the header's record facts may be stale.
pub fn records_unseen(v: &View<'_>) -> bool {
    v.view_generation(derive::CE_RECORDS) != v.view_generation(derive::CE_SEEN)
}

/// The duration watch (06 "Durations"; D4 puts the call in `act`'s observe
/// step and in the turn and step frames): writes into `out` the indices of
/// the records whose duration ends at `at`, in record order, and says how
/// many end (F11: never silent when `out` is short). `v` is a current
/// `derived` (pull `chars` first when [`reads_chars`] holds): "for as long
/// as you control" reads the layer-2 controller (D12), and no other kind
/// reads `v`. The caller emits one `CeEnd` for each, as one
/// event batch. Every duration of CR 611.2 ends here; [`dur::INDEFINITE`]
/// ends only when its object no longer exists (CR 400.7).
pub fn watch<G: Source + ?Sized>(g: &G, v: &View<'_>, at: Point, out: &mut [u16]) -> Watch {
    let f = g.facts();
    let mut w = Watch {
        written: 0,
        total: 0,
    };
    for (k, rec) in f.ce.iter().enumerate() {
        if derive::has(f.ce_free, k) || !ends_at(&f, v, rec, at) {
            continue;
        }
        if let Some(o) = out.get_mut(w.total) {
            *o = k as u16;
            w.written += 1;
        }
        w.total += 1;
    }
    w
}
