//! End-to-end cost-choice tests for `gx-scenario` and `gx-scenario::vizier`
//! (`cast` sacrifice/discard/exile and `activate` exile), using abstract DSL
//! cards and Oracle ids already used in our scenario suite.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::dsl::{self, Zone};
use gx_scenario::run::{CoreEngine, Engine};
use gx_scenario::vizier::answer;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const COST_CHOICE: &str = "d437ecc2-2fd3-4ad3-b23e-217f55e58dae";
const THREE_WAYS: &str = "74de3356-9779-40f9-9881-fe795a1d5bbd";
const BEHOLD_CHOICE: &str = "b63e5518-61f3-4cde-a799-5f3ee6aba70b";

fn run_dsl(body: &str, action: &str, autopay: bool) -> Result<CoreEngine, String> {
    let src = format!(
        "scenario t\ncites 601.2h 602.2b\nsource cr-rule 601.2h\nseats 2\n\
         {body}\nturn p1 main1\npriority p1\n[actions]\n{action}\n"
    );
    let sc = dsl::parse(&src).unwrap();
    let mut eng = CoreEngine::new();
    eng.setup(&sc).unwrap();
    autopay.then(|| eng.enable_autopay());
    for s in &sc.steps {
        if let dsl::Step::Act(a) = &s.item {
            eng.apply(a).map_err(|e| format!("{e:?}"))?;
        }
    }
    Ok(eng)
}

fn zone(eng: &mut CoreEngine, h: &str) -> Zone {
    let zs = eng.read().unwrap().unwrap().zones;
    zs.into_iter()
        .find(|z| z.2.iter().any(|x| x.handles.iter().any(|n| n == h)))
        .unwrap()
        .0
}

#[test]
fn cast_and_activate_dsl_cost_choices() {
    let disc = "def \"Pitch\" instant cost {R} additional-discard 1 target player does \"LOSE_LIFE r0, #2; RET\"\n\
         def \"Filler\" creature 1/1\n[setup]\ncard p1 hand \"Pitch\" as @b\n\
         card p1 hand \"Filler\" as @h1\ncard p1 hand \"Filler\" as @h2\ncard p1 battlefield \"Filler\" as @bf\nmana p1 {R}";
    let mut e = run_dsl(disc, "p1 cast @b target p2 discard @h2", false).expect("discard");
    assert_eq!(
        [zone(&mut e, "b"), zone(&mut e, "h2"), zone(&mut e, "h1")],
        [Zone::Stack, Zone::Graveyard, Zone::Hand]
    );
    assert!(run_dsl(disc, "p1 cast @b target p2 discard @bf", false).is_err());

    let kick = "def \"Relic\" artifact\n\
         def \"Kicked\" instant cost {R} kicker-sacrifice \"artifact\" 1 \"{1}\" target player does \"GET r1, ctx.self, #7; LOSE_LIFE r0, r1; RET\"\n\
         [setup]\ncard p1 hand \"Kicked\" as @k\ncard p1 battlefield \"Relic\" as @r\nmana p1 {R}{1}";
    let mut e = run_dsl(kick, "p1 cast @k kick 1 target p2 sacrifice @r", false).expect("kick");
    assert_eq!(
        [zone(&mut e, "r"), zone(&mut e, "k")],
        [Zone::Graveyard, Zone::Stack]
    );

    let delve = "def \"Chant\" sorcery cost {2}{B} delve does \"GAIN_LIFE ctx.controller, #3; RET\"\ndef \"Dust\" creature 1/1\n\
         [setup]\ncard p1 hand \"Chant\" as @c\ncard p1 graveyard \"Dust\" as @g1\ncard p1 graveyard \"Dust\" as @g2\nmana p1 {B}{B}{B}";
    let mut e = run_dsl(delve, "p1 cast @c exile @g1 exile @g2", true).expect("delve");
    assert_eq!(
        [zone(&mut e, "g1"), zone(&mut e, "g2")],
        [Zone::Exile, Zone::Exile]
    );
    assert_eq!(e.read().unwrap().unwrap().seats[0].pool, 2);

    let gy = "def \"Reliquary\" artifact activated {1} \"GAIN_LIFE ctx.controller, #3; RET\" cost exile-from-graveyard 2 \"creature\"\n\
         def \"Husk\" creature 2/2\n[setup]\ncard p1 battlefield \"Reliquary\" as @r\n\
         card p1 graveyard \"Husk\" as @h1\ncard p1 graveyard \"Husk\" as @h2\ncard p2 graveyard \"Husk\" as @foe\nmana p1 {1}";
    let mut e = run_dsl(gy, "p1 activate @r exile @h1 exile @h2", false).expect("gy exile");
    assert_eq!(
        [zone(&mut e, "h1"), zone(&mut e, "h2"), zone(&mut e, "foe")],
        [Zone::Exile, Zone::Exile, Zone::Graveyard]
    );
    assert!(run_dsl(gy, "p1 activate @r exile @h1 exile @h1", false).is_err());

    let slf = "def \"Relic\" artifact activated {1} \"GAIN_LIFE ctx.controller, #2; RET\" cost move-this-to-exile\n\
         def \"Husk\" creature 2/2\n[setup]\ncard p1 battlefield \"Relic\" as @r\ncard p1 battlefield \"Husk\" as @o\nmana p1 {1}";
    let mut e = run_dsl(slf, "p1 activate @r exile @r", false).expect("self-exile");
    assert_eq!(zone(&mut e, "r"), Zone::Exile);
    assert!(run_dsl(slf, "p1 activate @r exile @o", false).is_err());
    assert!(run_dsl(slf, "p1 activate @r exile @r exile @r", false).is_err());
}

fn run_vizier(st: &str, acts: &str) -> (Code, String) {
    let s = format!(
        "compliance = 5;\nid = \"gx.c\";\ncase = \"c\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{st}\n}}\nactions {{\n{acts}\n}}\n"
    );
    let (code, out) = answer(s.as_bytes());
    (code, String::from_utf8(out).unwrap())
}

#[test]
fn vizier_cast_additional_cost_choices_end_to_end() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = format!(
        "mana A = {{ black: 5 }};\ncard oracle \"{COST_CHOICE}\" as $s {{ owner = A; zone = hand; }}\n\
         card oracle \"{BEAR}\" as $mine {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $foe {{ owner = B; controller = B; zone = battlefield; }}"
    );
    let (c, out) = run_vizier(
        &st,
        "A cast $s choosing { target_group 1 = [$foe]; sacrifice = $mine; };",
    );
    assert_eq!(c, Code::Legal, "{out}");
    for f in [
        "$mine.zone = A.graveyard;",
        "$foe.zone = exile;",
        "A.mana[0].amount = 4;",
    ] {
        assert!(out.contains(f), "{f} missing");
    }
    let (c, out) = run_vizier(&st, "A cast $s targeting $foe;");
    assert_eq!(c, Code::Legal, "{out}");
    assert!(out.contains("$mine.zone = battlefield;") && out.contains("$foe.zone = exile;"));
    assert!(!out.contains("A.mana[0].amount"));
    assert_eq!(
        run_vizier(
            &st,
            "A cast $s choosing { target_group 1 = [$foe]; sacrifice = $foe; };"
        )
        .0,
        Code::Illegal
    );

    let bst = format!(
        "mana A = {{ black: 1 }};\ncard oracle \"{BEHOLD_CHOICE}\" as $s {{ owner = A; zone = hand; }}\n\
         card oracle \"{BEHOLD_CHOICE}\" as $w {{ owner = A; zone = hand; }}"
    );
    let (c, out) = run_vizier(&bst, "A cast $s choosing { sacrifice = $w; };");
    assert_eq!(c, Code::Legal, "{out}");
    assert!(out.contains("$s.zone = battlefield;") && out.contains("$w.zone = A.hand;"));
}

#[test]
fn vizier_takes_the_named_one_of_three_ways_to_pay() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // The third way is no cost given by a rule: there is none on the table (CR 118.9, 601.2b).
    let st = format!(
        "mana A = {{ black: 2, colorless: 8 }};\ncard oracle \"{THREE_WAYS}\" as $s {{ owner = A; zone = hand; }}\n\
         card oracle \"{BEAR}\" as $d {{ owner = A; zone = hand; }}\n\
         card oracle \"{BEAR}\" as $mine {{ owner = A; controller = A; zone = battlefield; }}"
    );
    for (say, gone, kept) in [("discard = $d", "d", "mine"), ("sacrifice = $mine", "mine", "d")] {
        let (c, out) = run_vizier(&st, &format!("A cast $s choosing {{ {say}; }};"));
        assert_eq!(c, Code::Legal, "{say}: {out}");
        assert!(out.contains(&format!("${gone}.zone = A.graveyard;")), "{say}: {out}");
        assert!(!out.contains(&format!("${kept}.zone = A.graveyard;")), "{say}: {out}");
    }
}

const PHYREXIAN_ACTIVATED: &str = "c4779671-2a01-4eef-847c-ede36091fc4a";
const CREW3_VEHICLE: &str = "c1eb530c-dd36-40ae-8617-6bb6969565e1";
const POWER3_CREATURE: &str = "711eea87-0fa3-46e0-a42b-fa5a86455f04";

#[test]
fn vizier_activate_answers_phyrexian_symbols_with_mana_then_life() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = format!(
        "player A {{ life = 20; }}\nmana A = {{ black: 1 }};\n\
         card oracle \"{PHYREXIAN_ACTIVATED}\" as $a {{ owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; }}\n\
         card oracle \"{PHYREXIAN_ACTIVATED}\" as $b {{ owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; }}"
    );
    let (code, out) = run_vizier(&st, "A activate $a ability printed 1;\nA activate $b ability printed 1;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("A.life = 18;\n"), "{out}");
}

#[test]
fn vizier_crew_pick_list_closes_with_spare_creatures_and_rejects_short_power() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = format!(
        "card oracle \"{CREW3_VEHICLE}\" as $v {{ owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; }}\n\
         card oracle \"{POWER3_CREATURE}\" as $pilot {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $a {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $b {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $spare {{ owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; }}"
    );
    let (c, out) = run_vizier(
        &st,
        "A activate $v ability printed 2 choosing { sacrifice = $pilot; };\nA pass priority;",
    );
    assert_eq!(c, Code::Legal, "{out}");
    assert!(out.contains("$pilot.tapped = true;\n"), "{out}");
    assert!(out.contains("$spare.tapped = false;\n"), "{out}");

    let (c, out) = run_vizier(
        &st,
        "A activate $v ability printed 2 choosing { sacrifice = $a; sacrifice = $b; };\n\
         A attack [$spare] at B hold;",
    );
    assert_eq!(c, Code::Legal, "{out}");
    assert!(out.contains("$a.tapped = true;\n") && out.contains("$b.tapped = true;\n"), "{out}");

    let (c, out) = run_vizier(
        &st,
        "A activate $v ability printed 2 choosing { sacrifice = $a; };",
    );
    assert_eq!(c, Code::Illegal, "{out}");

    let (c, out) = run_vizier(
        &st,
        "A activate $v ability printed 2 choosing { sacrifice = $a; };\nA payment cancel;",
    );
    assert_eq!(c, Code::Unsupported, "{out}");
}
