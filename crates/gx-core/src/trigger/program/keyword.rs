//! `gx-core::trigger::program::keyword`: subject matching for keyword-action
//! trigger events (`BecomesMonstrous`, `Connives`, `Explores`; CR 701.37a, 701.50b,
//! 701.50f, 701.44b, 701.44c).

use gx_prog::spell::On;
use gx_state::event::{EmitStore, Event, SEAT_NONE, designation};
use gx_state::store::d06_layers::ChEntry;
use gx_view::chars;
use gx_view::derive::View;

/// Whether the `Designate` row `ev` is the event of trigger row `t` of an ability controlled by `ctl`: a player's is
/// decided here, and `None` is a permanent's, whose subject is still to be tested.
pub(super) fn designated(t: &gx_prog::spell::Trigger<'_>, ev: &Event, ctl: u8) -> Option<bool> {
    // CR 726.1: a player's designation names no object.
    let of_a_player = ev.seat() != SEAT_NONE;
    let theirs = || super::seat_ok(t.seat, ev.seat(), ctl);
    match t.on {
        On::CompletesDungeon => Some(dungeon_done(ev) && theirs()),
        On::Designated(id) if ev.c() & 0xff != u32::from(id) => Some(false),
        On::Designated(_) => of_a_player.then(theirs),
        on => (!monstrous_ok(on, ev)).then_some(false),
    }
}

/// Whether a `Designate` row is a permanent becoming monstrous (CR 701.37a).
fn monstrous_ok(on: On, ev: &Event) -> bool {
    on == On::BecomesMonstrous
        && ev.seat() == SEAT_NONE
        && (ev.c() & 0xff) as u8 == designation::MONSTROUS
        && !gx_state::mutant::on("becomes-monstrous-dropped")
}

/// Whether a `Designate` row counts a dungeon its seat completed (CR 309.7, 701.49c, 704.5t).
fn dungeon_done(ev: &Event) -> bool {
    ev.seat() != SEAT_NONE && ev.c() & 0xff == u32::from(gx_state::facts::id::DUNGEONS_DONE)
}

/// Whether the `Act` row `ev`, one that names no object (its player `seat`), is the event of
/// trigger row `t`: its cause, the seat relation to `ctl`, and an expend
/// trigger's threshold.
pub(super) fn seat_act_ok(t: &gx_prog::spell::Trigger<'_>, ev: &Event, seat: u8, ctl: u8) -> bool {
    // CR 115.1: who is targeted, not who targets (an engine point swaps them).
    let seat = if t.on == On::PlayerBecomesTarget
        && !gx_state::mutant::on("player-target-asks-the-caster")
    {
        u8::try_from(ev.c()).unwrap_or(SEAT_NONE)
    } else {
        seat
    };
    seat_act_cause(t.on).is_some_and(|want| {
        ev.cause == want && super::seat_ok(t.seat, seat, ctl) && crosses(t.on, ev)
    })
}

/// The `act_kind` cause a seat-only `Act` trigger row waits for, if any.
fn seat_act_cause(on: On) -> Option<u8> {
    use gx_state::event::emit::act_kind;
    match on {
        // Engine point (CR 701.62b): wrong, no trigger hears that a player manifested dread.
        On::ManifestDread if gx_state::mutant::on("dread-unheard") => None,
        On::ManifestDread => Some(act_kind::MANIFEST_DREAD),
        On::RingTempts => Some(act_kind::RING_TEMPTS),
        On::CommitsCrime => Some(act_kind::CRIME),
        On::Expend(_) => Some(act_kind::EXPEND),
        On::Dilemma => Some(act_kind::DILEMMA),
        On::Scries => Some(act_kind::SCRIED),
        On::Surveils => Some(act_kind::SURVEILED),
        On::Amasses => Some(act_kind::AMASSED),
        On::Proliferates => Some(act_kind::PROLIFERATED),
        On::Acts(kind) => Some(kind),
        On::DamagePrevented => Some(act_kind::DAMAGE_PREVENTED),
        On::PlayerBecomesTarget => Some(act_kind::PLAYER_TARGETED),
        _ => None,
    }
}

/// Whether an `Act` row passes the threshold of an expend trigger (CR 700.14):
/// the total before it was below `n` and the total after reaches it, so one
/// payment may cross several thresholds. Any other trigger passes.
pub(super) fn crosses(on: On, ev: &Event) -> bool {
    let On::Expend(n) = on else { return true };
    let n = u32::from(n);
    // Engine point: a threshold already passed is heard again.
    let before = if gx_state::mutant::on("expend-repeats") {
        0
    } else {
        ev.b
    };
    before < n && n <= ev.c()
}

/// Characteristics of a trigger's subject: live `chars`, or held LKI when a
/// permanent left the battlefield before conniving (CR 701.50b).
pub(super) fn subject_chars<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    on: On,
    si: Option<usize>,
    (obj, ev): (u32, &Event),
) -> Option<ChEntry> {
    if let Some(ch) = si.and_then(|si| chars::get(v, si)) {
        return Some(ch);
    }
    // CR 701.44c: likewise a permanent that left before it explored.
    if matches!(on, On::Connives | On::Explores)
        && !gx_state::mutant::on("connive-trigger-needs-live-permanent")
    {
        return crate::act::lki::held_lki(g, None, obj);
    }
    // CR 113.7a: the source of an activated ability, sacrificed as its cost.
    if matches!(on, On::Activated(_)) {
        return crate::trigger::activated::left_source(g, ev);
    }
    None
}
