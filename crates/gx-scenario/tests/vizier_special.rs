//! Driving tests for keyword special actions named by their printed line
//! (CR 116.2b, 116.2f, 116.2h, 116.2k, 702.37, 702.62a, 702.143a, 702.168,
//! 702.170a, 702.170d) on fixtures of our own using Oracle ids our scenarios
//! already use. Needs the pinned release (`.cards/oracle-grammar`): without it
//! each test prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// Creature with megamorph {4}{W} (from scenarios/702/).
const MEGAMORPH: &str = "aa7a9689-e79a-4562-a621-eadc45966ce8";
/// Creature with reach (line 1) and disguise {4}{R/G}{R/G} (line 2), red/green Hellion 6/7.
const DISGUISE: &str = "e121f9cb-ed25-4be1-9822-b68cce2f2623";
/// Creature with suspend 5—{G} (from scenarios/702/).
const SUSPEND: &str = "1732cd31-1393-426f-a2fe-9b6b3f27136b";
const ISLAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
/// Creature with flying (line 1) and foretell {1}{U} (line 2) (from scenarios/702/).
const FORETELL: &str = "ee05fc58-1356-4b2f-b9ce-bda8cc716aee";
/// Creature with flying (line 1) and plot {3}{U} (line 2) (from scenarios/702/).
const PLOT: &str = "7dbb540f-ee96-4115-b6ef-28ffc73da8b7";
/// Vanilla 2/2 filler for library draws across turn passes.
const FILLER: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// Basic blue land for land-tapped payment across turns.
const BLUE_LAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_special: no .cards/oracle-grammar; skipped");
    false
}

fn once(state: &str, act: &str) -> (Code, String) {
    let h = "compliance = 5; id = \"gx.sp\"; case = \"sp\"; rules = \"r\"; oracle = \"o\";";
    let src = format!("{h} defaults = isolated_action_v3; state {{ {state} }} actions {{ {act} }}");
    let (code, o) = answer(src.as_bytes());
    (code, String::from_utf8(o).expect("UTF-8"))
}

fn ok(state: &str, act: &str, want: &[&str]) -> String {
    fn facts(s: &str) -> Vec<&str> {
        s.lines().filter(|l| !l.starts_with("action[")).collect()
    }
    let (code, out) = once(state, act);
    assert_eq!(code, Code::Legal, "{out}");
    let (c2, a2) = once(state, &format!("{act}\ncheckpoint;\nassert_replay;"));
    assert_eq!(c2, Code::Legal, "{a2}");
    assert_eq!(facts(&a2), facts(&out));
    for w in want {
        assert!(out.contains(&format!("{w};\n")), "{w} missing from\n{out}");
    }
    out
}

fn card(id: &str, alias: &str, owner: &str, zone: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = {owner}; zone = {zone}; }}\n")
}

/// Passes from A's postcombat main (with `upcoming = [A, B]`) into A's next
/// precombat main phase (4 pass pairs: main2, end, upkeep, draw).
const PASS_TO_NEXT_MAIN: &str = "\
A pass priority; B pass priority;\n\
A pass priority; B pass priority;\n\
A pass priority; B pass priority;\n\
A pass priority; B pass priority;\n";

#[test]
fn morph_casts_face_down_and_turns_face_up_by_printed_line() {
    if !have_release() {
        return;
    }
    // Cast face down for {3} from hand, then turn face up for {4}{W}.
    let st = format!(
        "{}mana A = {{ white: 1, colorless: 7 }};\n",
        card(MEGAMORPH, "m", "A", "hand"),
    );
    ok(
        &st,
        "A activate $m ability printed 1;",
        &["$m.zone = battlefield", "$m.power = 2", "$m.toughness = 2"],
    );
    ok(
        &st,
        "A activate $m ability printed 1;\nA activate $m ability printed 1;",
        &[
            "$m.zone = battlefield",
            "$m.counter[\"+1/+1\"] = 1",
            "$m.power = 4",
            "$m.toughness = 5",
        ],
    );

    // Negative: too little mana to cast face down ({2} < {3}) is illegal.
    let low_cast = format!(
        "{}mana A = {{ colorless: 2 }};\n",
        card(MEGAMORPH, "m", "A", "hand"),
    );
    let (code, out) = once(&low_cast, "A activate $m ability printed 1;");
    assert_eq!(code, Code::Illegal, "{out}");

    // Negative: too little mana to turn face up ({3} pays cast, {0} left < {4}{W}) is illegal.
    let low_up = format!(
        "{}mana A = {{ colorless: 3 }};\n",
        card(MEGAMORPH, "m", "A", "hand"),
    );
    let (code, out) = once(
        &low_up,
        "A activate $m ability printed 1;\nA activate $m ability printed 1;",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn suspend_exiles_from_hand_with_time_counters_by_printed_line() {
    if !have_release() {
        return;
    }
    let st = format!(
        "{}mana A = {{ green: 1 }};\n",
        card(SUSPEND, "s", "A", "hand"),
    );
    ok(
        &st,
        "A activate $s ability printed 1;",
        &["$s.zone = exile", "$s.counter[\"time\"] = 5", "stack.objects = []"],
    );

    // Negative: too little mana (no green) is illegal.
    let low = format!(
        "{}mana A = {{ colorless: 1 }};\n",
        card(SUSPEND, "s", "A", "hand"),
    );
    let (code, out) = once(&low, "A activate $s ability printed 1;");
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn foretell_exiles_and_casts_on_a_later_turn_by_printed_line() {
    if !have_release() {
        return;
    }
    let st = format!(
        "turn {{ number = 1; active = A; phase = postcombat_main; step = none; upcoming = [A, B]; }}\n\
         priority {{ holder = A; started_with = A; passed = []; }}\n\
         {}{}{}{}mana A = {{ colorless: 3, blue: 1 }};\n",
        card(FORETELL, "f", "A", "hand"),
        card(FILLER, "d1", "A", "A.library"),
        card(FILLER, "d2", "A", "A.library"),
        card(FILLER, "d3", "B", "B.library"),
    );
    ok(
        &st,
        "A activate $f ability printed 2;",
        &["$f.zone = exile", "stack.objects = []"],
    );
    // Two lands pay on the later turn: the mana of the state is gone by then (CR 500.5).
    let later = format!(
        "{st}{}{}",
        card(ISLAND, "l1", "A", "battlefield"),
        card(ISLAND, "l2", "A", "battlefield"),
    );
    ok(
        &later,
        &format!("A activate $f ability printed 2;\n{PASS_TO_NEXT_MAIN}A cast $f;"),
        &["$f.zone = battlefield", "A.spells_cast = 1"],
    );

    // Negative: too little mana ({1} < {2}) to foretell is illegal.
    let low = format!(
        "{}mana A = {{ colorless: 1 }};\n",
        card(FORETELL, "f", "A", "hand"),
    );
    let (code, out) = once(&low, "A activate $f ability printed 2;");
    assert_eq!(code, Code::Illegal, "{out}");

    // Negative: printed line 1 is Flying (a non-special keyword) -> still action:ability-kind.
    let (code, out) = once(&st, "A activate $f ability printed 1;");
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("action:ability-kind"), "{out}");
}

#[test]
fn plot_exiles_and_casts_free_on_a_later_turn_by_printed_line() {
    if !have_release() {
        return;
    }
    // Four lands pay plot {3}{U} (below normal {4}{U}); no mana declaration so
    // the later-turn free cast also proves completion mana is not injected.
    let st = format!(
        "turn {{ number = 1; active = A; phase = postcombat_main; step = none; upcoming = [A, B]; }}\n\
         priority {{ holder = A; started_with = A; passed = []; }}\n\
         {}{}{}{}{}{}{}{}",
        card(PLOT, "p", "A", "hand"),
        card(BLUE_LAND, "l1", "A", "battlefield"),
        card(BLUE_LAND, "l2", "A", "battlefield"),
        card(BLUE_LAND, "l3", "A", "battlefield"),
        card(BLUE_LAND, "l4", "A", "battlefield"),
        card(FILLER, "d1", "A", "A.library"),
        card(FILLER, "d2", "A", "A.library"),
        card(FILLER, "d3", "B", "B.library"),
    );
    ok(
        &st,
        "A activate $p ability printed 2;",
        &["$p.zone = exile", "stack.objects = []"],
    );
    let out = ok(
        &st,
        &format!("A activate $p ability printed 2;\n{PASS_TO_NEXT_MAIN}A cast $p;"),
        &["$p.zone = battlefield", "A.spells_cast = 1"],
    );
    assert!(!out.contains("A.mana["), "plotted cast should be free:\n{out}");

    // Negative: too little mana ({2}{U} < {3}{U}) to plot is illegal.
    let low = format!(
        "{}mana A = {{ blue: 1, colorless: 2 }};\n",
        card(PLOT, "p", "A", "hand"),
    );
    let (code, out) = once(&low, "A activate $p ability printed 2;");
    assert_eq!(code, Code::Illegal, "{out}");

    // Negative: printed line 1 is Flying -> still action:ability-kind.
    let (code, out) = once(&st, "A activate $p ability printed 1;");
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("action:ability-kind"), "{out}");

    // Negative: casting a plotted card on the same turn it was plotted is illegal.
    let (code, out) = once(&st, "A activate $p ability printed 2;\nA cast $p;");
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn special_actions_support_hold_explicit_payments_and_reject_wrong_state() {
    if !have_release() {
        return;
    }
    let white_land = "bc71ebf6-2056-41f7-be35-b2e5c34afa99";
    // Face-down cast with `hold` stays on the stack; explicit payment activates lands and commits.
    let lands = format!(
        "{}{}{}{}{}{}",
        card(MEGAMORPH, "m", "A", "hand"),
        card(white_land, "l1", "A", "battlefield"),
        card(white_land, "l2", "A", "battlefield"),
        card(white_land, "l3", "A", "battlefield"),
        card(white_land, "l4", "A", "battlefield"),
        card(white_land, "l5", "A", "battlefield"),
    );
    ok(
        &lands,
        "A activate $m ability printed 1 hold;",
        &["$m.zone = stack"],
    );
    ok(
        &lands,
        "A activate $m ability printed 1;\n\
         A payment activate $l1;\n\
         A payment activate $l2;\n\
         A payment activate $l3;\n\
         A payment commit;",
        &["$m.zone = battlefield", "$m.power = 2", "$l1.tapped = true"],
    );
    // Turn face up with explicit payment on battlefield lands.
    let turn_up_pay = format!(
        "{}mana A = {{ colorless: 3 }};\n",
        lands,
    );
    ok(
        &turn_up_pay,
        "A activate $m ability printed 1;\n\
         A activate $m ability printed 1;\n\
         A payment activate $l1;\n\
         A payment activate $l2;\n\
         A payment activate $l3;\n\
         A payment activate $l4;\n\
         A payment activate $l5;\n\
         A payment commit;",
        &["$m.zone = battlefield", "$m.counter[\"+1/+1\"] = 1", "$m.power = 4"],
    );
    // Negative: opponent cannot turn A's face-down permanent up; already face-up cannot turn up.
    let (code, out) = once(
        &turn_up_pay,
        "A activate $m ability printed 1;\nA pass priority;\nB activate $m ability printed 1;",
    );
    assert_eq!(code, Code::Illegal, "{out}");
    let face_up = format!(
        "{}mana A = {{ white: 1, colorless: 4 }};\n",
        card(MEGAMORPH, "m", "A", "battlefield"),
    );
    let (code, out) = once(&face_up, "A activate $m ability printed 1;");
    assert_eq!(code, Code::Illegal, "{out}");

    // Negative: too few lands and no declared mana for face-down cast is illegal (no completion mana).
    let two_lands = format!(
        "{}{}{}",
        card(MEGAMORPH, "m", "A", "hand"),
        card(white_land, "l1", "A", "battlefield"),
        card(white_land, "l2", "A", "battlefield"),
    );
    let (code, out) = once(&two_lands, "A activate $m ability printed 1;");
    assert_eq!(code, Code::Illegal, "{out}");

    // Explicit spend payment on suspend.
    let susp = format!(
        "{}mana A = {{ green: 1 }};\n",
        card(SUSPEND, "s", "A", "hand"),
    );
    ok(
        &susp,
        "A activate $s ability printed 1;\nA payment spend green;\nA payment commit;",
        &["$s.zone = exile", "$s.counter[\"time\"] = 5"],
    );
}

#[test]
fn face_down_spell_and_permanent_report_derived_chars_and_restore_on_turn_up() {
    if !have_release() {
        return;
    }
    // Minimal repro (CR 708.2, 708.2a, 702.168a): disguise creature with six blue mana.
    let blue_st = format!(
        "{}mana A = {{ blue: 6 }};\n",
        card(DISGUISE, "d", "A", "hand"),
    );
    // 1. Face down on the stack: 2/2 colourless creature, no supertypes, no subtypes, no name.
    let stack_out = ok(
        &blue_st,
        "A activate $d ability printed 2 hold;",
        &[
            "$d.zone = stack",
            "$d.face_down = true",
            "$d.colors = []",
            "$d.supertypes = []",
            "$d.card_types = [\"Creature\"]",
            "$d.subtypes = []",
            "$d.power = 2",
            "$d.toughness = 2",
        ],
    );
    assert!(!stack_out.contains("$d.name ="), "face-down spell has no name:\n{stack_out}");

    // 2. Face down on the battlefield: derived 2/2 colourless creature, printed face never leaks.
    let bf_out = ok(
        &blue_st,
        "A activate $d ability printed 2;",
        &[
            "$d.zone = battlefield",
            "$d.face_down = true",
            "$d.colors = []",
            "$d.supertypes = []",
            "$d.card_types = [\"Creature\"]",
            "$d.subtypes = []",
            "$d.power = 2",
            "$d.toughness = 2",
        ],
    );
    assert!(!bf_out.contains("$d.name ="), "face-down permanent has no name:\n{bf_out}");

    // 3. Turned face up again: printed colours, card types, subtypes, size and name return.
    let up_st = format!(
        "{}mana A = {{ red: 2, colorless: 7 }};\n",
        card(DISGUISE, "d", "A", "hand"),
    );
    let up_out = ok(
        &up_st,
        "A activate $d ability printed 2;\nA activate $d ability printed 2;",
        &[
            "$d.zone = battlefield",
            "$d.face_down = false",
            "$d.colors = [green, red]",
            "$d.supertypes = []",
            "$d.card_types = [\"Creature\"]",
            "$d.subtypes = [\"Hellion\"]",
            "$d.power = 6",
            "$d.toughness = 7",
        ],
    );
    assert!(up_out.contains("$d.name = "), "turned-up permanent has its name:\n{up_out}");

    // 4. Face-down card in exile (foretell, CR 406.3a) has no characteristics or creature P/T.
    let ex_st = format!(
        "{}mana A = {{ colorless: 2 }};\n",
        card(FORETELL, "f", "A", "hand"),
    );
    let ex_out = ok(
        &ex_st,
        "A activate $f ability printed 2;",
        &["$f.zone = exile", "$f.face_down = true"],
    );
    for omitted in [
        "$f.name =",
        "$f.colors =",
        "$f.supertypes =",
        "$f.card_types =",
        "$f.subtypes =",
        "$f.power =",
        "$f.toughness =",
    ] {
        assert!(
            !ex_out.contains(omitted),
            "exiled face-down card must omit {omitted}:\n{ex_out}"
        );
    }
}
