//! Undo, save and load over what a waiting batch has prevented so far (`gx-core::replace::noted`;
//! CR 615.13, 616.1).

use super::*;

/// 3 damage would be dealt to player 1, who orders a prevention of 2 and two effects that add to it;
/// an ability of theirs gains life equal to what is prevented.
const GAME: &str = "scenario saved-with-a-prevention
cites 615.13
source cr-rule 615.13
seats 4
format commander
def \"Watcher\" enchantment triggered damage-prevented \"GAIN_LIFE ctx.controller, ctx.event_n; RET\"
def \"Less\" artifact replacement damage prevent 2 affected=controller
def \"Plus\" artifact replacement damage add 1 affected=opponent
def \"Twice\" artifact replacement damage multiply 2 affected=opponent
def \"Dart\" instant cost {0} target any does \"DEAL_DAMAGE ctx.self, r0, #3; RET\"

[setup]
card p1 battlefield \"Watcher\"
card p1 battlefield \"Less\" as @less
card p2 battlefield \"Plus\" as @plus
card p2 battlefield \"Twice\" as @twice
card p2 hand \"Dart\" as @dart
turn p2 main1
priority p2

[actions]
p2 cast @dart target p1
p2 pass
p3 pass
p4 pass
p1 pass
p1 choose @less
p1 choose @plus

[expect]
life p1 36
count p1 stack 1
";

/// Two attackers deal damage to player 2 at once, who splits a shield for 3 between them.
const SHIELD: &str = "scenario saved-with-a-shield-used
cites 615.13
source cr-rule 615.13
seats 4
format commander
def \"Watcher\" enchantment triggered damage-prevented \"GAIN_LIFE ctx.controller, ctx.event_n; RET\"
def \"Bear\" creature 5/5

[setup]
card p2 battlefield \"Watcher\"
card p1 battlefield \"Bear\" as @a
card p1 battlefield \"Bear\" as @b
shield p2 3
turn p1 begin-combat

[actions]
p1 pass
p2 pass
p3 pass
p4 pass
p1 attack @a p2
p1 attack @b p2
p1 pass
p2 pass
p3 pass
p4 pass
p1 pass
p2 pass
p3 pass
p4 pass
p2 choose 131072

[expect]
life p2 33
count p2 stack 1
";

#[test]
fn a_question_after_a_prevention_is_undone_and_forked() {
    undone_and_forked(GAME, 2);
}

#[test]
fn a_question_about_a_shield_is_undone_and_forked() {
    undone_and_forked(SHIELD, 1);
}

/// `text` with the passes that let what waits resolve, set up and played but for its last `left`
/// actions; `None` with no card data.
fn stopped(text: &str, left: usize) -> Option<(CoreEngine, dsl::Scenario)> {
    let text = text.replace(
        "\n[expect]",
        "p2 pass\np3 pass\np4 pass\np1 pass\n\n[expect]",
    );
    let sc = dsl::parse(&text).expect("the scenario parses");
    let (mut e, acts, _) = game(&sc)?;
    for a in &acts[..acts.len() - left] {
        e.apply(a).expect("an action");
    }
    Some((e, sc))
}

/// The last `left` actions of `sc`, then its first player's life.
fn end(e: &mut CoreEngine, sc: &dsl::Scenario, left: usize) -> i32 {
    let acts = sc.steps.iter().filter_map(|s| match &s.item {
        dsl::Step::Act(a) => Some(a),
        _ => None,
    });
    let acts: Vec<_> = acts.collect();
    for a in &acts[acts.len() - left..] {
        e.apply(a).expect("an action");
    }
    four(e).g.seats[0].life
}

/// 3 is prevented; the answer taken back and the damage doubled first, 4 is, of 6.
#[test]
fn another_answer_after_an_undo_prevents_another_amount() {
    let first = GAME.replace("prevent 2", "prevent 4");
    let first = first.replace("p1 choose @less\np1 choose @plus\n", "p1 choose @less\n");
    let other = first.replace("p1 choose @less\n", "p1 choose @twice\np1 choose @less\n");
    let Some((mut e, sc)) = stopped(&first, 5) else {
        return;
    };
    let before = save(&mut e);
    let g = four(&mut e);
    let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
    assert_eq!(end(&mut e, &sc, 5), 40 + 3);
    let g = four(&mut e);
    rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
        .expect("rollback");
    assert_eq!(differences(&before, &save(&mut e)), "");
    let (_, sc) = stopped(&other, 6).expect("card data");
    assert_eq!(end(&mut e, &sc, 6), 40 - (6 - 4 + 1) + 4);
}

/// The save holds the row of what was prevented, and plays to the same end.
#[test]
fn a_save_made_after_a_prevention_plays_to_the_same_end() {
    let Some((mut e, sc)) = stopped(GAME, 5) else {
        return;
    };
    let saved = save(&mut e);
    assert_eq!(end(&mut e, &sc, 5), 36 + 2);
    let played = save(&mut e);
    load(&mut e, &saved);
    assert_eq!(end(&mut e, &sc, 5), 36 + 2);
    assert_eq!(differences(&played, &save(&mut e)), "");
}

/// A save from before a static ability's prevention was heard loads and plays on as it did then.
#[test]
fn a_save_without_the_prevention_plays_on_as_it_did() {
    let old = Mutation::by_name("StaticPreventionUnheard").expect("the older engine");
    let Some((mut e, sc)) = stopped(GAME, 6) else {
        return;
    };
    e.mutation = old;
    let acts = sc.steps.iter().filter_map(|s| match &s.item {
        dsl::Step::Act(a) => Some(a),
        _ => None,
    });
    let acts: Vec<_> = acts.collect();
    e.apply(acts[acts.len() - 6]).expect("the first answer");
    e.mutation = Mutation::None;
    let saved = save(&mut e);
    load(&mut e, &saved);
    // Nothing waits on the stack, so the last passes end the main phase.
    assert_eq!(end(&mut e, &sc, 5), 36);
}
