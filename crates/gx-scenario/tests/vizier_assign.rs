//! Driving tests for `assign combat_damage` in `gx-scenario::vizier`
//! (CR 510.1c, 510.4, 702.19b). Needs `.cards/oracle-grammar`.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0"; // 2/2 vanilla
const BRUTE4: &str = "3191c6ca-4d25-4ba3-bfe1-4aeab1295573"; // 4/4 vanilla
const GUARD13: &str = "0a1a0911-dcd5-4a2f-8deb-abb5b273b0fb"; // 1/3 vanilla
const TRAMPLER6: &str = "e4c96980-31ed-494e-89db-c0a0f1fd23fd"; // 6/5 trample
const FS_TRAMPLER64: &str = "53390f91-a159-482f-9f64-f5adc812680b"; // 6/4 first strike, trample
const BANDER13: &str = "543af1f4-f93f-4c7f-a067-ad2db599a4ae"; // 1/3 banding
const BANDER23: &str = "1c6c1604-0724-40b1-9df6-71e57e5063c9"; // 2/3 banding
const FS_BANDER11: &str = "5556a897-8947-4b78-81ce-a829508a4f11"; // 1/1 first strike, banding

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.assign\";\ncase = \"assign\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn ok(state: &str, actions: &str, expected: &str) {
    let (code, out) = run_once(state, actions);
    assert_eq!(code, Code::Legal, "{out}");
    for f in expected.split("; ") {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
    let (c2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
    assert_eq!(c2, Code::Legal, "{again}");
    fn strip(s: &str) -> Vec<&str> {
        s.lines().filter(|l| !l.starts_with("action[")).collect()
    }
    assert_eq!(strip(&again), strip(&out), "checkpoint changed observation");
}

fn fail(state: &str, actions: &str, want: Code, needle: &str) {
    let (code, out) = run_once(state, actions);
    assert_eq!(code, want, "{out}");
    assert!(out.contains(needle), "{needle:?} missing from {out:?}");
}

fn board(rows: &[(&str, &str, &str)]) -> String {
    rows.iter()
        .map(|(id, a, s)| {
            format!(
                "card oracle \"{id}\" as ${a} {{ owner = {s}; controller = {s}; \
                 zone = battlefield; controlled_since = before_current_turn; }}"
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn step(atk: &str, blk: &str, tail: &str) -> String {
    format!("A attack [{atk}] at B hold;\nB block [{blk}];\n{tail}")
}

fn asgn(who: &str, src: &str, body: &str) -> String {
    format!("{who} assign combat_damage from {src} = {body};")
}

#[test]
fn trample_assign_divides_between_blocker_and_defending_player() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let st = board(&[(TRAMPLER6, "atk", "A"), (BEAR, "blk", "B")]);
    let go = |body| step("$atk", "$blk -> $atk", &asgn("A", "$atk", body));
    ok(
        &st,
        &go("[$blk: 2, B: 4]"),
        "$blk.zone = B.graveyard; $atk.damage = 2; B.life = 16; turn.phase = postcombat_main",
    );
    ok(
        &st,
        &go("[$blk: 4, B: 2]"),
        "$blk.zone = B.graveyard; B.life = 18",
    );
    // CR 702.19b: the engine asks for the blocker's share and refuses one less than lethal.
    fail(&st, &go("[$blk: 1, B: 5]"), Code::Illegal, "Choose is not legal");
    // CR 510.1e: only the total breaks the rule, and the engine is never shown it, so the case is not served.
    for bad in ["[$blk: 2, B: 3]", "[$blk: 2, B: 5]"] {
        fail(&st, &go(bad), Code::Unsupported, "action:choice-never-asked");
    }
}

#[test]
fn multi_blocker_assign_without_and_with_trample() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let no_tr = board(&[
        (BRUTE4, "atk", "A"),
        (GUARD13, "b1", "B"),
        (GUARD13, "b2", "B"),
        (BEAR, "other", "B"),
    ]);
    let go = |body| step("$atk", "$b1 -> $atk, $b2 -> $atk", &asgn("A", "$atk", body));
    ok(
        &no_tr,
        &go("[$b1: 1, $b2: 3]"),
        "$b1.zone = battlefield; $b1.damage = 1; $b2.zone = B.graveyard; B.life = 20",
    );
    for bad in [
        "[$b1: 3, $b2: 0, B: 1]",
        "[$b1: 2, $b1: 2]",
        "[$b1: 2, $other: 2]",
    ] {
        fail(&no_tr, &go(bad), Code::Illegal, "");
    }
    // CR 510.1e: only the whole assignment breaks the rule, and the engine is never shown it.
    fail(&no_tr, &go("[$b1: 1, $b2: 2]"), Code::Unsupported, "action:choice-never-asked");

    let with_tr = board(&[
        (TRAMPLER6, "atk", "A"),
        (BEAR, "b1", "B"),
        (BEAR, "b2", "B"),
    ]);
    ok(
        &with_tr,
        &go("[$b1: 2, $b2: 2, B: 2]"),
        "$b1.zone = B.graveyard; $b2.zone = B.graveyard; B.life = 18",
    );
    ok(
        &with_tr,
        &go("[$b1: 1, $b2: 5]"),
        "$b1.zone = battlefield; $b1.damage = 1; $b2.zone = B.graveyard; B.life = 20",
    );
    fail(&with_tr, &go("[$b1: 1, $b2: 2, B: 3]"), Code::Unsupported, "action:choice-never-asked");
}

#[test]
fn multi_attacker_first_strike_hold_and_refusals() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let two = format!(
        "{}\ncard oracle \"{BEAR}\" as $draw {{ owner = B; zone = B.library; }}",
        board(&[
            (TRAMPLER6, "a1", "A"),
            (TRAMPLER6, "a2", "A"),
            (BEAR, "b1", "B"),
            (BEAR, "b2", "B")
        ])
    );
    let tail = format!(
        "{}\n{}\nA pass priority;\nB pass priority;\nA pass priority;\nB pass priority;",
        asgn("A", "$a1", "[$b1: 2, B: 4]"),
        asgn("A", "$a2", "[$b2: 2, B: 4]"),
    );
    ok(
        &two,
        &step("$a1, $a2", "$b1 -> $a1, $b2 -> $a2", &tail),
        "B.life = 12; turn.number = 2; turn.active_player = B; turn.step = upkeep",
    );
    fail(
        &two,
        &step(
            "$a1, $a2",
            "$b1 -> $a1, $b2 -> $a2",
            &asgn("A", "$a2", "[$b2: 2, B: 4]"),
        ),
        Code::Unsupported,
        "action:assign-order",
    );

    let fs = board(&[
        (FS_TRAMPLER64, "fs", "A"),
        (TRAMPLER6, "reg", "A"),
        (BEAR, "b1", "B"),
        (BEAR, "b2", "B"),
    ]);
    let fs_tail = format!(
        "{}\n{}",
        asgn("A", "$fs", "[$b1: 2, B: 4]"),
        asgn("A", "$reg", "[$b2: 2, B: 4]")
    );
    ok(
        &fs,
        &step("$fs, $reg", "$b1 -> $fs, $b2 -> $reg", &fs_tail),
        "$fs.damage = 0; $reg.damage = 2; B.life = 12",
    );

    let one = board(&[(TRAMPLER6, "atk", "A"), (BEAR, "blk", "B")]);
    ok(
        &one,
        &step(
            "$atk",
            "$blk -> $atk",
            "A assign combat_damage from $atk = [$blk: 2, B: 4] hold;",
        ),
        "turn.step = combat_damage; combat.present = true",
    );

    let plain = board(&[(BRUTE4, "atk", "A"), (BEAR, "blk", "B"), (BEAR, "idle", "A")]);
    ok(
        &plain,
        &step("$atk", "$blk -> $atk", &asgn("B", "$blk", "[$atk: 2]")),
        "$atk.damage = 2; $blk.zone = B.graveyard; turn.phase = postcombat_main",
    );
    fail(
        &plain,
        &step("$atk", "$blk -> $atk", &asgn("A", "$atk", "[B: 4]")),
        Code::Illegal,
        "player not recipient",
    );
    fail(
        &plain,
        &step("$atk", "$blk -> $atk", &asgn("A", "$idle", "[B: 2]")),
        Code::Unsupported,
        "action:assign-unasked",
    );
}

#[test]
fn banding_blocker_division_and_forced_band_assignments() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let band = |atk: &str, blk: &str, tail: &str| {
        format!("A attack [{atk}] at B band [{atk}] hold;\nB block [{blk}];\n{tail}")
    };

    // CR 702.22k (active player divides blocker damage) + 702.22j (defender assigns banders).
    let st = board(&[(BANDER23, "b", "A"), (BEAR, "a", "A"), (BANDER13, "blk", "B")]);
    let go = |tail: &str| band("$b, $a", "$blk -> $a", tail);
    let ok_tail = format!(
        "{}\n{}\n{}",
        asgn("A", "$blk", "[$b: 1, $a: 0]"),
        asgn("B", "$b", "[$blk: 2]"),
        asgn("B", "$a", "[$blk: 2]"),
    );
    ok(&st, &go(&ok_tail), "$b.damage = 1; $a.damage = 0; $blk.zone = B.graveyard; turn.phase = postcombat_main");
    fail(&st, &go(&asgn("B", "$blk", "[$b: 1, $a: 0]")), Code::Illegal, "");
    let bad_forced = format!("{}\n{}", asgn("A", "$blk", "[$b: 1, $a: 0]"), asgn("A", "$b", "[$blk: 2]"));
    fail(&st, &go(&bad_forced), Code::Illegal, "");

    // CR 510.4 + 702.22j + 702.22k: first-strike forced assignment before regular blocker division.
    let fs = board(&[(FS_BANDER11, "fs", "A"), (BEAR, "a", "A"), (BANDER13, "blk", "B")]);
    let go_fs = |tail: &str| band("$fs, $a", "$blk -> $a", tail);
    let fs_tail = format!(
        "{}\n{}\n{}",
        asgn("B", "$fs", "[$blk: 1]"),
        asgn("A", "$blk", "[$fs: 1, $a: 0]"),
        asgn("B", "$a", "[$blk: 2]"),
    );
    ok(&fs, &go_fs(&fs_tail), "$fs.zone = A.graveyard; $a.damage = 0; $blk.zone = B.graveyard; turn.phase = postcombat_main");
    fail(&fs, &go_fs(&asgn("A", "$fs", "[$blk: 1]")), Code::Illegal, "");
}
