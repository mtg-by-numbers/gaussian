//! A spell whose many targets fill a table as it resolves stops by name, and the game is as it was: the
//! spell did nothing yet, the cast can be taken back, and a smaller one plays on (CR 601.2c,
//! 608.2; #4344). The games are the scenario files', with more creatures or cards to target.

use super::*;

const PREVENTED: &str = "601/a-real-x-instant-names-nine-sources-of-combat-damage";
const RETURNED: &str = "611/a-real-sorcery-returns-nine-cards-that-are-four-four-creatures";

/// Scenario `name` with `n` objects to target and mana for them; its spell is cast with X = 9 as in the
/// file, or with X = `n` and that many targets.
fn with(name: &str, n: usize, all: bool) -> dsl::Scenario {
    let root = crate::ledger::root().expect("the repository's files");
    let text = std::fs::read_to_string(root.join(format!("scenarios/{name}.scn")));
    let mut out = String::new();
    for line in text.expect("the scenario file").lines() {
        let line = line.replace("mana p1 {9}", &format!("mana p1 {{{n}}}"));
        // The questions asked on the way are about nine targets.
        if all && line.starts_with("p1 cast @spell") {
            out += &format!("p1 cast @spell x {n}\n");
            (1..=n).for_each(|k| out += &format!("p1 choose target @c{k}\n"));
            out += "p1 pass\np2 pass\np3 pass\np4 pass\n";
            break;
        }
        out += &line;
        out.push('\n');
        // Those past the tenth do not attack.
        if line.ends_with("attack @c10 p1") {
            out += "p2 attack done\n";
        }
        if line.ends_with("as @c10") {
            (11..=n).for_each(|k| out += &(line.replace("@c10", &format!("@c{k}")) + "\n"));
        }
    }
    dsl::parse(&out).expect("the scenario parses")
}

fn stops_clean(name: &str, n: usize) {
    let (big, small) = (with(name, n, true), with(name, n, false));
    let Some((mut e, acts, _)) = game(&big) else {
        return;
    };
    let cast = acts.len() - (1 + n + 4);
    for a in &acts[..cast] {
        e.apply(a).expect("the way to the cast");
    }
    let start = save(&mut e);
    let g = four(&mut e);
    let (before, tape) = (held(&mut g.g), g.tape.clone());
    let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
    let (last, played) = acts[cast..].split_last().expect("the last pass");
    for a in played {
        e.apply(a).expect("the cast, its targets and the passes");
    }
    let (objects, facts, zones, _) = held(&mut four(&mut e).g);
    let stop = format!("{:?}", e.apply(last).expect_err("a full table"));
    assert!(stop.contains("ExecStaging"), "{stop}");
    // The pass ended the priority round and the spell began to resolve: nothing it does was done.
    let now = held(&mut four(&mut e).g);
    let same = (now.0, now.1, now.2) == (objects, facts, zones);
    assert!(same, "a part of the spell was done");
    let g = four(&mut e);
    rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
        .expect("rollback");
    assert!(
        held(&mut g.g) == before,
        "the store after the undo of the cast"
    );
    let d = differences(&start, &save(&mut e));
    assert!(d.is_empty(), "the game after the undo of the cast: {d}");
    four(&mut e).tape = tape;
    let mut seen = 0;
    let mut skip = cast;
    for s in &small.steps {
        match &s.item {
            dsl::Step::Act(_) if skip > 0 => skip -= 1,
            dsl::Step::Act(a) => {
                e.apply(a).expect("the smaller cast");
            }
            dsl::Step::Expect(x) => {
                let o = e.observe(x);
                assert!(matches!(o, Observed::Holds), "{x:?} {o:?}");
                seen += 1;
            }
            _ => {}
        }
    }
    assert!(seen > 0, "the file's facts were read");
}

/// One prevention for each target: the forty-first finds no room.
#[test]
fn a_prevention_for_too_many_targets_stops_clean() {
    stops_clean(PREVENTED, 41);
}

/// One step puts them all in at once: it has no room for forty-six and what they are changed to.
#[test]
fn a_return_of_too_many_targets_stops_clean() {
    stops_clean(RETURNED, 46);
}
