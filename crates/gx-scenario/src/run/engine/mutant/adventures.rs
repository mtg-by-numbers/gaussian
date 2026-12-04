//! `gx-scenario::run::engine::mutant::adventures`: the wrong engines of the
//! Adventure rules the engine builds (CR 716.3, 716.3d, 903.8). Each is a
//! fixture around an action, never a game: `decide` answers a verb itself
//! (so the play or cast the real engine lists is never made), `after` moves a
//! card the real engine put somewhere else.

use super::hooks::Hooks;
use crate::dsl::{Action, Arg, Verb};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::Event;
use gx_state::event::emit::cast_as;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos};

group! {
    Adventures;
    /// The land listing drops a card on an adventure, so a land on an
    /// adventure in exile is never played (CR 716.3d).
    AdventureLandNotPlayable,
    /// A spell cast as an Adventure goes to exile whenever it leaves the
    /// stack, resolved or not (CR 716.3d, 701.6a, 608.2b).
    AdventureExiledUnresolved,
    /// The command zone offers only face 0 of an Adventurer, so a commander
    /// cannot be cast as its Adventure from there (CR 903.8, 716.3).
    CommandZoneNoInset,
}

/// This group declares no rule-wide row: each wrong engine breaks one case
/// of a rule other scenarios cite for cases it leaves alone.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AdventureLandNotPlayable,
        &["716.3d", "305.2"],
        &["a-land-on-an-adventure-is-played-from-exile"],
    ),
    (
        M::AdventureExiledUnresolved,
        &["716.3d", "701.6a", "608.2b"],
        &[
            "a-countered-adventure-goes-to-its-owners-graveyard",
            "an-adventure-with-an-illegal-target-goes-to-its-owners-graveyard",
        ],
    ),
    (
        M::CommandZoneNoInset,
        &["716.3", "903.8"],
        &["an-adventurer-commander-is-cast-as-its-adventure-from-the-command-zone"],
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines: the
/// `after` hook reads the slots as they were before the action.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

impl Hooks for M {
    fn decide<G: Layout>(self, g: &mut Game<G>, a: &Action) -> Option<u32> {
        let (zone_of, face) = match (self, a.verb, a.args.as_slice()) {
            (M::AdventureLandNotPlayable, Verb::Play, [Arg::Handle(h), ..]) => {
                (zone::exile(g.n()), h)
            }
            (M::CommandZoneNoInset, Verb::Cast, [Arg::Handle(h), Arg::Word(w), Arg::Int(1), ..])
                if w == "face" =>
            {
                (zone::command(g.n()), h)
            }
            _ => return None,
        };
        let si = g.slot_of(face).ok()?;
        (g.g.regions().slots.get(si as usize)?.zone == zone_of).then_some(0)
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self != M::AdventureExiledUnresolved {
            return Ok(());
        }
        let n = g.n();
        let mut moved = Vec::new();
        {
            let r = g.g.regions();
            for (i, was) in b.slots.iter().enumerate().take(r.slots.len()) {
                let now = r.slots[i];
                let grave = (0..n).any(|s| now.zone == zone::graveyard(s));
                if was.zone == zone::stack(n) && was.cast_as == cast_as::INSET && grave {
                    let o = ObjRef {
                        slot: i as u16,
                        incarnation: now.incarnation,
                    };
                    moved.push((i, o, was.controller()));
                }
            }
        }
        for (i, o, seat) in moved {
            let to = zone::pack_dest(zone::exile(n), Pos::Top);
            g.emit(Event::zone_move(0, o.to_u32(), to, Cause::Effect))?;
            g.write_slot(i, |s| {
                s.cast_as = cast_as::ON_ADVENTURE;
                s.set_controller(seat);
            });
        }
        Ok(())
    }
}
