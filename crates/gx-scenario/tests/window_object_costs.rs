//! What a mana window lists of a mana ability that costs an object (CR 118.3, 601.2g, 601.2h,
//! 602.2b, 605.3a; #6705): each kind of such an ability, beside each way the only creature or card
//! it could take is spoken for. It is the source being paid for, the pending cost needs it, it is
//! tapped for convoke already, or it is tapped; and the same with one more, where the ability has to
//! be listed. A land that makes {C} is on every board, so the pending cost can always be paid without
//! the ability. The permanents stand in every order. What is expected comes from the rules alone:
//! mana abilities come before the costs are paid, so a creature that is tapped for mana can still be
//! sacrificed, and one that is sacrificed for mana can no longer be tapped or sacrificed.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{CoreEngine, Failure, Outcome, run_traced};
use gx_scenario::{dsl, ledger};

/// What the ability does to its object.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Does {
    Sacrifice,
    Tap,
    Discard,
    /// A card of the graveyard.
    Exile,
    /// A creature goes to its owner's hand, or into exile.
    Return,
    Banish,
}
use Does::{Banish, Discard, Exile, Return, Sacrifice, Tap};

/// A leg that takes one object.
fn leg(d: Does) -> &'static str {
    match d {
        Sacrifice => r#"cost sacrifice 1 "creature""#,
        Tap => r#"cost tap 1 "creature""#,
        Discard => "cost discard 1",
        Exile => r#"cost exile-from-graveyard 1 "creature""#,
        Return => r#"cost move-to-hand 1 "creature""#,
        Banish => r#"cost move-to-exile 1 "creature""#,
    }
}

/// The mana abilities: a name, `{0}` or `{T}`, the leg, and what each ability adds.
const MAKERS: [(&str, &str, Does, &[&str]); 11] = [
    ("outlet", "{0}", Sacrifice, &["{B}"]),
    ("pit", "{T}", Sacrifice, &["{B}{B}"]),
    ("hues", "{0}", Sacrifice, &["{B}", "{R}"]),
    ("loom", "{0}", Tap, &["{G}"]),
    ("haven", "{T}", Tap, &["{B}{B}"]),
    ("purse", "{0}", Discard, &["{G}"]),
    ("font", "{T}", Discard, &["{R}{R}"]),
    ("urn", "{0}", Exile, &["{G}"]),
    ("tomb", "{T}", Exile, &["{R}{R}"]),
    ("ferry", "{0}", Return, &["{B}"]),
    ("rift", "{0}", Banish, &["{B}"]),
];

/// What is paid for: a creature's ability with `{1}` and more that spends that creature, another
/// permanent's ability with `{1}` and more, or a spell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pending {
    /// "`{1}`, `{T}`, sacrifice this", "`{1}`, `{T}`" and "`{1}`, sacrifice this".
    TapAndGoes,
    Taps,
    Goes,
    /// "`{1}`" and nothing else; the objects are tapped if set.
    Only { tapped: bool },
    /// "`{1}`" and an object of this kind.
    Needs(Does),
    /// A spell for `{1}` that costs the sacrifice of a creature too.
    Spell,
    /// A spell for `{2}` with convoke, the first creature tapped for it already.
    Convoked,
}
use Pending::{Convoked, Goes, Needs, Only, Spell, TapAndGoes, Taps};

struct Case {
    maker: usize,
    pending: Pending,
    /// Objects beside the source paid for.
    objects: usize,
    listed: bool,
}

/// The cases, and whether the rules let the ability be used and the pending cost still be paid.
fn cases() -> Vec<Case> {
    let mut out = vec![];
    for (maker, &(_, _, does, _)) in MAKERS.iter().enumerate() {
        let mut add = |pending, objects, listed| out.push(Case { maker, pending, objects, listed });
        add(Only { tapped: false }, 0, false);
        add(Only { tapped: false }, 1, true);
        if matches!(does, Discard | Exile) {
            add(Needs(does), 1, false);
            add(Needs(does), 2, true);
            continue;
        }
        let taps = does == Tap;
        for (pending, alone) in [(TapAndGoes, false), (Taps, false), (Goes, taps)] {
            add(pending, 0, alone);
            add(pending, 1, true);
        }
        for (pending, alone) in [
            (Needs(Sacrifice), taps),
            (Needs(Return), taps),
            (Needs(Banish), taps),
            (Needs(Tap), false),
            (Spell, taps),
            (Convoked, false),
        ] {
            add(pending, 1, alone);
            add(pending, 2, true);
        }
        add(Only { tapped: true }, 1, !taps);
    }
    out
}

/// The cases answered wrongly today, in every order: the pending cost needs the only creature, and the
/// mana ability that returns it to its owner's hand is listed, since the judge does not answer for an
/// ability with that cost. Rows are only deleted.
fn known(c: &Case) -> bool {
    MAKERS[c.maker].2 == Return && c.objects == 1 && matches!(c.pending, Needs(_) | Spell)
}

/// Every order of `0..n`.
fn orders(n: usize) -> Vec<Vec<usize>> {
    let put = |o: Vec<usize>, k| (0..=o.len()).map(move |i| [&o[..i], &[k], &o[i..]].concat());
    (0..n).fold(vec![vec![]], |all, k| all.into_iter().flat_map(|o| put(o, k)).collect())
}

/// The case as scenario texts, one for each order of the battlefield.
fn texts(c: &Case) -> Vec<String> {
    let (_, cost, does, adds) = MAKERS[c.maker];
    let made = |m: &&str| {
        format!(r#" activated {cost} "ADD_MANA ctx.controller, k0; RET" adds {m} {}"#, leg(does))
    };
    let gain = r#""GAIN_LIFE ctx.controller, #3; RET""#;
    let (giver, needs) = match c.pending {
        TapAndGoes => (format!("creature 1/1 activated {{1}}{{T}} {gain} cost sacrifice this"), true),
        Taps => (format!("creature 1/1 activated {{1}}{{T}} {gain}"), true),
        Goes => (format!("creature 1/1 activated {{1}} {gain} cost sacrifice this"), true),
        Only { .. } => (format!("artifact activated {{1}} {gain}"), true),
        Needs(d) => (format!("artifact activated {{1}} {gain} {}", leg(d)), true),
        Spell => (format!(r#"sorcery cost {{1}} additional-sacrifice "creature" 1 does {gain}"#), false),
        Convoked => (format!("sorcery cost {{2}} convoke does {gain}"), false),
    };
    let mut field = vec![
        r#"card p1 battlefield "Maker" as @m"#.to_owned(),
        r#"card p1 battlefield "Field" as @l"#.to_owned(),
    ];
    let mut rest = String::new();
    let mut act = "p1 activate @p ability 0\n".to_owned();
    if needs {
        field.push(r#"card p1 battlefield "Giver" as @p"#.to_owned());
    } else {
        rest += "card p1 hand \"Giver\" as @p\n";
        act = "p1 cast @p\n".to_owned();
    }
    let tapped = if c.pending == (Only { tapped: true }) { " tapped" } else { "" };
    for i in 0..c.objects {
        match does {
            Sacrifice | Tap | Return | Banish => {
                field.push(format!(r#"card p1 battlefield "Husk"{tapped} as @c{i}"#));
            }
            Discard => rest += &format!("card p1 hand \"Husk\" as @c{i}\n"),
            Exile => rest += &format!("card p1 graveyard \"Husk\" as @c{i}\n"),
        }
    }
    if c.pending == Convoked {
        act += "p1 convoke\np1 choose @c0\n";
        act += if c.objects > 1 { "p1 choose done\n" } else { "" };
    }
    let word = if c.listed { "offered" } else { "not-offered" };
    let made: String = adds.iter().map(made).collect();
    let text = |o: Vec<usize>| {
        let field: String = o.iter().map(|&i| field[i].clone() + "\n").collect();
        format!(
            "scenario window-object-cost\ncites 601.2g 118.3\nsource cr-rule 601.2g\nseats 2\n\
             format duel\ndef \"Maker\" artifact{made}\n\
             def \"Field\" land activated {{T}} \"ADD_MANA ctx.controller, k0; RET\" adds {{C}}\n\
             def \"Husk\" creature 1/1\ndef \"Giver\" {giver}\n\n[setup]\n{field}{rest}\
             card p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\n\
             turn p1 main1\npriority p1\n\n[actions]\n{act}\n[expect]\ndecision p1 choose\n\
             offered activate @l 0\n{word} activate @m 0\n"
        )
    };
    orders(field.len()).into_iter().map(text).collect()
}

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    ledger::inputs(&root).expect("ledger inputs").pin
}

fn play(pin: &ledger::Pin, text: &str, engine: &mut CoreEngine) -> (Outcome, Option<Failure>) {
    let sc = dsl::parse(text).unwrap_or_else(|p| panic!("{p:?}\n{text}"));
    run_traced(&sc, pin, engine)
}

/// The wrong engine `name`.
fn wrong(name: &str) -> Mutation {
    let mut all = Mutation::scoped().map(|(m, ..)| m);
    all.find(|m| format!("{m:?}") == name).unwrap_or_else(|| panic!("no wrong engine {name}"))
}

#[test]
fn a_mana_ability_is_listed_where_its_object_can_be_spared() {
    let (pin, mut asked, mut known_wrong) = (pin(), 0, 0);
    for c in cases() {
        known_wrong += usize::from(known(&c));
        for text in texts(&c) {
            asked += 1;
            let got = play(&pin, &text, &mut CoreEngine::new());
            if known(&c) {
                assert_eq!(got.1, Some(Failure::Expectation), "right now, delete it from `known`:\n{text}");
                continue;
            }
            assert_eq!(got.0, Outcome::Pass, "{text}");
        }
    }
    assert_eq!((cases().len(), known_wrong, asked), (163, 5, 5556));
}

/// Each way the object is spoken for fails on an engine that does not look at it: the source paid
/// for, the creature tapped for convoke, the tapped creature; and a tapped creature can still be
/// sacrificed, as one tapped for mana can.
#[test]
fn each_reason_not_to_list_it_has_a_wrong_engine() {
    let pin = pin();
    let kills = |pending, objects, does: Does, name: &str| {
        let m = wrong(name);
        let mut seen = 0;
        for c in cases() {
            if (c.pending, c.objects, MAKERS[c.maker].2) == (pending, objects, does) {
                seen += 1;
                for text in texts(&c) {
                    let got = play(&pin, &text, &mut CoreEngine::mutant(m));
                    assert_eq!(got.1, Some(Failure::Expectation), "{name}\n{text}");
                }
            }
        }
        assert!(seen > 1, "{name}");
    };
    for pending in [TapAndGoes, Taps, Goes] {
        kills(pending, 0, Sacrifice, "OuterSourceCounted");
    }
    kills(Goes, 0, Tap, "TapBeforeSacrificeRefused");
    kills(Convoked, 1, Sacrifice, "TapPaidGivenUpForMana");
    kills(Convoked, 1, Tap, "TapCostTakesATappedPermanent");
    kills(Only { tapped: true }, 1, Tap, "TapCostTakesATappedPermanent");
    kills(Only { tapped: true }, 1, Sacrifice, "SacrificeCostNeedsAnUntappedOne");
}
