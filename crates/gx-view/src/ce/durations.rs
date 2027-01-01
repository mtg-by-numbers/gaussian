//! Continuous-effect duration watch (06 "Durations", CR 400.7, 611.2a, 611.2b, 511.3, 514.2,
//! 702.26d, 702.26f).

use gx_state::store::d06_layers::CeRecord;

use crate::derive::{self, Facts, Source, View};

use super::{ce_scope, dur};

/// A point in the turn where durations end (CR 611.2b, 514.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Point {
    /// The cleanup step of the turn with this number: "until end of turn" ends (514.2).
    Cleanup(u32),
    /// Step `code` begins: "until <step>" with that code ends.
    StepBegins(u32),
    /// Seat `seat`'s turn begins: "until your next turn" of that seat ends.
    TurnBegins(u8),
    /// Any batch: "for as long as" conditions that no longer hold end, and nothing else.
    Lapse,
    /// Any check: what [`Point::Lapse`] ends, and what lost the one object it affects.
    Check,
    /// The combat phase of this name (`dur::combat_phase`) ends: "until end of combat" ends (511.3).
    EndOfCombat(u32),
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

/// `outlasts` says whether a record is no "for as long as" effect though it is stored as one: a
/// designation, which goes on while its permanent is phased out (CR 702.26d).
fn ends_at(
    f: &Facts<'_>,
    v: &View<'_>,
    rec: &CeRecord,
    at: Point,
    outlasts: &dyn Fn(&CeRecord) -> bool,
) -> bool {
    let on_bf = |r: u32| {
        f.resolve(r).filter(|&s| {
            f.slots
                .get(s)
                .is_some_and(|x| x.zone == gx_state::zone::battlefield(f.n))
        })
    };
    // CR 702.26f, 611.2b: a "for as long as" duration no longer sees the object it tracks
    // once that is phased out. Engine point: wrong, it goes on.
    let seen = |r: u32| {
        on_bf(r).filter(|&s| {
            f.slots
                .get(s)
                .is_some_and(|x| x.status & gx_state::zone::status::PHASED_OUT == 0)
                || gx_state::mutant::on("while-source-sees-phased-out")
                || outlasts(rec)
        })
    };
    // The controller is layer 2's, from `chars` (D12, 611.2b).
    let controlled = |r: u32| {
        (seen(r).and_then(|s| crate::chars::get(v, s)))
            .is_some_and(|e| e.controller() == rec.controller())
    };
    // CR 611.2b: the source stays tapped on the battlefield. Engine point: wrong, it may untap or leave.
    let tapped = |r: u32| {
        gx_state::mutant::on("while-tapped-never-ends")
            || (seen(r).and_then(|s| f.slots.get(s)))
                .is_some_and(|x| x.status & gx_state::zone::status::TAPPED != 0)
    };
    if at == Point::Lapse && !dur::is_while(rec.dur_kind) {
        return false;
    }
    match (rec.dur_kind, at) {
        (dur::END_OF_TURN, Point::Cleanup(_)) | (dur::END_OF_COMBAT, Point::EndOfCombat(_)) => true,
        // CR 514.2: the turn is over, and with it the added phase.
        (dur::DURING_ADDED_COMBAT, Point::Cleanup(_)) => true,
        (dur::END_OF_COMBAT_OF, _) => combat_of_ends(f, rec, at),
        (dur::UNTIL_STEP, Point::StepBegins(code)) => rec.until == code && !never_ends(),
        // Engine points (`gx_scenario` wrong engines; constant false in a release build).
        (dur::UNTIL_YOUR_NEXT_TURN, Point::Cleanup(_))
            if gx_state::mutant::on("until-next-turn-ends-at-cleanup") =>
        {
            true
        }
        // Engine point (CR 611.2a): an effect with no stated duration ends at cleanup.
        (dur::INDEFINITE, Point::Cleanup(_))
            if gx_state::mutant::on("indefinite-effect-ends-at-cleanup") =>
        {
            true
        }
        // Engine point (CR 701.15a): wrong, an effect until its controller's next turn, such as a goad, never ends.
        (dur::UNTIL_YOUR_NEXT_TURN, Point::TurnBegins(s)) => {
            rec.controller() == s && !gx_state::mutant::on("next-turn-effect-never-ends")
        }
        (dur::END_OF_YOUR_NEXT_TURN, _) => next_turn_ends(f, rec, at),
        (dur::DURING_NEXT_TURN_OF, Point::TurnBegins(s)) => sleeper_ends(f, rec, s),
        (dur::WHILE_PHASED_IN, _) => seen(rec.until).is_none(),
        // CR 702.99c, 400.7: the card left exile, or the object it is encoded on is gone.
        (dur::WHILE_IN_EXILE, _) => {
            f.resolve(rec.scope).is_none()
                || f.resolve(rec.until).is_none() && !gx_state::mutant::on("encoded-card-may-leave")
        }
        // Engine point (CR 611.2a): wrong, the card leaving exile another way than by a cast ends it.
        (dur::UNTIL_CAST, _) if gx_state::mutant::on("until-cast-ends-as-the-card-leaves") => {
            f.resolve(rec.until).is_none()
        }
        // CR 702.26d: it has not left while it is phased out. Engine point: wrong, it ends.
        (dur::WHILE_ON_BATTLEFIELD, _) => {
            on_bf(rec.until).is_none()
                || gx_state::mutant::on("phasing-ends-what-stays") && seen(rec.until).is_none()
        }
        (dur::WHILE_CONTROLLED, _) => !controlled(rec.until),
        (dur::WHILE_TAPPED, _) => !tapped(rec.until),
        // CR 611.2b, 400.7: for as long as the one scoped object remains tapped on the battlefield.
        (dur::WHILE_AFFECTED_TAPPED, _) => affected_tapped_ends(tapped(rec.scope)),
        // Engine point (CR 611.2b): wrong, it stays while the source is tapped, whoever controls that.
        (dur::WHILE_CONTROLLED_AND_TAPPED, _) => {
            !tapped(rec.until)
                || !controlled(rec.until) && !gx_state::mutant::on("while-tapped-for-any-player")
        }
        // CR 611.2b, 122.1: for as long as the one scoped object, still on the
        // battlefield, has a counter of kind `until`.
        (dur::WHILE_COUNTER, _) => while_counter_ends(f, seen(rec.scope), rec.until as u8),
        // CR 400.7, 611.2a: an indefinite record scoped to a single object ends
        // once that object leaves its zone (new incarnation; phasing keeps it,
        // CR 702.26d). Unscoped (`NONE`) and locked-set (`SET..`) records stay
        // indefinite (CR 611.2c).
        (dur::INDEFINITE | dur::UNTIL_CAST | dur::UNTIL_PAID, _) => {
            rec.scope != ce_scope::NONE
                && ce_scope::set(rec.scope).is_none()
                && f.resolve(rec.scope).is_none()
        }
        _ => false,
    }
}

fn affected_tapped_ends(is_tapped: bool) -> bool {
    !is_tapped && !gx_state::mutant::on("while-affected-tapped-never-ends")
}

fn while_counter_ends(f: &Facts<'_>, slot: Option<usize>, kind: u8) -> bool {
    !gx_state::mutant::on("while-counter-never-ends")
        && !slot.is_some_and(|s| {
            f.slots
                .get(s)
                .is_some_and(|x| crate::sba_cand::counters_of(f, x, kind) > 0)
        })
}

/// Engine point (CR 611.2a): wrong, an effect goes on for good. Constant false in a release build.
#[must_use]
pub fn never_ends() -> bool {
    gx_state::mutant::on("until-cast-never-ends")
}

/// Whether [`dur::DURING_NEXT_TURN_OF`] of `rec` ends as a turn of `seat` would have begun: that player left (CR
/// 800.4m). A turn that begins wakes it ([`wakes`]). One for the turn of its object's controller ends as that object
/// is no more (CR 400.7).
fn sleeper_ends(f: &Facts<'_>, rec: &CeRecord, seat: u8) -> bool {
    if rec.until == dur::OF_ITS_CONTROLLER {
        return its_controller(f, rec).is_none();
    }
    rec.until == u32::from(seat) && f.left >> (seat & 7) & 1 != 0
}

/// Whether [`dur::END_OF_YOUR_NEXT_TURN`] of `rec` ends at `at`: in the cleanup of that turn (CR 514.2,
/// 611.2a), or as it would have begun for a player who left (CR 800.4m).
fn next_turn_ends(f: &Facts<'_>, rec: &CeRecord, at: Point) -> bool {
    // Engine point: wrong, it goes on for good.
    if never_ends() {
        return false;
    }
    match at {
        // CR 800.4j: the turn a player leaves in goes on, so it ends that player's effect too. Engine point:
        // wrong, that effect waits for one more turn of theirs.
        Point::Cleanup(_)
            if f.left >> (rec.controller() & 7) & 1 != 0
                && gx_state::mutant::on("next-turn-end-needs-its-player") =>
        {
            false
        }
        // Engine point: wrong, the turn it was made in counts.
        Point::Cleanup(turn) => {
            let now = rec.until == turn && !gx_state::mutant::on("next-turn-end-is-this-turns");
            dur::is_your_next_turn(rec.controller(), f.active, now)
        }
        // Engine points: wrong, the turn never would have begun, or a turn that is taken ends it
        // as it begins.
        Point::TurnBegins(s) if rec.controller() == s => {
            if f.left >> (s & 7) & 1 != 0 {
                !gx_state::mutant::on("next-turn-end-outlasts-a-leaver")
            } else {
                gx_state::mutant::on("next-turn-end-is-its-beginning")
            }
        }
        _ => false,
    }
}

/// Engine point (CR 109.4): wrong, whose next combat phase it is was settled as the effect was made. Never so in play.
#[inline(always)]
pub fn combat_settled() -> bool {
    gx_state::mutant::on("next-combat-stays-with-its-first-player")
}

/// Whether the combat phase named `phase` is the one an [`dur::END_OF_COMBAT_OF`] record of `until` waits for,
/// `ctl` being who controls its object now: that player's, but not the one it was made in (CR 611.2a, 109.4).
pub fn is_that_combat(until: u32, phase: u32, ctl: u8) -> bool {
    let ctl = match combat_settled() {
        true => dur::combat_seat(until),
        false => ctl,
    };
    // Engine points: wrong, anyone's phase counts, or the one it was made in.
    let its = dur::combat_seat(phase) == ctl;
    (its || gx_state::mutant::on("next-combat-is-anyones"))
        && (until != phase || gx_state::mutant::on("next-combat-is-this-one"))
}

/// Who controls the one object of `rec` (CR 109.4), `None` once it is no more (CR 400.7).
fn its_controller(f: &Facts<'_>, rec: &CeRecord) -> Option<u8> {
    let s = f.resolve(rec.scope)?;
    f.slots.get(s).map(|x| x.controller())
}

/// Whether [`dur::END_OF_COMBAT_OF`] of `rec` ends at `at`: with a combat phase of its object's controller, but
/// for the one it was made in (CR 611.2a, 511.3), or as its object is no more (CR 400.7).
fn combat_of_ends(f: &Facts<'_>, rec: &CeRecord, at: Point) -> bool {
    if never_ends() {
        return false;
    }
    let ctl = its_controller(f, rec);
    match at {
        Point::EndOfCombat(phase) => ctl.is_none_or(|c| is_that_combat(rec.until, phase, c)),
        Point::TurnBegins(_) => ctl.is_none(),
        // Engine point: wrong, the turn's end ends it.
        Point::Cleanup(_) => gx_state::mutant::on("next-combat-is-this-turn"),
        _ => false,
    }
}

/// Whether some live record's duration reads the `chars` view: only
/// those of [`dur::needs_control`] do (the layer-2 controller, CR 611.2b, D12).
/// Every other kind reads the record and the store alone, so a caller of
/// [`watch`] pulls `chars` first only when this holds; otherwise the view it
/// passes may be stale and [`watch`] never reads it (#392). One pass over
/// the record table; nothing allocates.
pub fn reads_chars<G: Source + ?Sized>(g: &G) -> bool {
    let f = g.facts();
    used(f.ce, f.ce_free).any(|(_, rec)| dur::needs_control(rec.dur_kind))
}

/// Whether a "for as long as" duration is live ([`dur::is_while`]), and then whether one of them reads
/// `chars` ([`reads_chars`]): one pass over the live records.
pub fn lapse_reads<G: Source + ?Sized>(g: &G) -> Option<bool> {
    let f = g.facts();
    used(f.ce, f.ce_free)
        .filter(|(_, rec)| dur::is_while(rec.dur_kind))
        .map(|(_, rec)| dur::needs_control(rec.dur_kind))
        .reduce(|a, b| a | b)
}

/// The used records of `ce` in record order, with their indices: those whose
/// bit in the free mask `free` is clear (`derive::has` false; a word past
/// the mask counts as used, as `has` reads it). One step per used record and
/// one per mask word, not one test per row: at the step ends most of the
/// S/4 rows are free.
fn used<'a>(
    ce: &'a [CeRecord],
    free: &'a [u32],
) -> impl Iterator<Item = (usize, &'a CeRecord)> + 'a {
    let words = ce.len().div_ceil(32);
    (0..words).flat_map(move |w| {
        let base = 32 * w;
        let rows = ce.len().saturating_sub(base).min(32);
        let valid = if rows == 32 {
            u32::MAX
        } else {
            (1u32 << rows) - 1
        };
        let mut m = !free.get(w).copied().unwrap_or(0) & valid;
        core::iter::from_fn(move || {
            if m == 0 {
                return None;
            }
            let k = base + m.trailing_zeros() as usize;
            m &= m - 1;
            ce.get(k).map(|rec| (k, rec))
        })
    })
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
/// ends only when its object no longer exists (CR 400.7). `outlasts` is asked
/// only of a record whose tracked permanent is phased out: whether it goes on
/// all the same (a designation; CR 702.26d, 702.26f).
pub fn watch<G: Source + ?Sized>(
    g: &G,
    v: &View<'_>,
    at: Point,
    outlasts: &dyn Fn(&CeRecord) -> bool,
    out: &mut [u16],
) -> Watch {
    let f = g.facts();
    let mut w = Watch {
        written: 0,
        total: 0,
    };
    for (k, rec) in used(f.ce, f.ce_free) {
        if !ends_at(&f, v, rec, at, outlasts) {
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

/// The first record at or past `from` that waits for the turn of seat `seat`, which begins now (CR 611.2a,
/// 500.7), and what it is from here on: the same effect of the same time, until end of turn (CR 613.7b). One for the
/// turn of its object's controller waits for `seat` when that is who controls it now, phased out too (CR 702.26d):
/// the store's controller, which follows layer 2.
pub fn wakes<G: Source + ?Sized>(g: &G, seat: u8, from: usize) -> Option<(usize, CeRecord)> {
    let f = g.facts();
    // Engine point (CR 611.2a): wrong, the turn of any player is that turn.
    let its = |rec: &CeRecord| {
        let whose = match rec.until {
            dur::OF_ITS_CONTROLLER => its_controller(&f, rec).map_or(rec.until, u32::from),
            of => of,
        };
        whose == u32::from(seat) || gx_state::mutant::on("next-turn-effect-is-anyones")
    };
    let (k, rec) = used(f.ce, f.ce_free)
        .find(|&(k, rec)| k >= from && rec.dur_kind == dur::DURING_NEXT_TURN_OF && its(rec))?;
    // Engine point (CR 514.2): wrong, it goes on after that turn.
    let dur_kind = match never_ends() {
        true => dur::INDEFINITE,
        false => dur::END_OF_TURN,
    };
    let now = CeRecord {
        dur_kind,
        until: 0,
        ..*rec
    };
    Some((k, now))
}

/// The first record at or past `from` that waits for the added combat phase that begins as `waiting` of them wait
/// (CR 500.8, 611.2a), and what it is from here on: the same effect of the same time, until that phase ends.
pub fn wakes_in_combat<G: Source + ?Sized>(
    g: &G,
    waiting: u32,
    from: usize,
) -> Option<(usize, CeRecord)> {
    let f = g.facts();
    let (k, rec) = used(f.ce, f.ce_free).find(|&(k, rec)| {
        k >= from && rec.dur_kind == dur::DURING_ADDED_COMBAT && rec.until == waiting
    })?;
    let now = CeRecord {
        dur_kind: dur::END_OF_COMBAT,
        until: 0,
        ..*rec
    };
    Some((k, now))
}

/// The wrong reading that an effect waiting for one extra turn applies in any of them (CR 500.7).
pub fn wakes_on_any_extra() -> bool {
    gx_state::mutant::on("extra-turn-effect-wakes-on-any-extra")
}

/// The first record at or past `from` that waits for the extra turn with `tag` (CR 500.7, 611.2a),
/// and what it is from here on: the same effect of the same time, until end of that turn.
pub fn wakes_in_extra_turn<G: Source + ?Sized>(
    g: &G,
    tag: u32,
    from: usize,
) -> Option<(usize, CeRecord)> {
    let f = g.facts();
    let (k, rec) = used(f.ce, f.ce_free).find(|&(k, rec)| {
        k >= from
            && rec.dur_kind == dur::DURING_EXTRA_TURN
            && (rec.until == tag || wakes_on_any_extra())
    })?;
    let now = CeRecord {
        dur_kind: dur::END_OF_TURN,
        until: 0,
        ..*rec
    };
    Some((k, now))
}

/// Whether a live sleeping record waits for the extra turn with `tag` (CR 500.7).
pub fn has_extra_turn_tag(ce: &[CeRecord], free: &[u32], tag: u32) -> bool {
    used(ce, free).any(|(_, rec)| rec.dur_kind == dur::DURING_EXTRA_TURN && rec.until == tag)
}

/// The records that last until step `code`, which begins now (CR 500.4), in record order.
pub fn until_step<G: Source + ?Sized>(g: &G, code: u32) -> impl Iterator<Item = u16> + '_ {
    let f = g.facts();
    used(f.ce, f.ce_free)
        .filter(move |(_, rec)| {
            rec.dur_kind == dur::UNTIL_STEP && rec.until == code && !never_ends()
        })
        .map(|(k, _)| k as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `used` yields exactly the rows `derive::has` calls used, in order.
    #[test]
    fn used_matches_the_row_test() {
        let ce = [CeRecord::ZERO; 70];
        for free in [
            [0u32, 0, 0],
            [u32::MAX, u32::MAX, u32::MAX],
            [0x8000_0001, 0x0F0F_0F0F, 0x3F],
            [0x7FFF_FFFE, u32::MAX, 0],
        ] {
            for (rows, words) in [(70, 3), (64, 2), (70, 2), (5, 1)] {
                let (ce, free) = (
                    ce.get(..rows).unwrap_or(&[]),
                    free.get(..words).unwrap_or(&[]),
                );
                let want = (0..rows).filter(|&k| !derive::has(free, k));
                assert!(used(ce, free).map(|(k, _)| k).eq(want));
            }
        }
    }
}
