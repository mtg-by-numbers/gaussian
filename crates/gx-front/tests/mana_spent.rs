//! Lowering of `Expr::ManaSpent` and `SpentManaAggregation` (CR 601.2h,
//! 207.2c, 105.4, 614.1c, 702.44a) in `gx_front::lower::arith` and
//! `gx_front::lower::enter`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::{ability, filter};
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::ObjRef;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn ex(e: Expr) -> Num {
    Num::Expr(Box::new(e))
}

fn mana_spent_json(object: &str, colors: &str, snow: bool, agg: &str) -> String {
    format!(
        r#"{{"kind":"ManaSpent","args":{{"object":{object},"filter":{{"colors":{colors},"snow":{snow}}},"aggregation":"{agg}"}}}}"#
    )
}

const SOURCE: &str = r#"{"kind":"Source"}"#;
const EVENT_SUBJECT: &str = r#"{"kind":"EventSubject"}"#;
const TARGET0: &str = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
const CANDIDATE: &str = r#"{"kind":"Candidate"}"#;

#[test]
fn mana_spent_count_masks_and_objects_lower() {
    let any = mana_spent_json(SOURCE, "null", false, "Count");
    assert_eq!(
        filter::number(&json(&any)),
        Ok(ex(Expr::ManaSpent(ObjRef::Source, 0x3F)))
    );

    let snow = mana_spent_json(SOURCE, "null", true, "Count");
    assert_eq!(
        filter::number(&json(&snow)),
        Ok(ex(Expr::ManaSpent(ObjRef::Source, 0x40)))
    );

    for (name, bit) in [
        ("White", 0u8),
        ("Blue", 1),
        ("Black", 2),
        ("Red", 3),
        ("Green", 4),
        ("Colorless", 5),
    ] {
        let s = mana_spent_json(SOURCE, &format!(r#"["{name}"]"#), false, "Count");
        assert_eq!(
            filter::number(&json(&s)),
            Ok(ex(Expr::ManaSpent(ObjRef::Source, 1 << bit))),
            "{name}"
        );
    }

    let coloured = mana_spent_json(
        EVENT_SUBJECT,
        r#"["White","Blue","Black","Red","Green"]"#,
        false,
        "Count",
    );
    assert_eq!(
        filter::number(&json(&coloured)),
        Ok(ex(Expr::ManaSpent(ObjRef::EventSubject, 0x1F)))
    );

    let tgt = mana_spent_json(TARGET0, "null", false, "Count");
    assert_eq!(
        filter::number(&json(&tgt)),
        Ok(ex(Expr::ManaSpent(ObjRef::Target(0), 0x3F)))
    );
}

#[test]
fn mana_spent_distinct_and_max_colour_lower() {
    let distinct = mana_spent_json(SOURCE, "null", false, "DistinctColors");
    assert_eq!(
        filter::number(&json(&distinct)),
        Ok(ex(Expr::ManaSpentColours(ObjRef::Source)))
    );

    let distinct_ev = mana_spent_json(EVENT_SUBJECT, "null", false, "DistinctColors");
    assert_eq!(
        filter::number(&json(&distinct_ev)),
        Ok(ex(Expr::ManaSpentColours(ObjRef::EventSubject)))
    );

    let max_c = mana_spent_json(SOURCE, "null", false, "MaximumPerColor");
    assert_eq!(
        filter::number(&json(&max_c)),
        Ok(ex(Expr::ManaSpentMaxColour(ObjRef::Source)))
    );
}

#[test]
fn unsupported_mana_spent_shapes_refuse() {
    let cases = [
        // Candidate is not a routine object reference.
        mana_spent_json(CANDIDATE, "null", false, "Count"),
        // Snow with explicit colours is refused.
        mana_spent_json(SOURCE, r#"["Red"]"#, true, "Count"),
        // Empty colour list and unknown colours are refused.
        mana_spent_json(SOURCE, "[]", false, "Count"),
        mana_spent_json(SOURCE, r#"["Chosen"]"#, false, "Count"),
        // DistinctColors and MaximumPerColor require colors: null, snow: false.
        mana_spent_json(SOURCE, r#"["Red"]"#, false, "DistinctColors"),
        mana_spent_json(
            SOURCE,
            r#"["White","Blue","Black","Red","Green","Colorless"]"#,
            false,
            "DistinctColors",
        ),
        mana_spent_json(SOURCE, "null", true, "DistinctColors"),
        mana_spent_json(SOURCE, r#"["Blue"]"#, false, "MaximumPerColor"),
        mana_spent_json(SOURCE, "null", true, "MaximumPerColor"),
    ];
    for sample in cases {
        assert_eq!(
            filter::number(&json(&sample)),
            Err("Expr::ManaSpent".to_owned()),
            "should refuse: {sample}"
        );
    }
}

#[test]
fn enter_counters_and_conditional_mana_spent_lower() {
    let repl = |body: &str| {
        json(&format!(
            r#"{{"kind":"Replacement","args":{{"active":"SourceEntering","event":{{"Enter":{{"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},"body":{{"instructions":[{body}]}}}}}}"#
        ))
    };
    let add_counters = |amt: &str| {
        format!(
            r#"{{"kind":"Effect","args":{{"operation":{{"kind":"ModifyEvent","args":{{"change":{{"AddCounters":{{"kind":{{"PowerToughness":[1,1]}},"amount":{amt}}}}}}}}},"result":4294967295}}}}"#
        )
    };

    for (amt, want) in [
        (
            mana_spent_json(SOURCE, "null", false, "Count"),
            ex(Expr::ManaSpent(ObjRef::Source, 0x3F)),
        ),
        (
            mana_spent_json(SOURCE, "null", false, "DistinctColors"),
            ex(Expr::ManaSpentColours(ObjRef::Source)),
        ),
        (
            mana_spent_json(SOURCE, "null", false, "MaximumPerColor"),
            ex(Expr::ManaSpentMaxColour(ObjRef::Source)),
        ),
    ] {
        let ab = ability::ability(&repl(&add_counters(&amt))).expect("entry lowers");
        let Ability::Enter(e) = ab else {
            panic!("expected Ability::Enter, got {ab:?}");
        };
        assert_eq!(e.counters, vec![(Counter::PlusOne, want)]);
    }

    // EventSubject or Target is not accepted as a self-entering counter amount.
    let bad = mana_spent_json(EVENT_SUBJECT, "null", false, "Count");
    assert_eq!(
        ability::ability(&repl(&add_counters(&bad))),
        Err("shape:enter counter amount".to_owned())
    );

    // Adamant conditional entering counter: "if at least three blue mana was spent".
    let cond = format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Compare","args":{{"left":{},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":3}}}}}}}}}},"then":{{"instructions":[{}]}},"otherwise":{{"instructions":[]}}}}}}"#,
        mana_spent_json(SOURCE, r#"["Blue"]"#, false, "Count"),
        add_counters(r#"{"kind":"Constant","args":1}"#)
    );
    let ab = ability::ability(&repl(&cond)).expect("conditional entry lowers");
    let Ability::Enter(e) = ab else {
        panic!("expected Ability::Enter, got {ab:?}");
    };
    assert_eq!(
        e.counters,
        vec![(
            Counter::PlusOne,
            Num::When(
                Box::new(Cond::Compare(
                    ex(Expr::ManaSpent(ObjRef::Source, 1 << 1)),
                    Cmp::Ge,
                    Num::Fixed(3),
                )),
                Box::new(Num::Fixed(1)),
            )
        )]
    );
}

#[test]
fn real_mana_spent_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("mana_spent: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for oid in [
        // Adamant blue creature entering with a conditional +1/+1 counter.
        "1965ca0e-1357-4437-82d3-1a78353ab5f1",
        // Converge creature entering with +1/+1 counters per distinct colour spent.
        "83865eee-709a-4a34-94f1-9b818f31323f",
        // Colourless adamant creature entering with a conditional +1/+1 counter (MaximumPerColor).
        "d4c13349-2faa-46ec-bd8e-80a4e59ef407",
        // Colourless adamant creature with ETB intervening-if draw (MaximumPerColor).
        "67dae813-907e-456d-9e91-2d7c85f1d574",
        // Converge sorcery creating tokens per distinct colour spent.
        "1f514b02-7827-4087-a6b7-bd6a3f520a64",
        // Adamant white instant with conditional life gain.
        "0a557383-596b-4b8f-b81f-21706fef7b63",
    ] {
        assert!(
            ix.lower_one(oid).expect("lower_one succeeds").is_some(),
            "mana-spent face {oid} should lower"
        );
    }
}

#[test]
fn enter_counters_for_each_time_kicked_lower() {
    let repl = |amt: &str| {
        json(&format!(
            r#"{{"kind":"Replacement","args":{{"active":"SourceEntering","event":{{"Enter":{{"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"ModifyEvent","args":{{"change":{{"AddCounters":{{"kind":{{"PowerToughness":[1,1]}},"amount":{amt}}}}}}}}},"result":4294967295}}}}]}}}}}}"#
        ))
    };
    // CR 702.33d, 614.1c: "for each time it was kicked", the source's own.
    let ab = ability::ability(&repl(&format!(
        r#"{{"kind":"TimesKicked","args":{SOURCE}}}"#
    )))
    .expect("kicked entry lowers");
    let Ability::Enter(e) = ab else {
        panic!("expected Ability::Enter, got {ab:?}");
    };
    assert_eq!(e.counters, vec![(Counter::PlusOne, Num::Kicks)]);

    // Another object's kicks are not an entry amount.
    assert_eq!(
        ability::ability(&repl(&format!(
            r#"{{"kind":"TimesKicked","args":{EVENT_SUBJECT}}}"#
        ))),
        Err("Expr::TimesKicked".to_owned())
    );
}

/// CR 106.3, 601.2h: "mana from a Treasure was spent to cast it" and "three or more mana from creatures" are one
/// number, of the mana whose source passes a filter; what a colour or a payer adds refuses.
#[test]
fn mana_from_a_source_is_a_number_and_a_test_of_it() {
    use gx_front::lower::flow::condition;
    use gx_ir::filter::{CardType, Filter};
    let treasure = r#"{"kind":"Subtype","args":"Treasure"}"#;
    let from = |o, f| ex(Expr::ManaSpentFrom(o, Box::new(f)));
    let number = format!(r#"{{"kind":"ManaSpentFrom","args":{{"object":{SOURCE},"sources":{treasure}}}}}"#);
    let gem = || Filter::Subtype("Treasure".into());
    assert_eq!(filter::number(&json(&number)), Ok(from(ObjRef::Source, gem())));
    let matches = |filter: &str| {
        let test = format!(r#"{{"kind":"ObjectMatches","args":{{"object":{EVENT_SUBJECT},"filter":{filter}}}}}"#);
        condition(&json(&test))
    };
    let any = format!(r#"{{"kind":"ManaSpentFrom","args":{treasure}}}"#);
    let one = Cond::Compare(from(ObjRef::EventSubject, gem()), Cmp::Ge, Num::Fixed(1));
    assert_eq!(matches(&any), Ok(one));
    let three = |payers: &str| {
        matches(&format!(
            r#"{{"kind":"ManaSpent","args":{{"color":null,"comparison":"GreaterOrEqual","payers":{payers},"sources":{{"kind":"CardType","args":"Creature"}},"value":{{"kind":"Constant","args":3}}}}}}"#
        ))
    };
    let creatures = from(ObjRef::EventSubject, Filter::Type(CardType::Creature));
    assert_eq!(three("null"), Ok(Cond::Compare(creatures, Cmp::Ge, Num::Fixed(3))));
    assert_eq!(three("1").err().as_deref(), Some("shape:mana spent by colour or payer"));
}

/// CR 106.3, 603.2: "whenever you cast a creature spell using mana produced by this" asks as the spell is cast, of
/// the mana of a permanent with the name of this face and of this very one; outside a face it refuses.
#[test]
fn a_spell_cast_with_the_mana_of_this_permanent_is_a_question_of_its_name() {
    use gx_front::lower::ability;
    use gx_ir::filter::{CardType, Filter};
    let event = |sources: &str| {
        json(&format!(
            r#"{{"kind":"Triggered","args":{{"abilities_of":null,"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"amount":{{"kind":"Constant","args":1}}}}}}}}}}]}},"event":{{"Spell":{{"event":"Cast","players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"spells":{{"kind":"AllOf","args":[{{"args":"Creature","kind":"CardType"}},{{"kind":"ManaSpentFrom","args":{sources}}}]}}}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}"#
        ))
    };
    let heard = |of: Filter| {
        let any = Num::Expr(Box::new(Expr::ManaSpentFrom(ObjRef::EventSubject, Box::new(of))));
        Effect::Intervening(Cond::OnEvent(Box::new(Cond::Compare(any, Cmp::Ge, Num::Fixed(1)))))
    };
    let lead = |v: &Value| {
        ability::ability(v).map(|a| match a {
            Ability::Triggered {
                event: TriggerEvent::Cast { spells, .. },
                body,
            } => (spells, body.effects.into_iter().next()),
            other => panic!("{other:?}"),
        })
    };
    let creature = Filter::Type(CardType::Creature);
    let gem = heard(Filter::Subtype("Treasure".into()));
    let of_gems = event(r#"{"kind":"Subtype","args":"Treasure"}"#);
    assert_eq!(lead(&of_gems), Ok((creature, Some(gem))));
    let own = event(&format!(r#"{{"kind":"SameObject","args":{SOURCE}}}"#));
    assert_eq!(lead(&own).err().as_deref(), Some("shape:mana of no source"));
}
