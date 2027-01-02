//! Driving tests for alternate/multi-face `Cast` routing and `choosing { choice ... }`.
gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const VAN: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn card(id: &str, a: &str, o: &str, z: &str) -> String {
    format!("card oracle \"{id}\" as ${a} {{ owner = {o}; zone = {z}; }} ")
}

fn c(id: &str, z: &str, mana: &str) -> String {
    let mut s = card(id, "s", "A", z);
    if !mana.is_empty() {
        s.push_str(&format!("mana A = {{ {mana} }};"));
    }
    s
}

fn once(state: &str, act: &str) -> (Code, String) {
    let h = "compliance = 5; id = \"gx.cf\"; case = \"cf\"; rules = \"r\"; oracle = \"o\";";
    let src = format!("{h} defaults = isolated_action_v3; state {{ {state} }} actions {{ {act} }}");
    let (code, o) = answer(src.as_bytes());
    (code, String::from_utf8(o).expect("UTF-8"))
}

fn ok(state: &str, act: &str, want: &str) -> String {
    fn lines(s: &str) -> Vec<&str> {
        s.lines().filter(|l| !l.starts_with("action[")).collect()
    }
    let (code, out) = once(state, act);
    assert_eq!(code, Code::Legal, "{out}");
    let (c2, a2) = once(state, &format!("{act} checkpoint; assert_replay;"));
    assert_eq!(c2, Code::Legal, "{a2}");
    assert_eq!(lines(&a2), lines(&out));
    assert!(out.contains(&format!("{want};\n")), "{want} missing");
    out
}

#[test]
fn cast_forms_and_choosing_choices_drive() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let all = "white: 3, blue: 3, black: 3, red: 3, green: 3, colorless: 6";
    let h = |id, m| c(id, "hand", m);
    let m1 = "A cast $s choosing { mode_group 1 = [mode 1]; };";
    let m2 = "A cast $s choosing { mode_group 1 = [mode 2]; };";
    let m2c = "A cast $s choosing { mode_group 1 = [mode 2]; target_group 1 = [$c]; };";
    let f3 = "A cast $s choosing { mode_group 1 = [mode 3]; target_group 1 = [$c]; target_group 2 = [$c]; };";
    let c1 = "A cast $s choosing { choice 0 = true; };";
    let c0 = "A cast $s choosing { choice 0 = false; };";
    let bt = "A cast $s choosing { choice 0 = true; target_group 1 = [$c]; };";
    let bf = "A cast $s choosing { choice 0 = false; target_group 1 = [$c]; };";
    let gp = "A cast $s targeting B choosing { target_group 1 = [B]; choice 0 = B; };";
    let sa = "A cast $s choosing { sacrifice = $m; target_group 1 = [$c]; };";
    let ga = "A activate $s ability printed 2 choosing { choice 1 = mana blue; };";
    let va = card(VAN, "c", "A", "battlefield");
    let vb = card(VAN, "c", "B", "battlefield");
    let vm = card(VAN, "m", "A", "battlefield");
    let bs = h("01914751-af8e-4aea-a254-6fa4f9fd3457", "")
        + &card(
            "008290c2-499d-425b-9a6c-c4aeb47c33ff",
            "c",
            "A",
            "battlefield",
        );
    ok(&bs, m2c, "$c.power = 4");
    ok(&bs, m1, "$s.power = 2");
    let adv = h(
        "11ad6e75-9bbd-40ea-b04a-e6a61db3bcda",
        "black: 2, colorless: 1",
    );
    ok(&adv, &format!("{m2} A cast $s;"), "A.spells_cast = 2");
    let pr = h(
        "0c460bdd-460b-4312-9ed2-32f3809a7d36",
        "white: 1, colorless: 2",
    );
    ok(&pr, m2, "$s.power = 1");
    let afm = "16da9e4b-c6ee-4e70-8653-31ca147f3b01";
    ok(&(c(afm, "graveyard", all) + &va), m2c, "$s.zone = exile");
    let fu = h("2e0cd5a5-3aee-4b32-873a-e5a40bfba3e9", all) + &va;
    ok(&fu, f3, "$c.toughness = 6");
    let fb = c("02e2dbde-2373-4f29-bd9d-787f1805b061", "graveyard", all);
    ok(&fb, "A cast $s targeting B;", "$s.zone = exile");
    let dash = "c18ab011-c5e0-4174-b623-d89e4d745ce6";
    let d2 = h(dash, "red: 1, colorless: 1");
    ok(&h(dash, "red: 2"), m2, "$s.zone = battlefield");
    ok(&d2, m2, "$s.zone = battlefield");
    // CR 107.3a, 121.4 (#4137): X = 1198 on `{X}{U}{U}` draw spell with 1200 {U}.
    ok(
        &h("9908e597-9470-4c13-8387-39431b380138", "blue: 1200"),
        "A cast $s targeting B choosing { variable x = 1198; };",
        "result.reason = empty_library",
    );
    let ks = h(
        "e5481431-c952-4ad9-94fe-355076ef632b",
        "green: 3, colorless: 4",
    );
    ok(&ks, c1, "$s.counter[\"+1/+1\"] = 2");
    assert!(!ok(&ks, c0, "$s.zone = battlefield").contains("$s.counter[\"+1/+1\"]"));
    let buy = "77953b7a-813e-45f5-ad7f-ab72a79a0112";
    let art = "062c8e40-dea7-4df7-bcaa-f1d696fe61c3";
    let ac = card(art, "c", "B", "battlefield");
    let bb = h(buy, "red: 1, colorless: 4") + &ac;
    let bb0 = h(buy, "red: 1, colorless: 1") + &ac;
    ok(&bb, bt, "$s.zone = A.hand");
    ok(&bb0, bf, "$s.zone = A.graveyard");
    let gs = h(
        "04fd8c1f-80e5-4b3d-b63e-7af6ccafbbaa",
        "red: 2, colorless: 1",
    ) + &card(VAN, "l", "B", "B.library");
    ok(&gs, gp, "$l.zone = B.hand");
    ok(&gs, c0, "$l.zone = B.library");
    let sc = h("d437ecc2-2fd3-4ad3-b23e-217f55e58dae", "black: 5") + &vb + &vm;
    ok(&sc, sa, "$m.zone = A.graveyard");
    let ln = c("ad1712d8-809f-410c-8b91-ffe6fb8a69a1", "battlefield", "");
    ok(&ln, ga, "A.mana[0].kind = blue");
    for (s, a) in [(h(afm, all) + &va, m2c), (d2, m1), (bb0, bt)] {
        assert_eq!(once(&s, a).0, Code::Illegal);
    }
    let rt = "05eccdee-84f8-42d5-b79c-36d081656915";
    let land = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
    let rt_ok = c(rt, "graveyard", "red: 1") + &card(land, "l", "A", "hand");
    let rt_act = "A cast $s targeting B choosing { discard = $l; target_group 1 = [B]; };";
    let out = ok(&rt_ok, rt_act, "$s.zone = A.graveyard");
    assert!(out.contains("$l.zone = A.graveyard;\n"), "land discarded");
    assert!(out.contains("B.life = 19;\n"), "retrace damage dealt");
    let rt_nonland = c(rt, "graveyard", "red: 1") + &card(VAN, "l", "A", "hand");
    let rt_foreign_land = c(rt, "graveyard", "red: 1") + &card(land, "l", "B", "hand");
    let rt_foreign_spell =
        card(rt, "s", "B", "graveyard") + &card(land, "l", "A", "hand") + "mana A = { red: 1 };";
    for (s, a) in [
        (c(rt, "graveyard", "red: 1"), "A cast $s targeting B;"),
        (rt_nonland, rt_act),
        (rt_foreign_land, rt_act),
        (rt_foreign_spell, rt_act),
    ] {
        assert_eq!(once(&s, a).0, Code::Illegal);
    }
}

#[test]
fn library_top_cast_permissions_drive() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let top_dragon = "2ceac1be-32ab-4a04-ade3-852926a5ca45";
    let dragon = "994db177-03f5-43dd-bf7b-2994e8d430d3";
    let changeling = "338f0ab6-f744-4e5a-a358-05e71b93758d";
    let top_haste = "a1602bd0-f346-43cf-86ec-1dd300a7f2ed";
    let beast_4p = "0ee14128-3bec-4b65-8ee4-619337d4ed45";
    let top_two_sub = "5fe07a76-f261-4f16-8a15-571bed707261";
    let human = "0e3099ca-ac2b-4163-bef7-e62a84567744";

    // CR 601.3, 401.2: printed subtype matches static top-of-library cast permission,
    // and once cast the next matching card underneath becomes castable too.
    let s1 = card(top_dragon, "src", "A", "battlefield")
        + &format!(
            "zone A.library bottom_to_top {{ card oracle \"{dragon}\" as $next; card oracle \"{dragon}\" as $top; }} "
        );
    ok(&s1, "A cast $top; A cast $next;", "A.spells_cast = 2");
    assert_eq!(once(&s1, "A cast $next;").0, Code::Illegal);

    // CR 601.3, 702.73a: changeling matches a subtype-filtered top-of-library permission.
    let s2 =
        card(top_dragon, "src", "A", "battlefield") + &card(changeling, "top", "A", "A.library");
    ok(&s2, "A cast $top;", "$top.zone = battlefield");

    // CR 601.3: a non-matching subtype on top of the library stays illegal.
    let s3 = card(top_dragon, "src", "A", "battlefield") + &card(VAN, "top", "A", "A.library");
    assert_eq!(once(&s3, "A cast $top;").0, Code::Illegal);

    // CR 601.3: multi-subtype static top-of-library permission matches one of its subtypes
    // (without granting haste, so the creature cannot attack on the turn it enters).
    let s4 = card(top_two_sub, "src", "A", "battlefield") + &card(human, "top", "A", "A.library");
    ok(&s4, "A cast $top;", "$top.zone = battlefield");
    assert_eq!(
        once(&s4, "A cast $top; A attack [$top] at B;").0,
        Code::Illegal
    );

    // CR 601.3, 611.2c: granting top-of-library cast mode (face 1, mode 13) is probed
    // and grants haste, allowing the creature to attack on the turn it enters.
    let s5 = card(top_haste, "src", "A", "battlefield") + &card(beast_4p, "top", "A", "A.library");
    ok(&s5, "A cast $top; A attack [$top] at B;", "B.life = 16");
}

const MODAL_NO_MODES: &str = "e858d26f-db45-4c56-b40a-bbaeedbf5549";
const UP_TO_TARGETS: &str = "b74082da-435c-4e45-9424-1188ad7ef5b3";
const CREATURE: &str = "29233aa4-3fa0-4074-ad0f-c8e7101052f3";

#[test]
fn a_cast_left_at_its_announce_stage_is_illegal() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = format!("{}mana A = {{ white: 2, colorless: 3 }};", card(MODAL_NO_MODES, "s", "A", "hand"));
    let (code, out) = once(&st, "A cast $s choosing { mode_group 1 = []; };");
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn an_activation_closes_an_optional_target_group_it_filled_in_part() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let bf = |a: &str, id: &str, o: &str| {
        format!("card oracle \"{id}\" as ${a} {{ owner = {o}; controller = {o}; zone = battlefield; }} ")
    };
    let st = format!(
        "mana A = {{ colorless: 8, green: 2, white: 2 }};{}{}{}",
        bf("subject", UP_TO_TARGETS, "A"),
        bf("first", CREATURE, "A"),
        bf("second", CREATURE, "B"),
    );
    let act = "A activate $subject ability printed 1 choosing { target_group 1 = [$first, $second]; };\n\
               A activate $subject ability printed 1 choosing { target_group 1 = [$first]; };";
    let (code, out) = once(&st, act);
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("stack.objects = [];"), "{out}");
    assert!(out.contains("$first.counter[\"+1/+1\"] = 2;"), "{out}");
}

const DRAW_A_CARD: &str = "c81ca8ff-92f3-481e-82f7-0673b6c74ea0";

#[test]
fn a_player_target_for_an_untargeted_spell_is_ignored() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = c(DRAW_A_CARD, "A.hand", "blue: 1");
    // CR 601.2c: a spell with no target slot has nothing to choose, so a lone
    // player the fixture names changes no game state and is not posed.
    let (code, out) = once(&st, "A cast $s targeting A;");
    assert_eq!(code, Code::Legal, "{out}");
    let (code, out) = once(&st, "A cast $s;");
    assert_eq!(code, Code::Legal, "{out}");
}

const MODAL_BLAST: &str = "65e1558c-6b09-4ddc-b520-f19f4fb972af";
const RED_CREATURE: &str = "b40c5f3e-7080-4828-9215-79727c7a911f";

#[test]
fn a_modal_cast_without_a_mode_takes_the_one_mode_its_target_leaves() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = format!(
        "{}card oracle \"{RED_CREATURE}\" as $creature {{ owner = B; controller = B; zone = battlefield; }} \
         mana A = {{ blue: 1 }};",
        card(MODAL_BLAST, "blast", "A", "hand")
    );
    let (code, out) = once(&st, "A cast $blast targeting $creature;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$creature.zone = B.graveyard;"), "{out}");
    // A target no mode accepts stays refused.
    let none = format!(
        "{}card oracle \"{VAN}\" as $creature {{ owner = B; controller = B; zone = battlefield; }} \
         mana A = {{ blue: 1 }};",
        card(MODAL_BLAST, "blast", "A", "hand")
    );
    let (code, out) = once(&none, "A cast $blast targeting $creature;");
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn entwine_mana_and_sacrifice_casts_drive() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let ent_mana = "98c44298-7b6a-4f98-bcb7-1a63a4c29f87";
    let ent_sac = "43cee9b6-9853-4337-869a-45540c9db10f";
    let flier = "ee05fc58-1356-4b2f-b9ce-bda8cc716aee";
    let land = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
    let bf = |id, a, o| format!("card oracle \"{id}\" as ${a} {{ owner = {o}; controller = {o}; zone = battlefield; }} ");
    let st = c(ent_mana, "hand", "green: 2, colorless: 3") + &bf(flier, "f", "B") + &bf(VAN, "a", "A");
    let ent_act = "A cast $s choosing { choice 0 = true; target_group 1 = [$f]; target_group 2 = [$a]; };";
    let out = ok(&st, ent_act, "$f.zone = B.graveyard");
    assert!(out.contains("$a.power = 5;\n"), "{out}");
    let with_modes = "A cast $s choosing { choice 0 = true; mode_group 1 = [mode 1, mode 2]; target_group 1 = [$f]; target_group 2 = [$a]; };";
    ok(&st, with_modes, "$a.power = 5");
    let dec = "A cast $s choosing { choice 0 = false; mode_group 1 = [mode 2]; target_group 1 = [$a]; };";
    let out = ok(&st, dec, "$a.power = 5");
    assert!(out.contains("$f.zone = battlefield;\n"), "{out}");
    let low_mana = c(ent_mana, "hand", "green: 1, colorless: 1") + &bf(flier, "f", "B") + &bf(VAN, "a", "A");
    let no_flier = c(ent_mana, "hand", "green: 2, colorless: 3") + &bf(VAN, "f", "B") + &bf(VAN, "a", "A");
    assert_eq!(once(&low_mana, ent_act).0, Code::Illegal);
    assert_eq!(once(&no_flier, ent_act).0, Code::Illegal);

    let sac_st = c(ent_sac, "hand", "black: 1, colorless: 5")
        + &bf(VAN, "v", "B")
        + &card(VAN, "g", "A", "graveyard")
        + &bf(land, "l1", "A")
        + &bf(land, "l2", "A")
        + &bf(land, "l3", "A");
    let sac_act = "A cast $s choosing { choice 0 = true; sacrifice = [$l1, $l2, $l3]; target_group 1 = [$v]; target_group 2 = [$g]; };";
    let out = ok(&sac_st, sac_act, "$v.zone = B.graveyard");
    assert!(out.contains("$g.zone = battlefield;\n"), "{out}");
    assert!(out.contains("$l1.zone = A.graveyard;\n"), "{out}");
    let two_lands = c(ent_sac, "hand", "black: 1, colorless: 5")
        + &bf(VAN, "v", "B")
        + &card(VAN, "g", "A", "graveyard")
        + &bf(land, "l1", "A")
        + &bf(land, "l2", "A");
    assert_eq!(once(&two_lands, sac_act).0, Code::Illegal);
}

#[test]
fn play_back_face_land_and_direct_cast_without_alias_drive() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 712.9: a modal double-faced card played with its back-face land up enters the battlefield.
    let mdfc_land = "144119bc-7fd1-45c5-9e29-f742e7c255ac";
    let out = ok(
        &card(mdfc_land, "s", "A", "hand"),
        "A play $s face back;",
        "$s.zone = battlefield",
    );
    assert!(out.contains("$s.face = \"back\";\n"), "{out}");

    // CR 305.1, 712.9: `face front` plays a single-faced land; `face back` on one is illegal.
    let basic_land = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
    let hand_land = card(basic_land, "s", "A", "hand");
    ok(&hand_land, "A play $s face front;", "$s.zone = battlefield");
    assert_eq!(once(&hand_land, "A play $s face back;").0, Code::Illegal);

    // Direct cast with no alias deals its damage and completes mana normally.
    let jab = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
    ok(
        "",
        &format!("A cast oracle \"{jab}\" targeting B;"),
        "B.life = 18",
    );
    ok(
        "mana A = { red: 2 };",
        &format!("A cast oracle \"{jab}\" targeting B; A cast oracle \"{jab}\" targeting B;"),
        "B.life = 16",
    );
}

#[test]
fn cast_face_back_names_the_form_mode_two_names() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 712.8b, 719.3: a prototype card cast `face back` is the prototype, as `mode 2` is.
    let proto = "0c460bdd-460b-4312-9ed2-32f3809a7d36";
    let pr = c(proto, "hand", "white: 1, colorless: 2");
    let out = ok(&pr, "A cast $s face back;", "$s.power = 1");
    assert_eq!(
        out,
        ok(&pr, "A cast $s choosing { mode_group 1 = [mode 2]; };", "$s.power = 1")
    );
    let rich = c(proto, "hand", "white: 3, blue: 3, black: 3, red: 3, green: 3, colorless: 6");
    ok(&rich, "A cast $s face front;", "$s.zone = battlefield");
    // The prototype cost not payable: illegal, as for mode 2.
    let poor = c(proto, "hand", "colorless: 2");
    assert_eq!(once(&poor, "A cast $s face back;").0, Code::Illegal);
    // CR 712.8c: a card with one face has no back to cast.
    let one = c(VAN, "hand", "white: 3, blue: 3, black: 3, red: 3, green: 3, colorless: 6");
    assert_eq!(once(&one, "A cast $s face back;").0, Code::Illegal);
    let basic = c("b2c6aa39-2d2a-459c-a555-fb48ba993373", "hand", "");
    assert_eq!(once(&basic, "A cast $s face back;").0, Code::Illegal);
}

const OFFSPRING: &str = "74868bc0-6081-4f46-a2c6-9521cd5465aa";

#[test]
fn an_optional_cost_named_as_a_mode_of_a_spell_with_no_modes_drives() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let rich = c(OFFSPRING, "hand", "green: 3, colorless: 6");
    let plain = ok(&rich, m1(), "$s.zone = battlefield");
    assert!(!plain.contains("$created_token_1"), "{plain}");
    ok(&rich, m2(), "$created_token_1.zone = battlefield");
    // A `choice` beside the mode wins when they agree and is illegal when not.
    let agree = "A cast $s choosing { mode_group 1 = [mode 2]; choice 0 = true; };";
    ok(&rich, agree, "$created_token_1.zone = battlefield");
    let (code, out) = once(&rich, "A cast $s choosing { mode_group 1 = [mode 2]; choice 0 = false; };");
    assert_eq!(code, Code::Illegal, "{out}");
    // The engine asks this spell for no mode, so it never judges a third one; the cost needs its mana.
    let (code, out) = once(&rich, "A cast $s choosing { mode_group 1 = [mode 3]; };");
    assert_eq!(code, Code::Unsupported, "{out}");
    let poor = c(OFFSPRING, "hand", "green: 1, colorless: 2");
    ok(&poor, m1(), "$s.zone = battlefield");
    let (code, out) = once(&poor, m2());
    assert_eq!(code, Code::Illegal, "{out}");
}

fn m1() -> &'static str {
    "A cast $s choosing { mode_group 1 = [mode 1]; };"
}

fn m2() -> &'static str {
    "A cast $s choosing { mode_group 1 = [mode 2]; };"
}

#[test]
fn an_entwine_cost_is_paid_when_every_mode_is_listed_and_no_choice_is() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let ent_mana = "98c44298-7b6a-4f98-bcb7-1a63a4c29f87";
    let flier = "ee05fc58-1356-4b2f-b9ce-bda8cc716aee";
    let bf = |id, a, o| format!("card oracle \"{id}\" as ${a} {{ owner = {o}; controller = {o}; zone = battlefield; }} ");
    let st = c(ent_mana, "hand", "green: 2, colorless: 3") + &bf(flier, "f", "B") + &bf(VAN, "a", "A");
    let both = "A cast $s choosing { mode_group 1 = [mode 1, mode 2]; target_group 1 = [$f]; target_group 2 = [$a]; };";
    let out = ok(&st, both, "$f.zone = B.graveyard");
    assert!(out.contains("$a.power = 5;\n"), "{out}");
    let rev = "A cast $s choosing { mode_group 1 = [mode 2, mode 1]; target_group 1 = [$f]; target_group 2 = [$a]; };";
    ok(&st, rev, "$f.zone = B.graveyard");
    // `choice 0 = false` still declines the cost; then both modes cannot be chosen.
    let no = "A cast $s choosing { choice 0 = false; mode_group 1 = [mode 1, mode 2]; target_group 1 = [$f]; target_group 2 = [$a]; };";
    assert_eq!(once(&st, no).0, Code::Illegal);
    // Without the mana for the cost, listing every mode is refused.
    let low = c(ent_mana, "hand", "green: 1, colorless: 1") + &bf(flier, "f", "B") + &bf(VAN, "a", "A");
    assert_eq!(once(&low, both).0, Code::Illegal);
}

#[test]
fn every_mode_of_a_spell_with_no_entwine_cost_is_not_a_paid_cost() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = c(MODAL_BLAST, "hand", "blue: 3, colorless: 3")
        + &card(RED_CREATURE, "a", "B", "battlefield");
    let act = "A cast $s choosing { mode_group 1 = [mode 1, mode 2]; target_group 1 = [$a]; };";
    let (code, out) = once(&st, act);
    assert_eq!(code, Code::Illegal, "{out}");
}

const SUPPORT: &str = "a729a684-9171-4ca9-83ad-1d199afad7bb";

#[test]
fn an_empty_first_target_group_is_closed_before_the_next_group() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = c(SUPPORT, "hand", "colorless: 8, white: 3, blue: 3, black: 3, red: 3, green: 3")
        + &card(VAN, "v", "B", "battlefield");
    let skipped = "A cast $s choosing { target_group 1 = []; target_group 2 = [$v]; };";
    ok(&st, skipped, "$s.zone = A.graveyard");
}

const ESCAPER: &str = "02d78e76-8151-4851-bb4e-e0a1fa98756f";
const FILLER: &str = "17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24";

#[test]
fn an_escape_cast_from_the_graveyard_exiles_the_cards_it_names() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 702.138a, 601.3: the escape cost is mana and the exile of other cards.
    let mut st = c(ESCAPER, "graveyard", "colorless: 2, blue: 1");
    for i in 1..=5 {
        st.push_str(&card(FILLER, &format!("f{i}"), "A", "graveyard"));
    }
    let act = "A cast $s choosing { exile = $f1; exile = $f2; exile = $f3; exile = $f4; exile = $f5; };";
    let (code, out) = once(&st, act);
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("A.spells_cast = 1;\n"), "{out}");
    assert!(out.contains("A.graveyard.objects = [$s];\n"), "{out}");
    // Four named cards are not the cost.
    let short = "A cast $s choosing { exile = $f1; exile = $f2; exile = $f3; exile = $f4; };";
    assert_eq!(once(&st, short).0, Code::Illegal);
}

#[test]
fn an_airbent_card_is_cast_by_its_owner_from_exile() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 701.65a: the exiled card may be cast for {2}; a face other than the
    // printed ones is the permission's.
    let st = card("e4a6c421-bef1-4360-a2dc-ae9c61d86b2f", "d", "A", "A.library")
        + &card("e77923b9-7c72-4cc3-96dd-084908593a98", "s", "A", "battlefield")
        + "mana A = { colorless: 4, white: 1 };";
    let act = "A cast oracle \"e101b744-9175-4aa5-bf80-d6944359e538\" as $airbend targeting $s; checkpoint; A cast $s;";
    let src = format!(
        "compliance = 5; id = \"gx.ab\"; case = \"ab\"; rules = \"r\"; oracle = \"o\"; defaults = isolated_action_v3; state {{ {st} }} actions {{ {act} }}"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$s.zone = battlefield;\n"), "{out}");
}

#[test]
fn an_attackers_exert_is_answered_by_a_list_and_declined_when_not_named() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 508.1g, 701.43d: the question is asked once for each exerting-capable attacker.
    let mut st = String::from(
        "turn { number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; } \
         priority { holder = A; started_with = A; passed = []; } ",
    );
    st.push_str(
        "card oracle \"21932be9-cdfb-48d9-87c7-3d62eca98150\" as $s { owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; } ",
    );
    for i in 1..=4 {
        st.push_str(&card(FILLER, &format!("a{i}"), "A", "A.library"));
        st.push_str(&card(FILLER, &format!("b{i}"), "B", "B.library"));
    }
    let tail = "B block []; B attack [] at A; A attack [] at B;";
    let yes = format!("A attack [$s] at B hold; A choose for $s choice 0 = [$s]; {tail}");
    // An exerted attacker skips its next untap step (CR 701.43a).
    ok(&st, &yes, "$s.tapped = true");
    let no = format!("A attack [$s] at B hold; {tail}");
    let (code, out) = once(&st, &no);
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$s.tapped = false;\n"), "{out}");
    // Of two, only the one named is exerted, whichever the engine asks first.
    let twin = "card oracle \"21932be9-cdfb-48d9-87c7-3d62eca98150\" as $r { owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; } ";
    let two = format!("{st}{twin}");
    for (named, other) in [("s", "r"), ("r", "s")] {
        let one = format!(
            "A attack [$r, $s] at B hold; A choose for ${named} choice 0 = [${named}]; {tail}"
        );
        let (code, out) = once(&two, &one);
        assert_eq!(code, Code::Legal, "{out}");
        for want in [
            format!("${named}.tapped = true;\n"),
            format!("${other}.tapped = false;\n"),
        ] {
            assert!(out.contains(&want), "{want} in {out}");
        }
    }
}

#[test]
fn an_extorts_payment_names_the_colour_it_spends_of_a_hybrid_symbol() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 702.101a, 107.4e: the payment is `{W/B}`; the pool holds both colours
    // and the case spends white.
    let st = card("752ebcba-97fb-43a3-8811-d244164b3e16", "x", "A", "battlefield")
        + &card("a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d", "s", "A", "hand")
        + "mana A = { white: 1, black: 1, red: 1 };";
    let act = "A cast $s targeting B; A payment spend red; A payment commit; \
               A payment spend white; A payment commit; A pass priority; B pass priority;";
    ok(&st, act, "B.life = 17");
    ok(&st, act, "A.life = 21");
}

const LEVELER: &str = "bc0fc535-357a-4d83-8d64-34337222cc4b";
const BIG_LEVELER: &str = "eb4e6d97-f5df-4290-b193-912f44f43a67";

fn leveler(level: u32, id: &str) -> String {
    format!(
        "card oracle \"{id}\" as $s {{ owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; counters = {{\"level\": {level}}}; }} card oracle \"{VAN}\" as $d {{ owner = A; zone = A.library; }} mana A = {{ red: 2 }};"
    )
}

#[test]
fn a_levelers_bars_are_printed_lines_so_a_band_ability_is_named_by_its_line() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 702.87a, 711.1, 711.2: level up is line 1; each band prints its bar, its
    // size and then its abilities, so the second band's ability is line 7 and
    // the first band's, no longer in force at level 3, is line 4.
    let st = leveler(3, LEVELER);
    let (code, out) = once(&st, "A activate $s ability printed 7;");
    assert_eq!(code, Code::Legal, "{out}");
    assert_eq!(once(&st, "A activate $s ability printed 4;").0, Code::Illegal);
    // A band's keywords that follow one another are one line ("two keywords
    // on a line"), so the pump after them is line 8 at the open band.
    let big = leveler(8, BIG_LEVELER);
    let (code, out) = once(&big, "A activate $s ability printed 8;");
    assert_eq!(code, Code::Legal, "{out}");
}

#[test]
fn a_room_is_cast_as_the_half_its_mode_names() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 709.5d: a Room is cast as one of its halves, never both; the fixture
    // names the half as mode 1 or mode 2.
    let room = "4122720b-cad9-4ebb-b458-be71411c21e3";
    let st = c(room, "hand", "colorless: 6, red: 2");
    for m in 1..=2 {
        let act = format!(
            "A cast $s hold choosing {{ mode_group 1 = [mode {m}]; }}; A pass priority; B pass priority;"
        );
        let (code, out) = once(&st, &act);
        assert_eq!(code, Code::Legal, "mode {m}: {out}");
        assert!(out.contains("$s.zone = battlefield;\n"), "mode {m}: {out}");
    }
}

#[test]
fn a_rooms_second_printed_unlock_line_pays_the_locked_half() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 116.2m, 709.5e: with the first half cast, the Room's line 4 unlocks the
    // second; line 2 unlocks the first once the second was cast.
    let room = "4122720b-cad9-4ebb-b458-be71411c21e3";
    let st = c(room, "hand", "colorless: 12, red: 4") + &String::from("card oracle \"08c7db90-c0cf-4482-b7ee-bb033e5996d2\" as $o { owner = B; controller = B; zone = battlefield; } ");
    for (m, line, pick) in [(1, 4, "A choose for $s choice 0 = [$o]; A pass priority; B pass priority;"), (2, 2, "")] {
        let act = format!(
            "A cast $s hold choosing {{ mode_group 1 = [mode {m}]; }}; A pass priority; B pass priority; \
             {pick} A activate $s ability printed {line};"
        );
        let (code, out) = once(&st, &act);
        assert_eq!(code, Code::Legal, "mode {m}: {out}");
    }
}

/// A creature that enters prepared (CR 723.3a) with a prepare spell, and a
/// vanilla creature that has none.
const PREPARE_CARD: &str = "5ba7abbc-f6e8-40c2-800b-11efd10cca5b";

#[test]
fn cast_prepared_casts_the_prepare_spell_copy_once() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 723.3c: the copy is a second spell cast by the controller; CR 601.2i:
    // casting it ends the designation, so a second `cast prepared` has no copy.
    let st = c(PREPARE_CARD, "hand", "blue: 2, colorless: 5");
    ok(&st, "A cast $s; A cast prepared $s;", "A.spells_cast = 2");
    let (code, out) = once(&st, "A cast $s; A cast prepared $s; A cast prepared $s;");
    assert_eq!(code, Code::Illegal, "{out}");
    // A permanent that is not prepared has no copy to cast (CR 723.3c).
    let (code, out) = once(&card(VAN, "s", "A", "battlefield"), "A cast prepared $s;");
    assert_eq!(code, Code::Illegal, "{out}");
}

/// A permanent that lets its controller cast from the hand for nothing.
const FREE_HAND: &str = "730e39e6-c61d-48b5-8827-bfd952bf1be7";
/// One that does so for a noncreature spell, once each turn.
const FREE_ONCE: &str = "1a44261a-2b6a-45dc-91a4-b2eb219ba6fb";
/// One that lets its controller cast a Zombie card from the graveyard, once each turn.
const GRAVE_ONCE: &str = "20e94d0f-6887-45f8-a137-877011d786c6";
const ZOMBIE: &str = "1e775053-ab50-4cf7-8eef-e19a6eb79e1b";
const TWO_CARDS: &str = "273b339c-964b-4a18-8eb5-ceb8abcdfd9e";

/// CR 118.9, 601.3: a rule of a permanent offers the cast, for nothing (mode 701600 of
/// the suite) or for the mana cost (701591), and the case says which.
#[test]
fn a_rule_that_offers_a_cast_is_taken_as_the_case_says() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let free = "choosing { mode_group 1 = [mode 701600]; }";
    let paid = "choosing { mode_group 1 = [mode 701591]; }";
    let spells = |rule: &str, card_: &str, zone: &str, mana: &str| {
        let mut s = card(rule, "rule", "A", "battlefield");
        s += &card(card_, "one", "A", zone);
        s += &card(card_, "two", "A", zone);
        for top in ["l1", "l2", "l3", "l4", "l5"] {
            s += &card(VAN, top, "A", "library");
        }
        s + &format!("mana A = {{ {mana} }};")
    };
    let hand = spells(FREE_HAND, TWO_CARDS, "hand", "blue: 1, colorless: 2");
    ok(
        &hand,
        &format!("A cast $one {free}; A cast $two {paid};"),
        "A.spells_cast = 2",
    );
    // For the mana cost twice there is mana for one alone.
    let (code, out) = once(&hand, &format!("A cast $one {paid}; A cast $two {paid};"));
    assert_eq!(code, Code::Illegal, "{out}");
    // Once each turn: the second is not cast for nothing, and still for its cost.
    let limited = spells(FREE_ONCE, TWO_CARDS, "hand", "blue: 1, colorless: 2");
    ok(
        &limited,
        &format!("A cast $one {free}; A cast $two;"),
        "A.spells_cast = 2",
    );
    let (code, out) = once(&limited, &format!("A cast $one {free}; A cast $two {free};"));
    assert_eq!(code, Code::Illegal, "{out}");
    // From the graveyard, once each turn.
    let grave = spells(GRAVE_ONCE, ZOMBIE, "graveyard", "black: 2, colorless: 2");
    ok(&grave, "A cast $one;", "$one.zone = battlefield");
    let (code, out) = once(&grave, "A cast $one; A cast $two;");
    assert_eq!(code, Code::Illegal, "{out}");
}

const OPTIONAL_EXILE_X: &str = "ed06e421-480c-40c8-8c3e-1e466e5327b2";
const WHITE_PLAIN: &str = "ca945c1e-efa3-4bb2-bf5a-379b93409855";

#[test]
fn optional_cost_choice_counts_named_objects_and_declines_unnamed() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = format!(
        "mana A = {{ white: 1, colorless: 4 }};\n\
         card oracle \"{OPTIONAL_EXILE_X}\" as $s {{ owner = A; zone = hand; }}\n\
         card oracle \"{WHITE_PLAIN}\" as $w1 {{ owner = A; zone = hand; }}\n\
         card oracle \"{WHITE_PLAIN}\" as $w2 {{ owner = A; zone = hand; }}\n\
         card oracle \"{VAN}\" as $c {{ owner = B; controller = B; zone = battlefield; }}"
    );
    let (code, out) = once(
        &st,
        "A cast $s choosing { variable x = 4; target_group 1 = [$c]; };",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$w1.zone = A.hand;"), "{out}");
    assert!(out.contains("$w2.zone = A.hand;"), "{out}");

    let (code, out) = once(
        &st,
        "A cast $s choosing { variable x = 4; target_group 1 = [$c]; exile = $w1; exile = $w2; };",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$w1.zone = exile;"), "{out}");
    assert!(out.contains("$w2.zone = exile;"), "{out}");
}

/// A spell whose additional cost is a sacrifice of a creature or paying mana.
const COST_OR_PAY: &str = "d437ecc2-2fd3-4ad3-b23e-217f55e58dae";

#[test]
fn additional_cost_or_pay_takes_the_way_the_case_names() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = format!(
        "mana A = {{ black: 5 }};\n\
         card oracle \"{COST_OR_PAY}\" as $s {{ owner = A; zone = hand; }}\n\
         card oracle \"{VAN}\" as $mine {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{VAN}\" as $foe {{ owner = B; controller = B; zone = battlefield; }}"
    );
    let (code, out) = once(
        &st,
        "A cast $s choosing { target_group 1 = [$foe]; sacrifice = $mine; };",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$mine.zone = A.graveyard;"), "{out}");
    assert!(out.contains("$foe.zone = exile;"), "{out}");
    assert!(out.contains("A.mana[0].amount = 4;"), "{out}");

    let (code, out) = once(&st, "A cast $s targeting $foe;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$mine.zone = battlefield;"), "{out}");
    assert!(out.contains("$foe.zone = exile;"), "{out}");
    assert!(!out.contains("A.mana[0].amount"), "{out}");

    let (code, out) = once(
        &st,
        "A cast $s choosing { target_group 1 = [$foe]; sacrifice = $foe; };",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}
