//! Implied either-zone colour-setting spells (CR 105.3, 115.1, 601.2c, 613.1e,
//! 707.10c): all six colour-setting cards lower to `TargetKind::Either(Stack,
//! Battlefield)` + `AnyOf(Spell, Permanent)` + indefinite `SetColors`, while
//! mismatched or non-colour-set implied shapes refuse.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::cda::{Cda, CdaChange, Mode};
use gx_front::ir::change::Change;
use gx_front::ir::continuous::{Continuous, Duration};
use gx_front::ir::effect::{Effect, Players, Recipient, Target, TargetKind};
use gx_front::ir::filter::{Colour, Filter, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::{self, index::Index};
use gx_front::ogram;

const CASES: [(&str, &[Colour]); 6] = [
    ("3773001a-8868-49ec-a406-298cf72359c2", &[Colour::W]),
    ("6452b6a6-6235-46a3-a712-a26592450438", &[Colour::U]),
    ("fb80aaba-352a-4b58-8db2-1e02d542819c", &[Colour::B]),
    ("08842aa3-f923-46e9-a106-f542331e9cc1", &[Colour::R]),
    ("eec1de80-4b3d-481d-a235-c299e0381830", &[Colour::G]),
    ("52d4dc8a-2799-4b4e-9c20-f14bb75c2279", &[]),
];
// Text-changing implied card (CR 612, out of scope here): must stay refused.
const TEXT_CHANGE_IMPLIED: &str = "054c00b4-c940-455a-ad88-b8aa35931ecf";

#[test]
fn six_colour_setting_spell_or_permanent_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("spell_colour_change: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let want_target = Target {
        kind: TargetKind::Either(Zone::Stack, Zone::Battlefield),
        filter: Filter::AnyOf(vec![Filter::Spell, Filter::Permanent]),
        players: Players::All,
    };
    for (id, colours) in CASES {
        let lowered = ix
            .lower_one(id)
            .expect("index")
            .unwrap_or_else(|| panic!("{id}"));
        let [Ability::Spell(body)] = lowered.card.abilities.as_slice() else {
            panic!("card {id} expected one Spell ability");
        };
        assert_eq!(body.targets, vec![want_target.clone()], "card {id} target");
        let want = Effect::Continuous(Continuous {
            on: Recipient::Target(0),
            duration: Duration::Indefinite,
            changes: vec![Change::Cda(Box::new(Cda {
                change: CdaChange::Colors {
                    mode: Mode::Set,
                    colours: colours.to_vec(),
                },
                cda: false,
            }))],
        });
        assert_eq!(body.effects, vec![want], "card {id} effect");
    }
    assert!(ix.lower_one(TEXT_CHANGE_IMPLIED).expect("index").is_none());
}

fn implied_spell(
    (c0, m0): (&str, &str),
    (c1, m1): (&str, &str),
    dur: &str,
    (k0, z0): (&str, &str),
    (k1, z1): (&str, &str),
) -> Value {
    let tgt = |k, z| {
        format!(
            r#"{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"distribute":null,"filter":{{"kind":"Any"}},"kind":{{"Object":{{"kind":"{k}","zones":["{z}"]}}}},"players":null,"slot":0}}"#
        )
    };
    let t0 = tgt(k0, z0);
    let t1 = tgt(k1, z1);
    let s = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{{"budget":null,"count":{{"minimum":{{"kind":"Constant","args":1}},"maximum":{{"kind":"Constant","args":1}}}},"mechanism":"Implied","options":[{{"announcement":{{"modes":null,"targets":[{t0}]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"ChangeSpell","args":{{"changes":[{{"kind":"Colors","args":{{"colors":[{c0}],"mode":"{m0}"}}}}],"subject":{{"One":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}}}}}},"result":4294967295}}}}]}},"requires":null,"weight":1}},{{"announcement":{{"modes":null,"targets":[{t1}]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"args":{{"kind":"Target","args":{{"index":0,"slot":0}}}},"kind":"One"}}}},"changes":[{{"kind":"Colors","args":{{"colors":[{c1}],"mode":"{m1}"}}}}],"duration":"{dur}","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}},"result":4294967294}}}}]}},"requires":null,"weight":1}}],"rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}},"targets":[]}},"body":{{"instructions":[]}}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn non_matching_implied_shapes_refuse_by_shape() {
    let (sp, pm) = (("Spell", "Stack"), ("Permanent", "Battlefield"));
    let w = ("\"White\"", "Set");
    let good = lower::ability::ability(&implied_spell(w, w, "Indefinite", sp, pm));
    assert!(good.is_ok(), "{good:?}");
    // CR 105.3: a colour added is one effect on either, as a colour set is.
    let add = ("\"White\"", "Add");
    let both = lower::ability::ability(&implied_spell(add, add, "Indefinite", sp, pm));
    assert!(both.is_ok(), "{both:?}");
    for bad in [
        implied_spell(w, ("\"Blue\"", "Set"), "Indefinite", sp, pm),
        implied_spell(w, w, "EndOfTurn", sp, pm),
        implied_spell(w, w, "Indefinite", sp, sp),
    ] {
        assert_eq!(
            lower::ability::ability(&bad),
            Err("shape:implied modes".to_owned())
        );
    }
}
