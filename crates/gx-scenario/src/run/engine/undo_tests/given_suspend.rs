//! Undo, redo, save and load over a card that was given suspend (`gx-core::trigger::suspend`; CR
//! 702.62a): the exile that marks it, its time counters, and the free cast or the land play when the last one is gone.

use super::*;
use gx_state::store::ObjRef;

/// A creature spell exiles itself with three time counters as it is cast, and gains suspend.
const GAME: &str = "scenario saved-while-a-card-given-suspend-waits
cites 702.62a
source cr-rule 702.62a
seats 4
format commander
def \"Stand-in Guard\" oracle 16a44586-ea1d-45f1-b9de-da1c11f729df

[setup]
card p1 hand \"Stand-in Guard\" as @guard
card p1 library \"Filler Card\" x 9
card p2 library \"Filler Card\" x 9
card p3 library \"Filler Card\" x 9
card p4 library \"Filler Card\" x 9
mana p1 {W}{U}
turn p1 main1
priority p1

[actions]
p1 cast @guard
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass-to p2 upkeep
p2 pass-to p1 upkeep
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass-to p2 upkeep
p2 pass-to p1 upkeep
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass-to p2 upkeep
p2 pass-to p1 upkeep
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose 1
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
zone @guard battlefield
has-keyword @guard haste
";

/// A creature with a land on its back is exiled with two time counters and gains suspend; it comes
/// back as that land.
const LAND: &str = "scenario saved-while-a-land-given-suspend-waits
cites 702.62a
source cr-rule 702.62a
seats 4
format commander
def \"Stand-in Stasis\" oracle fef9425d-82d5-470b-9cbc-8c03a001099e
def \"Stand-in Mammoth\" oracle 2ac1c95c-2a9d-40bc-9cad-9cadfa3f19f7

[setup]
card p1 hand \"Stand-in Stasis\" as @spell
card p1 battlefield \"Stand-in Mammoth\" as @mammoth
card p1 library \"Filler Card\" x 9
card p2 library \"Filler Card\" x 9
card p3 library \"Filler Card\" x 9
card p4 library \"Filler Card\" x 9
mana p1 {W}{W}{U}{U}{4}
turn p1 main1
priority p1

[actions]
p1 cast @spell target @mammoth
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass-to p2 upkeep
p2 pass-to p1 upkeep
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass-to p2 upkeep
p2 pass-to p1 upkeep
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p1 choose 1
p1 choose 1

[expect]
back-face-up @mammoth
lands-played p1 1
";

/// The marks "this card was given suspend" on objects that are there now, and those of them in exile.
fn marked(e: &mut CoreEngine) -> (usize, usize) {
    let r = four(e).g.regions();
    let link = gx_core::marks::link::GIVEN_SUSPEND;
    let on = r.links.iter().filter(|l| l.link == link && l.owner != 0);
    let of = |owner: u32| {
        let o = ObjRef::from_u32(owner);
        (r.slots.get(usize::from(o.slot))).filter(|s| s.incarnation == o.incarnation)
    };
    let live: Vec<_> = on.filter_map(|l| of(l.owner)).collect();
    let exile = gx_state::zone::exile(4);
    (live.len(), live.iter().filter(|s| s.zone == exile).count())
}

#[test]
fn a_given_suspend_is_undone_redone_and_saved_and_ends_as_the_card_leaves_exile() {
    plays(GAME);
}

#[test]
fn a_land_played_at_the_last_time_counter_is_undone_redone_and_saved() {
    plays(LAND);
}

/// Plays `text`: each action is undone, done again, and done again in the saved and loaded game.
fn plays(text: &str) {
    let sc = dsl::parse(text).expect("the scenario parses");
    let Some((mut e, acts, wants)) = game(&sc) else {
        let must = std::env::var_os("GX_ORACLE_REQUIRE").is_some();
        assert!(!must, "the card has to be on");
        return;
    };
    let mut seen = vec![marked(&mut e)];
    for (i, a) in acts.iter().enumerate() {
        let before = save(&mut e);
        let g = four(&mut e);
        let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
        e.apply(a).unwrap_or_else(|x| panic!("action {i}: {x:?}"));
        let (after, now) = (save(&mut e), marked(&mut e));
        let g = four(&mut e);
        rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
            .expect("rollback");
        assert_eq!(differences(&before, &save(&mut e)), "", "undo {i}");
        assert_eq!(Some(&marked(&mut e)), seen.last(), "the mark undone {i}");
        e.apply(a).expect("the same action again");
        assert_eq!(differences(&after, &save(&mut e)), "", "redo {i}");
        load(&mut e, &before);
        e.apply(a).expect("the same action in the loaded game");
        assert_eq!(differences(&after, &save(&mut e)), "", "loaded {i}");
        assert_eq!(marked(&mut e), now, "the mark in the loaded game {i}");
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    // Set by the exile, there while the card waits, gone with the card from exile (CR 400.7).
    assert_eq!(seen, [(0, 0), (1, 1), (0, 0)]);
    for w in wants {
        assert!(matches!(e.observe(w), Observed::Holds), "the end");
    }
}
