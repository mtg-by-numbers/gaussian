//! Pure game-state [`Cond`] evaluation over `&View` (`gx-core::replace::program_filter`; CR 614.1, 615.1, 611.3a).

use super::{
    blessed_row, compare, distinct, life, max_speed_holds, monarch_row, obj_matches, opponents,
    renowned_row, some_player, tally,
};
use gx_prog::filter::FilterCx;
use gx_prog::spell::{Cond, cond};
use gx_state::event::{EmitStore, Event};
use gx_view::derive::{Program, Source, View};

pub(crate) fn holds_view<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    ctl: u8,
    source: u32,
) -> bool {
    holds_view_for(g, v, prog, c, ctl, source, None)
}

/// Whether what causes `ev` now is what the [`cond::CAUSED`] row `c` names, for `ctl` and the object
/// `source` (CR 614.17).
pub(crate) fn caused_view<G: EmitStore + ?Sized>(
    (g, v, prog): (&mut G, &View<'_>, &dyn Program),
    c: &Cond,
    (ctl, source): (u8, u32),
    ev: &Event,
) -> bool {
    let cx = context(g, c, ctl, source);
    super::caused::holds((g, v, prog), c, (&cx, ctl), ev)
}

/// The number that `c` compares, for `you` and the object `source`: how many different values the
/// objects its filter names have (CR 402.2, 613.11). Any other condition compares none a rule asks for.
pub(crate) fn number_view<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    (you, source): (u8, u32),
) -> i32 {
    let cx = context(g, c, you, source);
    distinct::property(c.kind).map_or(0, |p| {
        distinct::number(g, (v, prog), &c.filter, &cx, p) as i32
    })
}

/// How the filter of `c` reads the game: `ctl` is "you" and `source` the object with the condition.
#[inline]
fn context<G: EmitStore + ?Sized>(g: &mut G, c: &Cond, ctl: u8, source: u32) -> FilterCx {
    let att = c.filter.reads_attached() || c.kind == cond::ATTACHED;
    let attached = if att {
        super::super::attached_of(g.regions().slots, source)
    } else {
        0
    };
    let mut cx = FilterCx {
        controller: ctl,
        source,
        attached,
        protector: crate::chosen::protector_cx(g, &c.filter, source),
        mark: crate::target::mark_of(g, &c.filter, source),
        origin: crate::filter_cx::asked_by(g, &c.filter, (0, source)),
        ..FilterCx::default()
    };
    if c.filter.reads_chosen() {
        crate::chosen::fill_cx(g, &mut cx);
    }
    // CR 506.2, 508.5: whom the source attacks, or whose planeswalker or battle.
    if c.filter.reads_defending() {
        cx.defending = crate::control::combat::defended::defending_of_source(g, source);
    }
    cx
}

pub(crate) fn holds_view_for<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    ctl: u8,
    source: u32,
    actor: Option<u8>,
) -> bool {
    let cx = context(g, c, ctl, source);
    let attached = cx.attached;
    debug_assert!(
        cond::OUTSIDE_TRIGGER.contains(&c.kind),
        "condition kind {} outside a trigger",
        c.kind
    );
    match c.kind {
        cond::NONE => true,
        cond::COUNT => compare(tally(g, v, prog, &c.filter, &cx, None), c.cmp, c.value),
        cond::SOURCE => obj_matches((g, v, prog), (source, &c.filter, &cx), true),
        cond::ATTACHED => {
            attached != 0 && obj_matches((g, v, prog), (attached, &c.filter, &cx), false)
        }
        cond::SUM_POWER_AT_LEAST => compare(
            tally(g, v, prog, &c.filter, &cx, Some(false)),
            c.cmp,
            c.value,
        ),
        cond::LIFE => life(g, v, c, ctl, None),
        cond::LOWEST_LIFE => some_player::lowest_life(g, c),
        cond::OPPONENTS => compare(opponents(g, ctl), c.cmp, c.value),
        cond::MONARCH => monarch_row(g, c, ctl),
        // CR 607.2m: "as long as" of one of two words, for a rule of its controller.
        cond::CHOSEN_WORD => super::chosen_word(g, source, c.value),
        cond::CITYS_BLESSING => blessed_row(g, ctl),
        cond::RENOWNED => renowned_row(g, source, c),
        cond::DURING_COMBAT => super::during_combat(g),
        cond::STEP => super::step_row(g, c, ctl),
        cond::FIRST_TURNS => super::first_turns(g, c, ctl),
        cond::PARTY_SIZE => super::own_total(g, v, prog, c, ctl),
        cond::DISTINCT_COLOURS | cond::DISTINCT_POWERS | cond::DISTINCT_TYPES => {
            distinct::holds(g, v, prog, c, &cx)
        }
        cond::ACTIVE => {
            let seat = if c.value & 2 != 0 { actor } else { Some(ctl) };
            seat.is_some_and(|s| (g.regions().turn_plan.active == s) == (c.value & 1 != 0))
        }
        cond::TURN_HISTORY => c.tally_id().is_some_and(|id| {
            gx_prog::spell::tally::assert_read(prog.tally_reads(), id);
            some_player::turn_history(g, prog, c, (ctl, source), actor, id)
        }),
        // CR 508.1, 611.3a: "as long as you attacked this turn", or didn't (value 0).
        cond::ATTACKED_THIS_TURN => super::attacked_this_turn(g, ctl) == (c.value != 0),
        cond::MAX_SPEED => max_speed_holds(g, v, c, ctl, None),
        cond::OPP_MORE_LIFE
        | cond::OPP_MORE_COUNT
        | cond::HIGHEST_OF
        | cond::OPP_COUNT
        | cond::DEFENDER_MOST_LIFE
        | cond::DEFENDER_COUNT
        | cond::DEFENDER_COUNTERS => compare::holds(g, v, prog, c, &cx, (ctl, None)),
        // A kind of `cond::OUTSIDE_TRIGGER` without an arm would read as "the
        // condition is not met".
        _ => {
            debug_assert!(false, "no arm for condition kind {}", c.kind);
            false
        }
    }
}
