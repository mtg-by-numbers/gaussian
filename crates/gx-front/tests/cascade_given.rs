//! Cascade given to the spells a player casts (CR 702.85a, 702.85c, 603.2): a
//! static giving cascade to spells is one cast trigger per instance, the
//! cascade body reading the event's spell; any other ability given to spells
//! keeps refusing.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::index::Index;
use gx_front::lower::mech::kw3::cascade_given;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, Zone};
use gx_ir::flow::Cond;

/// Real commander giving cascade twice to colourless spells of mana value 7 or more from hand.
const TWICE: &str = "ec726c54-987b-48ed-8ffa-ec73a5e35333";
/// Real creature giving cascade once to enchantment spells from hand.
const ONCE: &str = "9ceac4c6-e62e-4445-852c-b2c621e4a83b";
/// Real creature giving cascade to instants and sorceries from hand.
const SPELLS: &str = "2cbccc46-bdef-4dfb-90a4-0278c5c8488a";
/// Real creature giving cascade to spells of mana value 6 or more, from anywhere.
const ANYWHERE: &str = "eca32dcd-6845-433e-a631-ed1f0ee78f25";
/// Real creature giving cascade to the first spell cast from exile each turn.
const NTH: &str = "a450ef56-8511-43e0-bdca-0c25f54ba338";

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn rule_text(abilities: usize, extra: &str) -> String {
    let term = r#"{"kind":"Term","args":{"family":"SpellEffect","form":"Cascade","operands":[]}}"#;
    let terms = vec![term; abilities].join(",");
    format!(
        r#"{{"kind":"Static","args":{{"affected":{{"Players":{YOU}}},"kind":"Ordinary","changes":[{{"kind":"PlayerRule","args":{{"SpellsHaveAbilities":{{"abilities":{{"kind":"List","args":[{terms}]}},"from":"Hand","nth_each_turn":null,"spells":{{"args":"Enchantment","kind":"CardType"}}{extra}}}}}}}]}}}}"#
    )
}

#[test]
fn a_static_giving_cascade_is_one_cast_trigger_for_each_instance() {
    for n in [1usize, 2] {
        let abs = cascade_given::abilities(&v(&rule_text(n, "")))
            .expect("taken")
            .expect("lowers");
        assert_eq!(abs.len(), n);
        for a in &abs {
            let Ability::Triggered { event, body } = a else {
                panic!("a triggered ability");
            };
            assert!(
                matches!(event, TriggerEvent::CastGiven { spells, .. } if !matches!(spells, Filter::SameObject(_)))
            );
            assert_eq!(
                body.effects.first(),
                Some(&Effect::Intervening(Cond::OnEvent(Box::new(
                    Cond::SpellCastFrom(Zone::Hand)
                ))))
            );
            // The cap reads the event's spell, never the permanent that gives it.
            let text = format!("{body:?}");
            assert!(
                text.contains("EventSubject") && !text.contains("Source"),
                "{text}"
            );
        }
    }
}

/// CR 702.60a, 702.60b: a ripple term is one cast trigger that reads the event's spell; one without a
/// fixed number is not taken.
#[test]
fn ripple_given_to_spells_is_a_cast_trigger_of_the_spell() {
    let four = r#""Ripple","operands":[{"kind":"Number","args":{"kind":"Constant","args":4}}]"#;
    let text = rule_text(1, "").replace(r#""Cascade","operands":[]"#, four);
    let abs = cascade_given::abilities(&v(&text)).expect("taken");
    let abs = format!("{:?}", abs.expect("lowers"));
    assert!(
        abs.contains("RevealTops") && abs.contains("SharesNameWith(EventSubject)"),
        "{abs}"
    );
    let bare = rule_text(1, "").replace("Cascade", "Ripple");
    assert!(cascade_given::abilities(&v(&bare)).is_none());
}

#[test]
fn another_ability_given_to_spells_keeps_refusing() {
    let other = rule_text(1, "").replace("Cascade", "Convoke");
    assert!(cascade_given::abilities(&v(&other)).is_none());
    // A count of casts beside a zone is refused: which casts it counts is not said twice.
    let nth = rule_text(1, "").replace(
        r#""nth_each_turn":null"#,
        r#""nth_each_turn":{"kind":"Constant","args":1}"#,
    );
    assert!(matches!(
        cascade_given::abilities(&v(&nth)),
        Some(Err(why)) if why == "shape:nth spell from a zone"
    ));
}

/// CR 603.2, 603.4: the first spell of a turn that has cascade is the row's count of the turn's casts.
#[test]
fn cascade_given_to_the_nth_spell_of_a_turn_counts_the_casts() {
    let nth = |n: i64| {
        rule_text(1, "")
            .replace(r#""from":"Hand""#, r#""from":null"#)
            .replace(
                r#""nth_each_turn":null"#,
                &format!(r#""nth_each_turn":{{"kind":"Constant","args":{n}}}"#),
            )
    };
    let abs = cascade_given::abilities(&v(&nth(2)))
        .expect("taken")
        .expect("lowers");
    let [Ability::Triggered { event, .. }] = abs.as_slice() else {
        panic!("one trigger: {abs:?}");
    };
    assert!(
        matches!(event, TriggerEvent::NthEachTurn(given, 2) if matches!(**given, TriggerEvent::CastGiven { .. }))
    );
    assert!(matches!(
        cascade_given::abilities(&v(&nth(0))),
        Some(Err(_))
    ));
}

#[test]
fn the_real_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("cascade_given: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let lowered = |oid: &str| {
        ix.lower_one(oid)
            .expect("lower_one succeeds")
            .map(|l| l.card.abilities)
    };
    let casts = |abs: &[Ability]| {
        abs.iter()
            .filter(|a| {
                matches!(a, Ability::Triggered { event: TriggerEvent::CastGiven { .. }, body }
                    if body.effects.first() == Some(&Effect::Intervening(Cond::OnEvent(
                        Box::new(Cond::SpellCastFrom(Zone::Hand))))))
            })
            .count()
    };
    for (oid, n) in [(TWICE, 2), (ONCE, 1), (SPELLS, 1)] {
        let abs = lowered(oid).expect("lowers");
        assert_eq!(casts(&abs), n, "{oid}: {abs:?}");
    }
    let abs = lowered(ANYWHERE).expect("lowers");
    assert!(abs.iter().any(|a| matches!(
        a,
        Ability::Triggered {
            event: TriggerEvent::CastGiven { .. },
            ..
        }
    )));
    // The first cast of the turn from exile: the zone is in the count and is the trigger's condition.
    let abs = lowered(NTH).expect("lowers");
    let from = Effect::Intervening(Cond::OnEvent(Box::new(Cond::SpellCastFrom(Zone::Exile))));
    assert!(abs.iter().any(|a| matches!(
        a,
        Ability::Triggered { event: TriggerEvent::NthEachTurn(given, 1), body }
            if body.effects.first() == Some(&from)
                && matches!(&**given, TriggerEvent::CastGiven { spells: Filter::CastFrom(Zone::Exile), .. })
    )));
}

/// Real creature giving cascade to the Sliver spells its controller casts.
const GRANT_CASCADE: &str = "55e4d4b2-1bd8-4c29-a21a-c014a974b715";
/// Real creature giving cascade to commander spells its controller casts.
const GRANT_CASCADE_COMMANDER: &str = "1b3d7411-7a25-4353-83c0-d09525a4fa08";
/// Real creature giving storm to instant and sorcery spells its controller casts.
const GRANT_STORM: &str = "258f5045-3aa7-4b95-a15f-3172577294a8";

/// "Sliver spells you cast have cascade" (CR 702.85a, 113.10): one cast trigger of the spell that
/// reads the event's spell, on the casts of its controller, with the static's own filter less the
/// zoneless "you cast it". Storm gets the copy of the event's spell.
#[test]
fn a_static_granting_cascade_or_storm_to_spells_is_a_cast_trigger() {
    let Some(dir) = ogram::default_dir() else {
        println!("cascade_given: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for (oid, text) in [
        (GRANT_CASCADE, "RevealUntilRest"),
        (GRANT_CASCADE_COMMANDER, "RevealUntilRest"),
        (GRANT_STORM, "CopySpell"),
    ] {
        let abs = ix
            .lower_one(oid)
            .expect("lower_one")
            .expect("lowers")
            .card
            .abilities;
        let given: Vec<_> = abs
            .iter()
            .filter_map(|a| match a {
                Ability::Triggered {
                    event: TriggerEvent::CastGiven { players, spells },
                    body,
                } => Some((players, spells, body)),
                _ => None,
            })
            .collect();
        assert_eq!(given.len(), 1, "{oid}: {abs:?}");
        let (players, spells, body) = given[0];
        assert_eq!(format!("{players:?}"), "One(You)", "{oid}");
        assert!(
            !matches!(spells, Filter::Any),
            "{oid}: the static's filter is kept"
        );
        let b = format!("{body:?}");
        assert!(
            b.contains(text) && b.contains("EventSubject") && !b.contains("Source"),
            "{oid}: {b}"
        );
    }
}

/// `ChangeSpell` of `subject` with `changes`.
fn spell_effect(subject: &str, changes: &str) -> Result<Effect, String> {
    let a = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ChangeSpell","args":{{"changes":[{changes}],"subject":{subject}}}}}}}}}]}}}}}}"#
    );
    match gx_front::lower::ability::ability(&v(&a))? {
        Ability::Spell(b) => Ok(b.effects.into_iter().next().expect("one effect")),
        other => panic!("a spell: {other:?}"),
    }
}

fn next(player: &str) -> String {
    format!(
        r#"{{"Next":{{"from_hand":false,"player":{{"kind":"{player}"}},"spells":{{"args":"Creature","kind":"CardType"}},"this_turn":true}}}}"#
    )
}

fn mechanic(m: &str) -> String {
    format!(
        r#"{{"kind":"GrantAbility","args":{{"kind":"Mechanic","args":{{"amount":null,"cost":null,"filter":null,"mechanic":"{m}"}}}}}}"#
    )
}

/// CR 603.7b, 702.85a, 702.40a: the next spell's cascade or storm is one delayed trigger.
#[test]
fn the_next_spells_cascade_is_a_delayed_trigger_that_fires_once() {
    for m in ["Cascade", "Storm"] {
        let e = spell_effect(&next("AbilityController"), &mechanic(m)).expect("lowers");
        let Effect::DelayedTrigger(d) = e else {
            panic!("a delayed trigger: {e:?}");
        };
        assert!(
            d.once && matches!(d.event, TriggerEvent::CastGiven { .. }),
            "{m}"
        );
    }
    assert_eq!(
        spell_effect(&next("DefendingPlayer"), &mechanic("Storm")).err(),
        Some("shape:next spell of another player".into())
    );
    let keyword = r#"{"kind":"GrantKeyword","args":{"kind":"Haste"}}"#;
    assert_eq!(
        spell_effect(&next("AbilityController"), keyword).err(),
        Some("shape:next spell cast".into())
    );
}

/// CR 400.7a, 611.2a: what one spell is given is an effect on that spell alone, with no end
/// unless one is said.
#[test]
fn a_change_of_one_spell_is_an_effect_on_that_spell() {
    use gx_ir::filter::{ObjRef, ObjSet};
    use gx_ir::{continuous::Duration, effect::Recipient};
    let one = r#"{"One":{"kind":"EventSubject"}}"#;
    let haste = r#"{"kind":"GrantKeyword","args":{"kind":"Haste"}}"#;
    let until =
        format!(r#"{{"kind":"Continuing","args":{{"changes":[{haste}],"until":"EndOfTurn"}}}}"#);
    for (c, ends) in [(haste, Duration::Indefinite), (&until, Duration::EndOfTurn)] {
        let e = spell_effect(one, c).expect("lowers");
        let Effect::Continuous(x) = e else {
            panic!("a continuous effect: {e:?}");
        };
        assert_eq!(x.duration, ends);
        assert_eq!(
            x.on,
            Recipient::Objects(ObjSet::One(ObjRef::EventSubject)),
            "the spell, not the event's group"
        );
    }
}

/// CR 614.1c, 614.12, 702.44a: a spell given more counters to enter with, or sunburst, is one
/// effect on that spell; an amount that could change before it enters is not read.
#[test]
fn counters_given_to_a_spell_are_an_effect_on_that_spell() {
    use gx_ir::effect::Counter;
    use gx_ir::filter::ObjRef;
    use gx_ir::value::Value as Num;
    let one = r#"{"One":{"kind":"EventSubject"}}"#;
    let given = |kind: &str, amount: &str| {
        let c = format!(
            r#"{{"kind":"EntersWithCounters","args":{{"amount":{amount},"kind":{kind}}}}}"#
        );
        spell_effect(one, &c)
    };
    let plus = r#"{"PowerToughness":[1,1]}"#;
    let two = r#"{"args":2,"kind":"Constant"}"#;
    assert_eq!(
        given(plus, two),
        Ok(Effect::SpellEntersWith(
            ObjRef::EventSubject,
            Counter::PlusOne,
            Num::Fixed(2)
        ))
    );
    let hand = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Hand"}}}}}"#;
    assert_eq!(
        given(plus, hand).err(),
        Some("shape:spell enters with".into())
    );
    let Ok(Effect::SpellEntersWith(o, Counter::Charge, n)) =
        spell_effect(one, &mechanic("Sunburst"))
    else {
        panic!("sunburst lowers");
    };
    assert_eq!(o, ObjRef::EventSubject);
    assert!(format!("{n:?}").contains("ManaSpentColours"), "{n:?}");
}

/// CR 702.85a: "spells you cast this turn have cascade" hears your casts; another caster refuses.
#[test]
fn cascade_given_this_turn_is_of_your_casts_alone() {
    let cast = |who: &str| {
        v(&format!(
            r#"{{"kind":"Cast","args":{{"by":{{"kind":"{who}","args":{{"kind":"AbilityController"}}}},"from":{{"Players":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"zone":"Hand"}}}}}}}}"#
        ))
    };
    let give = gx_front::lower::mech::kw3::cast_grant::cascade_this_turn;
    let got = give(&cast("One"));
    assert!(matches!(got, Ok(Effect::DelayedTrigger(_))), "{got:?}");
    assert_eq!(
        give(&cast("OpponentsOf")).err().map(|e| e.to_string()),
        Some("shape:cascade caster".into())
    );
}
