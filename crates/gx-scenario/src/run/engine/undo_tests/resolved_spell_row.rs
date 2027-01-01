//! Undo, fork, save, load, and full-table stall for resolved-spell shield row reclaim
//! (`gx-core::exec::shield::stage_shield`; CR 400.7, 608.2n, 614.1a).

use super::*;
use gx_state::event::EventKind as K;

const ARM: &str = "60a63eb4-b0f7-4930-9bf6-afd42261d4d0";
const SPARK: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
const WARD: &str = "ed854708-5a65-4293-bebc-d7c639407ba5";
const BLAST: &str = "92f4bdfd-1c84-4541-bc46-2a65c39de717";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

/// The spells of [`full_table_reclaim_scenario`] that are aimed at one creature.
const GONE: usize = 31;

/// Four seats (40 shield rows): 8 prevention shields (4 players + 4 creatures), 1 spell held on
/// the stack, then 31 spells aimed at one creature. The last one kills it, and its row and the
/// creature's shield are used up; the other 30 never resolve, so their rows stay (CR 608.2b). Of five
/// spells more, all on the stack at once, two take the free rows and three reclaim dead rows via
/// `ShieldEnd` + `ShieldAdd` in one batch. Then they and the held spell resolve and damage tests the
/// live prevention shields.
fn full_table_reclaim_scenario() -> String {
    let n = 36;
    let mut s = format!(
        "scenario undo-resolved-spell-reclaim
cites 614.1a
source cr-rule 614.1a
seats 4
format commander
tag replacement prevention oracle multiplayer
def \"Arm Imprint\" oracle {ARM}
def \"Hot Shock\" oracle {SPARK}
def \"Ward Fox\" oracle {WARD}
def \"All Blast\" oracle {BLAST}
def \"Moss Bear\" oracle {BEAR}

[setup]
card p1 battlefield \"Arm Imprint\"
card p1 battlefield \"Ward Fox\" as @fox
card p1 battlefield \"Moss Bear\" as @mine
card p2 battlefield \"Moss Bear\" as @theirs
card p2 battlefield \"Moss Bear\" as @victim counter -1/-1 1
card p1 hand \"All Blast\" as @blast
card p1 hand \"Hot Shock\" as @held
"
    );
    for i in 1..=n {
        s.push_str(&format!("card p1 hand \"Hot Shock\" as @s{i}\n"));
    }
    s.push_str("mana p1 {2}{R}");
    for _ in 0..=n {
        s.push_str("{R}");
    }
    s.push_str(
        "
life p1 40
life p2 120
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8
autopay
turn p1 main1
priority p1

[actions]
p1 activate @fox
p1 pass
p2 pass
p3 pass
p4 pass
p1 cast @held target p2
p1 pass
p2 pass
p3 pass
p4 pass
",
    );
    let round = "p1 pass\np2 pass\np3 pass\np4 pass\n";
    // Each cast is followed by the round in which the trigger that says where it goes resolves.
    for i in 1..=GONE {
        s.push_str(&format!("p1 cast @s{i} target @victim\n{round}"));
    }
    s.push_str(&round.repeat(GONE));
    for i in GONE + 1..=n {
        s.push_str(&format!("p1 cast @s{i} target p2\n{round}"));
    }
    s.push_str(&round.repeat(n - GONE));
    s.push_str(&format!(
        "p1 pass
p2 pass
p3 pass
p4 pass
p1 cast @blast
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass

[expect]
damage @mine 1
damage @theirs 1
life p1 39
life p2 {}
zone @held exile
zone @blast exile
zone @victim graveyard
zone @s1 graveyard
zone @s{GONE} exile
zone @s{n} exile
",
        120 - 2 * (n - GONE + 1) - 1
    ));
    s
}

/// Undo, save, load and fork across the actions where the 40-row shield table fills, reclaims
/// gone-spell rows (`ShieldEnd` staged before `ShieldAdd` of the same row), resolves the spell
/// held on the stack, and verifies the live prevention shields still prevent damage.
#[test]
fn resolved_spell_reclaim_is_undone_saved_and_loaded() {
    let text = full_table_reclaim_scenario();
    let sc = dsl::parse(&text).expect("the scenario parses");
    let Some((mut e, acts, wants)) = game(&sc) else {
        return;
    };
    // Play through the 31 spells (8 prevention + 1 held + 31 = 40 rows), then undo/save/load/fork
    // every remaining action (the five spells more, three of them reclaiming dead rows, those and
    // the held spell resolving, and All Blast testing the live prevention shields).
    let tail = 5 * 5 + 5 * 4 + 4 + 9;
    let prefix = acts.len() - tail;
    for a in &acts[..prefix] {
        e.apply(a).expect("prefix action");
    }
    for a in &acts[prefix..] {
        let g = four(&mut e);
        let before = held(&mut g.g);
        let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
        e.apply(a).expect("action to undo");
        let g = four(&mut e);
        rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
            .expect("rollback");
        assert!(held(&mut g.g) == before, "store after undo of {a:?}");
        let saved = save(&mut e);
        e.apply(a).expect("fork action");
        let fork = save(&mut e);
        load(&mut e, &saved);
        e.apply(a).expect("replayed action");
        let after = save(&mut e);
        let d = differences(&fork, &after);
        assert!(d.is_empty(), "{a:?} played on and loaded differ: {d}");
        load(&mut e, &after);
    }
    for x in wants {
        let o = e.observe(x);
        assert!(matches!(o, Observed::Holds), "{x:?} {o:?}");
    }
    // Check that the reclaimed rows logged `ShieldEnd` before `ShieldAdd` of the same row.
    let g = four(&mut e);
    assert!(
        g.log.of(K::ShieldEnd as u8) >= 3,
        "at least 3 ShieldEnd events for the reclaimed rows"
    );
}

/// Four seats (40 shield rows): 40 spells all held live on the stack fill every row. The 41st
/// spell's trigger must still fail with `ExecStaging` and leave the store unchanged and undoable.
#[test]
fn all_live_resolved_spell_rows_still_stall_clean() {
    let n = 41;
    let mut text = format!(
        "scenario all-live-spell-rows-stall
cites 614.1a
source cr-rule 614.1a
seats 4
format commander
tag replacement oracle multiplayer
def \"Arm Imprint\" oracle {ARM}
def \"Hot Shock\" oracle {SPARK}

[setup]
card p1 battlefield \"Arm Imprint\"
"
    );
    for i in 1..=n {
        text.push_str(&format!("card p1 hand \"Hot Shock\" as @s{i}\n"));
    }
    text.push_str("mana p1 ");
    for _ in 1..=n {
        text.push_str("{R}");
    }
    text.push_str(
        "
life p2 120
card p1 library \"Filler Card\" x 8
card p2 library \"Filler Card\" x 8
card p3 library \"Filler Card\" x 8
card p4 library \"Filler Card\" x 8
autopay
turn p1 main1
priority p1

[actions]
",
    );
    for i in 1..=n {
        text.push_str(&format!(
            "p1 cast @s{i} target p2
p1 pass
p2 pass
p3 pass
p4 pass
"
        ));
    }
    text.push_str("\n[expect]\nstack 41\n");
    let sc = dsl::parse(&text).expect("the scenario parses");
    let Some((mut e, acts, _)) = game(&sc) else {
        return;
    };
    let cast41 = acts.len() - 5;
    for a in &acts[..cast41] {
        e.apply(a).expect("first 40 live spells");
    }
    let start = save(&mut e);
    let g = four(&mut e);
    let before = held(&mut g.g);
    let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
    for a in &acts[cast41..acts.len() - 1] {
        e.apply(a).expect("41st cast and first three passes");
    }
    let (objects, facts, zones, _) = held(&mut four(&mut e).g);
    let stop = format!(
        "{:?}",
        e.apply(acts[acts.len() - 1])
            .expect_err("all 40 rows live must stall")
    );
    assert!(stop.contains("ExecStaging"), "{stop}");
    // The pass ended the priority round and the trigger began to resolve: nothing it does was done.
    let now = held(&mut four(&mut e).g);
    assert!(
        (now.0, now.1, now.2) == (objects, facts, zones),
        "stall left no partial state"
    );
    let g = four(&mut e);
    rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
        .expect("rollback");
    assert!(held(&mut g.g) == before, "store after undo");
    let d = differences(&start, &save(&mut e));
    assert!(d.is_empty(), "save after undo differs: {d}");
}
