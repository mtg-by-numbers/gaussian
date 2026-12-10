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
}
