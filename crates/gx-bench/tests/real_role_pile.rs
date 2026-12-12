//! Two Role tokens of one player on one creature, on real cards (CR 704.5z, 111.10j, 303.4):
//! the older goes to the graveyard in the next state-based pass, the newest stays. `RealBook`
//! named no Role subtype, so the check returned at once and both stayed. Skips, saying so,
//! when the card-data release is absent.
//!
//! The creature (`CREATURE`, Oracle id below) makes a Role token attached to a creature when it
//! enters; the instant (`INSTANT`) makes one on a target creature. Cast the creature, leave its
//! enter trigger waiting, cast the instant on the creature in response, let both resolve.

gx_alloc::install!();

#[path = "pinned_cards/mod.rs"]
mod pinned;
#[allow(dead_code)]
#[path = "real_attached/world.rs"]
mod world;

use gx_bench::real::RealBook;
use gx_core::control::DecisionKind;
use gx_core::legal::class;
use gx_state::zone;
use gx_view::ce::part::Program;

use world::{World, decision, source};

/// Enters and makes a Role token (CR 111.10j) from its enter trigger.
const CREATURE: &str = "17916cf9-1e6c-41bd-96ce-2b050d828838";
/// An instant that makes a Role token on a target creature.
const INSTANT: &str = "646a2371-54c0-4492-ac2f-20f109d6108c";

fn book() -> Option<(RealBook, u16)> {
    let rel = pinned::release("real_role_pile")?;
    let cards = pinned::lower_with_basics(&rel, &[CREATURE, INSTANT]);
    Some((RealBook::of(&cards.iter().collect::<Vec<_>>()).expect("the cards compile"), 3))
}

#[test]
fn a_real_program_whose_cards_make_roles_names_the_subtype() {
    let Some((b, _)) = book() else { return };
    assert_ne!(b.role_subtype(), 0, "a token an effect makes names Role");
}

/// The Role tokens attached to `host` on the battlefield.
fn roles(w: &World, host: u32) -> Vec<u16> {
    (0..w.g.slots.len() as u16)
        .filter(|&s| {
            let o = &w.g.slots[usize::from(s)];
            o.zone == zone::battlefield(4) && o.attached == host
        })
        .collect()
}

/// Casts the creature and passes until its enter trigger waits on the stack, then casts the
/// instant on the creature and lets both resolve. Returns the world and the creature's ref.
fn play(foe: bool) -> Option<(World, gx_state::store::ObjRef)> {
    let (b, land) = book()?;
    let mut w = World::new(b, land);
    let (d, l) = w.until(class::CAST, |w| {
        w.lands();
        w.put(0, 1, zone::hand(0));
        w.put(0, 2, zone::hand(0));
        w.put(1, 2, zone::hand(1));
    });
    assert_eq!(d.seat, 0);
    let at = w.action(&l, class::CAST, 1).expect("the creature is castable");
    let creature = w.obj(source(l[usize::from(at)]));
    let mut o = w.apply(&d, at);
    // The spell resolves after every seat passes; its enter trigger then waits.
    for _ in 0..4 {
        o = w.apply(&decision(o), 0);
    }
    let d = decision(o);
    assert_eq!(d.seat, 0);
    assert_eq!(w.zone_of(creature), zone::battlefield(4), "the creature entered");
    assert_eq!(w.g.zones[zone::stack(4) as usize].len, 1, "its enter trigger waits");
    // The foe, when asked, casts the instant when its seat gets priority.
    let d = if foe { decision(w.apply(&d, 0)) } else { d };
    assert_eq!(d.seat, u8::from(foe));
    let l = w.list(&d);
    let at = w.action(&l, class::CAST, 2).expect("the instant is castable in response");
    let t = decision(w.apply(&d, at));
    assert_eq!(t.kind, DecisionKind::Choose);
    w.target(&t, creature.slot);
    Some((w, creature))
}

/// CR 704.5z, 111.10j: the newest Role of the player stays, the older one is gone.
#[test]
fn the_older_of_two_roles_of_one_player_on_one_creature_is_put_away() {
    let Some((w, creature)) = play(false) else { return };
    let on = roles(&w, w.obj(creature.slot).to_u32());
    assert_eq!(on.len(), 1, "one Role is left on the creature, not {on:?}");
}

/// CR 704.5z: only a player's own Roles count against each other; two players' Roles on one
/// creature both stay.
#[test]
fn roles_of_two_players_on_one_creature_both_stay() {
    let Some((w, creature)) = play(true) else { return };
    let on = roles(&w, w.obj(creature.slot).to_u32());
    assert_eq!(on.len(), 2, "each player's Role stays: {on:?}");
}
