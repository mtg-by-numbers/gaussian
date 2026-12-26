//! Auto-payment tests for convoke, improvise, and delve helpers in
//! `gx-scenario::vizier` (CR 601.2g, 601.2h, 702.51a, 702.66a, 702.126a).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::dsl::{self, Zone};
use gx_scenario::run::{CoreEngine, Engine};
use gx_scenario::vizier::answer;

const CONVOKE_WHITE: &str = "edcf36b4-dea4-4314-94da-e0ee5e30cd37";
const IMPROVISE_ARTIFACT: &str = "8242f4f5-c51d-42dc-a6ae-67060368fed9";
const IMPROVISE_BLUE: &str = "74dcff4f-c126-4bbb-b6f0-3f3315bc95fe";
const DELVE_BLACK: &str = "315772f2-abd2-4681-b8c8-1db4b0ccbbcd";
const WHITE_CREATURE: &str = "014d00fc-434a-4b06-84b2-afd930677d61";
const GREEN_CREATURE: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const PLAIN_ARTIFACT: &str = "2dfafd63-83fb-4783-8e12-30018680a905";
const BLUE_MANA_ARTIFACT: &str = "2224b6e0-c5ff-45d0-84e3-83758c5fc99f";
const GREEN_MANA_CREATURE: &str = "3f3b2c10-21f8-4e13-be83-4ef3fa36e123";
const BLACK_LAND: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";
const GREEN_LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const BLUE_LAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";

fn card(id: &str, alias: &str, zone: &str, extra: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; zone = {zone};{extra} }}\n")
}

fn bf(id: &str, alias: &str) -> String {
    card(id, alias, "battlefield", " controller = A;")
}

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.pay.helpers\";\ncase = \"helpers\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn check(state: &str, actions: &str, expected: &[&str]) {
    fn facts(s: &str) -> Vec<&str> {
        s.lines().filter(|l| !l.starts_with("action[")).collect()
    }
    let (code, out) = run_once(state, actions);
    assert_eq!(code, Code::Legal, "{out}");
    let (c2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
    assert_eq!(c2, Code::Legal, "{again}");
    assert_eq!(facts(&again), facts(&out), "checkpoint changed observation");
    for fact in expected {
        assert!(out.contains(&format!("{fact};\n")), "{fact} missing:\n{out}");
    }
}

#[test]
fn convoke_autopays_cast_and_explicit_payment_auto() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ white: 1, colorless: 1 }};\n{}{}{}",
        card(CONVOKE_WHITE, "convoker", "A.hand", ""),
        bf(GREEN_CREATURE, "h1"),
        bf(GREEN_CREATURE, "h2"),
    );
    for act in ["A cast $convoker;", "A cast $convoker;\nA payment auto;"] {
        check(&state, act, &["$convoker.zone = battlefield", "$h1.tapped = true", "$h2.tapped = true"]);
    }

    let mixed = format!(
        "mana A = {{}};\n{}{}{}{}{}{}",
        card(CONVOKE_WHITE, "convoker", "A.hand", ""),
        bf(GREEN_LAND, "l1"),
        bf(GREEN_LAND, "l2"),
        bf(GREEN_CREATURE, "g1"),
        bf(GREEN_CREATURE, "g2"),
        bf(WHITE_CREATURE, "w"),
    );
    // CR 702.51a: `{w, g1}` and `{w, g2}` are both legal; the first by alias is taken.
    let (code, out) = run_once(&mixed, "A cast $convoker;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$g1.tapped = true;\n") && out.contains("$g2.tapped = false;\n"), "{out}");
    check(
        &mixed,
        "A cast $convoker;\nA payment activate $g1;\nA payment auto;",
        &[
            "$convoker.zone = battlefield",
            "$l1.tapped = true",
            "$l2.tapped = true",
            "$w.tapped = true",
            "$g1.tapped = true",
            "$g2.tapped = false",
        ],
    );

    let sick = format!(
        "mana A = {{ white: 1 }};\n{}{}{}{}",
        card(CONVOKE_WHITE, "convoker", "A.hand", ""),
        bf(GREEN_LAND, "l1"),
        bf(GREEN_LAND, "l2"),
        card(GREEN_MANA_CREATURE, "dork", "battlefield", " controller = A; controlled_since = current_turn;"),
    );
    check(
        &sick,
        "A cast $convoker;",
        &["$convoker.zone = battlefield", "$l1.tapped = true", "$l2.tapped = true", "$dork.tapped = true"],
    );

    let short = format!(
        "mana A = {{}};\n{}{}",
        card(CONVOKE_WHITE, "convoker", "A.hand", ""),
        bf(GREEN_CREATURE, "g1"),
    );
    assert_eq!(run_once(&short, "A cast $convoker;").0, Code::Illegal);
}

/// Of equal lands an automatic payment taps the first by alias, whichever the
/// state lists first (CR 601.2g, 605.3a leave the choice to the player).
#[test]
fn autopay_taps_equal_lands_in_alias_order() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    for listed in [["one", "two", "three"], ["two", "three", "one"]] {
        let state = format!(
            "mana A = {{ green: 0 }};\n{}{}{}{}",
            card(GREEN_CREATURE, "spell", "A.hand", ""),
            bf(GREEN_LAND, listed[0]),
            bf(GREEN_LAND, listed[1]),
            bf(GREEN_LAND, listed[2]),
        );
        for act in ["A cast $spell;", "A cast $spell;\nA payment auto;"] {
            check(
                &state,
                act,
                &["$spell.zone = battlefield", "$one.tapped = true", "$three.tapped = true", "$two.tapped = false"],
            );
        }
    }
}

#[test]
fn improvise_autopays_artifacts_and_preserves_mana_artifacts() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{}};\n{}{}{}{}{}{}",
        card(IMPROVISE_ARTIFACT, "spell", "A.hand", ""),
        bf(BLUE_LAND, "l1"),
        bf(BLUE_LAND, "l2"),
        bf(PLAIN_ARTIFACT, "a1"),
        bf(PLAIN_ARTIFACT, "a2"),
        bf(PLAIN_ARTIFACT, "a3"),
    );
    check(
        &state,
        "A cast $spell;",
        &["$spell.zone = battlefield", "$l1.tapped = true", "$l2.tapped = true", "$a1.tapped = true", "$a2.tapped = true", "$a3.tapped = true"],
    );

    let blue = format!(
        "mana A = {{}};\n{}{}{}{}{}{}{}",
        card(IMPROVISE_BLUE, "spell", "A.hand", ""),
        bf(BLUE_MANA_ARTIFACT, "rock"),
        bf(BLUE_LAND, "land"),
        bf(PLAIN_ARTIFACT, "a1"),
        bf(PLAIN_ARTIFACT, "a2"),
        bf(PLAIN_ARTIFACT, "a3"),
        bf(PLAIN_ARTIFACT, "a4"),
    );
    check(
        &blue,
        "A cast $spell;",
        &["$spell.zone = battlefield", "$rock.tapped = true", "$land.tapped = true", "$a1.tapped = true", "$a4.tapped = true"],
    );
}

#[test]
fn delve_and_chained_convoke_autopay() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let mut delve = format!(
        "mana A = {{}};\n{}{}{}",
        card(DELVE_BLACK, "delver", "A.hand", ""),
        bf(BLACK_LAND, "s1"),
        bf(BLACK_LAND, "s2"),
    );
    for i in 1..=6 {
        delve.push_str(&card(GREEN_CREATURE, &format!("g{i}"), "A.graveyard", ""));
    }
    check(
        &delve,
        "A cast $delver;",
        &["$delver.zone = battlefield", "$s1.tapped = true", "$s2.tapped = true", "$g1.zone = exile", "$g5.zone = exile", "$g6.zone = A.graveyard"],
    );
    check(
        &delve,
        "A cast $delver choosing { exile = $g6; };",
        &["$delver.zone = battlefield", "$s1.tapped = true", "$s2.tapped = true", "$g6.zone = exile", "$g5.zone = A.graveyard"],
    );

    let chain = format!(
        "mana A = {{ white: 2, colorless: 2 }};\n{}{}{}{}{}",
        card(CONVOKE_WHITE, "c1", "A.hand", ""),
        card(CONVOKE_WHITE, "c2", "A.hand", ""),
        bf(GREEN_CREATURE, "h1"),
        bf(GREEN_CREATURE, "h2"),
        bf(GREEN_CREATURE, "h3"),
    );
    check(
        &chain,
        "A cast $c1;\nA cast $c2;",
        &["$c1.zone = battlefield", "$c2.zone = battlefield", "$c1.tapped = true", "$h1.tapped = true", "$h2.tapped = true", "$h3.tapped = true"],
    );
}

fn run_dsl_autopay(src: &str) -> gx_scenario::run::engine::GameRead {
    let sc = dsl::parse(src).unwrap();
    let mut eng = CoreEngine::new();
    eng.setup(&sc).unwrap();
    eng.enable_autopay();
    for s in &sc.steps {
        if let dsl::Step::Act(a) = &s.item {
            eng.apply(a).unwrap();
        }
    }
    eng.pay_window_auto(0).unwrap().unwrap();
    eng.read().unwrap().unwrap()
}

#[test]
fn dsl_pay_window_auto_combines_delve_convoke_and_dual_use_sources() {
    let r = run_dsl_autopay(
        "scenario combined\ncites 702.51a 702.66a\nsource cr-rule 702.51a\nseats 2\n\
         def \"Dusk Fen\" land activated {T} \"ADD_MANA ctx.controller, k0; RET\" adds {B}\n\
         def \"Green Acolyte\" creature 1/1 colour G\n\
         def \"Fuel\" creature 1/1\n\
         def \"Twin\" sorcery cost {3}{B}{G} convoke delve does \"GAIN_LIFE ctx.controller, #2; RET\"\n\
         [setup]\ncard p1 hand \"Twin\" as @t\ncard p1 battlefield \"Dusk Fen\" as @sw\n\
         card p1 battlefield \"Green Acolyte\" as @cr\ncard p1 graveyard \"Fuel\" as @g1\n\
         card p1 graveyard \"Fuel\" as @g2\ncard p1 graveyard \"Fuel\" as @g3\n\
         turn p1 main1\npriority p1\n[actions]\np1 cast @t\n",
    );
    let zone_of = |h: &str| r.zones.iter().find(|z| z.2.iter().any(|o| o.handles.iter().any(|n| n == h))).unwrap().0;
    assert_eq!([zone_of("t"), zone_of("g1"), zone_of("g2"), zone_of("g3")], [Zone::Stack, Zone::Exile, Zone::Exile, Zone::Exile]);
    assert!(r.zones.iter().find(|z| z.0 == Zone::Battlefield).unwrap().2.iter().all(|o| o.tapped()));

    let r = run_dsl_autopay(
        "scenario dual\ncites 702.51a\nsource cr-rule 702.51a\nseats 2\n\
         def \"Blue Cove\" land activated {T} \"ADD_MANA ctx.controller, k0; RET\" adds {U}\n\
         def \"Green Dork\" creature 1/1 colour G activated {T} \"ADD_MANA ctx.controller, k0; RET\" adds {U}\n\
         def \"Call\" sorcery cost {1}{G} convoke does \"GAIN_LIFE ctx.controller, #2; RET\"\n\
         [setup]\ncard p1 hand \"Call\" as @c\ncard p1 battlefield \"Green Dork\" as @d\n\
         card p1 battlefield \"Blue Cove\" as @i\nturn p1 main1\npriority p1\n[actions]\np1 cast @c\n",
    );
    assert!(r.zones.iter().find(|z| z.0 == Zone::Stack).unwrap().2.iter().any(|o| o.handles.iter().any(|n| n == "c")));
    assert!(r.zones.iter().find(|z| z.0 == Zone::Battlefield).unwrap().2.iter().all(|o| o.tapped()));
}

const SACRIFICE_MANA: &str = "32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5";
const METALCRAFT_MANA: &str = "de2440de-e948-4811-903c-0bbe376ff64d";
const SPARE_ARTIFACT: &str = "39451b4d-cd7a-40da-b457-cb51b609173f";
const TARGETING_SPELL: &str = "a7e97fa9-4b72-4548-b854-5be5f18a6f1a";

#[test]
fn autopay_orders_a_conditional_source_before_the_sacrifice_that_disables_it() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ white: 0 }};\n{}{}{}{}{}",
        bf(SACRIFICE_MANA, "petal"),
        bf(METALCRAFT_MANA, "opal"),
        card(SPARE_ARTIFACT, "seat", "battlefield", " controller = A; tapped = true;"),
        card(SPARE_ARTIFACT, "target", "battlefield", " controller = B;").replace("owner = A", "owner = B"),
        card(TARGETING_SPELL, "spell", "A.hand", ""),
    );
    let want = [
        "$opal.tapped = true",
        "$petal.zone = A.graveyard",
        "$target.zone = B.graveyard",
        "$spell.zone = A.graveyard",
    ];
    check(&state, "A cast $spell targeting $target;", &want);
    check(&state, "A cast $spell targeting $target;\nA payment auto;", &want);
}

const ANY_COLOUR_PAIR: &str = "c552bd73-ce75-40fd-9d80-9e90b6f45274";
const THREE_COST_CREATURE: &str = "b3f609b5-fb4e-4e66-a70a-53bbe0fa2b9a";
const FOUR_ABILITY_CREATURE: &str = "80b4a9f7-008d-4979-a3df-7637fae68167";

/// A source whose mana is a colour choice for each unit and is spent on some costs only: automatic
/// payment uses it, with the types that the cost needs, and pays the rest with a land; without automatic
/// payment the seat does the same in the window (CR 601.2g, 605.3a, 106.1b, 106.6).
#[test]
fn an_any_colour_source_pays_with_autopay_and_by_hand() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let head = format!(
        "scenario t\ncites 106.6\nsource cr-rule 106.6\nseats 2\nformat duel\n\
         def \"Bard\" oracle {ANY_COLOUR_PAIR}\ndef \"Cat\" oracle {THREE_COST_CREATURE}\n\
         def \"Minion\" oracle {FOUR_ABILITY_CREATURE}\ndef \"Woods\" oracle {GREEN_LAND}\n[setup]\n"
    );
    let tail = "card p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\nturn p1 main1\npriority p1\n[actions]\n";
    let run = |setup: &str, acts: &str, auto: bool| {
        let sc = dsl::parse(&format!("{head}{setup}{tail}{acts}")).unwrap();
        let mut eng = CoreEngine::new();
        eng.setup(&sc).unwrap();
        if auto {
            eng.enable_autopay();
        }
        for s in &sc.steps {
            if let dsl::Step::Act(a) = &s.item {
                eng.apply(a).unwrap_or_else(|e| panic!("{a:?}: {e:?}"));
            }
        }
        eng.read().unwrap().unwrap()
    };
    let at = |r: &gx_scenario::run::engine::GameRead, h: &str| {
        r.zones
            .iter()
            .flat_map(|z| z.2.iter().map(move |o| (z.0, o)))
            .find(|(_, o)| o.handles.iter().any(|n| n == h))
            .map(|(z, o)| (z, o.tapped()))
            .unwrap()
    };
    for (acts, auto) in [
        ("p1 cast @c\n", true),
        ("p1 cast @c\np1 activate @f\np1 choose 0\np1 choose 3\np1 activate @w\n", false),
    ] {
        let r = run(
            "card p1 battlefield \"Bard\" as @f\ncard p1 battlefield \"Woods\" as @w\ncard p1 hand \"Cat\" as @c\n",
            acts,
            auto,
        );
        assert_eq!(at(&r, "c").0, Zone::Stack, "{acts}");
        assert!(at(&r, "f").1 && at(&r, "w").1, "both sources tapped: {acts}");
        assert_eq!(r.seats[0].pool, 0, "{acts}");
    }

    for (acts, auto) in [
        ("p1 activate @m\n", true),
        (
            "p1 activate @m\np1 activate @f\np1 choose 4\np1 choose 4\n\
             p1 activate @w1\np1 activate @w2\n",
            false,
        ),
    ] {
        let r = run(
            "card p1 battlefield \"Minion\" as @m\ncard p1 battlefield \"Bard\" as @f\n\
             card p1 battlefield \"Woods\" as @w1\ncard p1 battlefield \"Woods\" as @w2\n",
            acts,
            auto,
        );
        assert!(r.zones.iter().flat_map(|z| z.2.iter()).any(|o| o.stack_ability), "{acts}");
        assert!(["f", "w1", "w2"].iter().all(|h| at(&r, h).1), "all three tapped: {acts}");
        assert_eq!(r.seats[0].pool, 0, "{acts}");
    }
}
