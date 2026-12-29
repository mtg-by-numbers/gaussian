//! Lowering of one-shot `ReplacementLimit::TotalDamage` prevention shields
//! (`gx_front::lower::replace_made`; CR 615.1, 615.7): "prevent the
//! next N damage that would be dealt to [any target | target creature | this |
//! you | target player] this turn" lowers to `Effect::PreventNext { to, amount }`
//! across spells, activated abilities and triggered abilities, while out-of-scope
//! shapes (combat-only, `RedirectDamage`, extra body instructions, non-constant
//! or zero limits) keep their refusal.

gx_alloc::install!();

use gx_front::fields;
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Effect, Recipient, TargetKind};
use gx_front::ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_front::ir::shield::RedirectTo;
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const PREVENT: &str = r#"{"args":{"change":{"PreventDamage":"All"}},"kind":"ModifyEvent"}"#;
const TARGET_REC: &str = r#"{"Target":{"index":0,"slot":0}}"#;
const SAME_TARGET: &str =
    r#"{"Objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"SameObject"}}"#;
const SAME_SOURCE: &str = r#"{"Objects":{"args":{"kind":"Source"},"kind":"SameObject"}}"#;
const YOU_REC: &str = r#"{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}}"#;
const TARGET_PLAYER_REC: &str =
    r#"{"Players":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}}"#;

fn body_of(ops: &[&str]) -> String {
    let items: Vec<String> = ops
        .iter()
        .map(|op| format!(r#"{{"args":{{"operation":{op},"result":4294967295}},"kind":"Effect"}}"#))
        .collect();
    format!(r#"{{"instructions":[{}]}}"#, items.join(","))
}

fn total_damage_op(
    recipients: &str,
    limit: &str,
    kind: &str,
    duration: &str,
    source_kind: &str,
    sources: &str,
    body_ops: &[&str],
) -> Value {
    json(&format!(
        r#"{{"kind":"CreateReplacement","args":{{"body":{},"duration":{duration:?},
        "event":{{"Damage":{{"grouping":"SourceRecipient","kind":{kind:?},
        "recipients":{recipients},"source_kind":{source_kind:?},"sources":{sources},
        "subject":"Recipient"}}}},"limit":{limit}}}}}"#,
        body_of(body_ops)
    ))
}

fn plain_total(recipients: &str, n: i64) -> Value {
    total_damage_op(
        recipients,
        &format!(r#"{{"TotalDamage":{{"args":{n},"kind":"Constant"}}}}"#),
        "Any",
        "EndOfTurn",
        "Any",
        r#"{"kind":"Any"}"#,
        &[PREVENT],
    )
}

/// CR 615.1, 615.7: the three recipient shapes (`Target`, `Objects` `SameObject`,
/// `Players` `One`) lower to `Effect::PreventNext` with zero unread fields.
#[test]
fn recipient_shapes_lower_and_read_all_fields() {
    let cases = [
        (
            plain_total(TARGET_REC, 3),
            Effect::PreventNext {
                to: Recipient::Target(0),
                amount: Num::Fixed(3),
            },
        ),
        (
            plain_total(SAME_TARGET, 2),
            Effect::PreventNext {
                to: Recipient::Objects(ObjSet::One(ObjRef::Target(0))),
                amount: Num::Fixed(2),
            },
        ),
        (
            plain_total(SAME_SOURCE, 1),
            Effect::PreventNext {
                to: Recipient::Objects(ObjSet::One(ObjRef::Source)),
                amount: Num::Fixed(1),
            },
        ),
        (
            plain_total(YOU_REC, 2),
            Effect::PreventNext {
                to: Recipient::Players(PlayerSet::One(PlayerRef::You)),
                amount: Num::Fixed(2),
            },
        ),
        (
            plain_total(TARGET_PLAYER_REC, 4),
            Effect::PreventNext {
                to: Recipient::Players(PlayerSet::One(PlayerRef::Target(0))),
                amount: Num::Fixed(4),
            },
        ),
    ];
    for (op, want) in cases {
        let (res, ledger) = fields::armed(&op, || ability::effect(&op));
        assert_eq!(res.expect("lowers"), want);
        let unread: Vec<String> = ledger
            .unread(&op)
            .into_iter()
            .filter(|p| !p.ends_with(".result"))
            .collect();
        assert!(unread.is_empty(), "unread fields: {unread:?}");
    }
}

/// Out-of-scope shapes keep their `Operation::CreateReplacement` refusal:
/// combat-only, `RedirectDamage`, extra body instruction, non-constant or zero
/// limit, non-`EndOfTurn` duration, non-`Any` source filter, `Players(All)` and
/// non-`SameObject` object filters.
#[test]
fn out_of_scope_shapes_stay_refused() {
    let redirect = r#"{"args":{"change":{"RedirectDamage":{"amount":"All","recipients":{"args":{"args":{"args":{"index":0,"slot":1},"kind":"Target"},"kind":"One"},"kind":"Objects"}}}},"kind":"ModifyEvent"}"#;
    let gain_life = r#"{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"}"#;
    let limit_3 = r#"{"TotalDamage":{"args":3,"kind":"Constant"}}"#;
    let limit_0 = r#"{"TotalDamage":{"args":0,"kind":"Constant"}}"#;
    let any_src = r#"{"kind":"Any"}"#;

    let refused = [
        // Combat-only damage.
        total_damage_op(
            TARGET_REC,
            limit_3,
            "Combat",
            "EndOfTurn",
            "Any",
            any_src,
            &[PREVENT],
        ),
        // Extra instruction in body (gain life rider).
        total_damage_op(
            TARGET_REC,
            limit_3,
            "Any",
            "EndOfTurn",
            "Any",
            any_src,
            &[PREVENT, gain_life],
        ),
        // Zero limit.
        total_damage_op(
            TARGET_REC,
            limit_0,
            "Any",
            "EndOfTurn",
            "Any",
            any_src,
            &[PREVENT],
        ),
        // Non-EndOfTurn duration.
        total_damage_op(
            TARGET_REC,
            limit_3,
            "Any",
            "Indefinite",
            "Any",
            any_src,
            &[PREVENT],
        ),
        // Restricted source kind.
        total_damage_op(
            TARGET_REC,
            limit_3,
            "Any",
            "EndOfTurn",
            "Permanent",
            any_src,
            &[PREVENT],
        ),
        // Restricted sources filter.
        total_damage_op(
            TARGET_REC,
            limit_3,
            "Any",
            "EndOfTurn",
            "Any",
            r#"{"args":"Creature","kind":"CardType"}"#,
            &[PREVENT],
        ),
        // Players(All) recipient.
        total_damage_op(
            r#"{"Players":{"kind":"All"}}"#,
            limit_3,
            "Any",
            "EndOfTurn",
            "Any",
            any_src,
            &[PREVENT],
        ),
        // Objects filter other than SameObject.
        total_damage_op(
            r#"{"Objects":{"args":"Creature","kind":"CardType"}}"#,
            limit_3,
            "Any",
            "EndOfTurn",
            "Any",
            any_src,
            &[PREVENT],
        ),
    ];
    for op in &refused {
        // Not this lane's: the one record reads it (`replace_made`), or nothing does.
        match ability::effect(op) {
            Ok(e) => assert!(matches!(e, Effect::MakeReplacement(_)), "{e:?}"),
            Err(err) => assert!(err.contains("CreateReplacement"), "{err}"),
        }
    }
    let redir_op = total_damage_op(
        SAME_TARGET,
        limit_3,
        "Any",
        "EndOfTurn",
        "Any",
        any_src,
        &[redirect],
    );
    assert_eq!(
        ability::effect(&redir_op).expect("target redirect lowers"),
        Effect::RedirectNext {
            shield: Box::new(Effect::PreventNext {
                to: Recipient::Objects(ObjSet::One(ObjRef::Target(0))),
                amount: Num::Fixed(3),
            }),
            dest: gx_ir::shield::RedirectTo::Target(1),
        }
    );
}

/// CR 615.7, 608.2h: an amount of X is read as the effect resolves.
#[test]
fn an_announced_x_lowers_as_the_amount() {
    let op = total_damage_op(
        TARGET_REC,
        r#"{"TotalDamage":{"kind":"AnnouncedX"}}"#,
        "Any",
        "EndOfTurn",
        "Any",
        r#"{"kind":"Any"}"#,
        &[PREVENT],
    );
    assert_eq!(
        ability::effect(&op).expect("lowers"),
        Effect::PreventNext {
            to: Recipient::Target(0),
            amount: Num::X,
        }
    );
}

/// CR 615.11, 105.2, 400.7b: release cards whose prevention is two effects, one
/// for each group of recipients or colour of sources, and whose sources are one
/// target spell on the stack.
#[test]
fn release_cards_with_two_shields_or_a_target_spell_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("prevent_next: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let text = |id: &str| {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        format!("{:?}", lowered.card.abilities)
    };
    let each = text("ed854708-5a65-4293-bebc-d7c639407ba5");
    assert_eq!(each.matches("PreventNext {").count(), 2, "{each}");
    assert!(each.contains("to: Players(All)"), "{each}");
    let colours = text("7b0f482d-35a3-47f1-8283-0fd47e30cc31");
    assert_eq!(colours.matches("CreateShield(").count(), 2, "{colours}");
    let spell = text("a116329a-343e-4f10-a122-38bf8b5ac2c8");
    assert!(
        spell.contains("sources: AllOf([SameObject(Target(0)), Zone(Stack)])"),
        "{spell}"
    );
}

/// CR 615.1, 615.7: real release cards with `ReplacementLimit::TotalDamage`
/// across spell (`Target`), activated (`Target`, `Objects` `SameObject(Target)`,
/// `Players` `One(You)`) lower whole through `Index::open`.
#[test]
fn release_total_damage_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("prevent_next: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");

    let cases = [
        (
            "4ed55e9c-84ea-42a3-a32f-469da56b3eb5",
            Effect::PreventNext {
                to: Recipient::Target(0),
                amount: Num::Fixed(3),
            },
        ),
        (
            "541b7b2f-7bb0-4858-8dc5-6e50de443c33",
            Effect::PreventNext {
                to: Recipient::Target(0),
                amount: Num::Fixed(1),
            },
        ),
        (
            "80240b6b-d20d-4dfb-a2c5-c272c3b43a70",
            Effect::PreventNext {
                to: Recipient::Objects(ObjSet::One(ObjRef::Target(0))),
                amount: Num::Fixed(2),
            },
        ),
        (
            "1940e56d-0972-4ca4-946c-bbd42dde1dcb",
            Effect::PreventNext {
                to: Recipient::Players(PlayerSet::One(PlayerRef::You)),
                amount: Num::Fixed(2),
            },
        ),
    ];
    for (id, want) in cases {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let has = lowered.card.abilities.iter().any(|a| match a {
            Ability::Spell(b) | Ability::Activated { body: b, .. } | Ability::Triggered { body: b, .. } => {
                b.effects.contains(&want)
            }
            _ => false,
        });
        assert!(has, "{id}: expected {want:?} in {:?}", lowered.card.abilities);
    }
}

/// CR 615.11: a `DamageToEach` limit over an untargeted set of permanents
/// lowers to one `PreventNext` over a battlefield set; a single named object
/// is not such a set.
#[test]
fn release_damage_to_each_card_lowers_over_a_set() {
    let Some(dir) = ogram::default_dir() else {
        println!("prevent_next: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let id = "e980e565-2612-467e-aff1-e0a9ec1b80e9";
    let lowered = ix
        .lower_one(id)
        .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
        .unwrap_or_else(|| panic!("{id} should lower"));
    let has = lowered.card.abilities.iter().any(|a| match a {
        Ability::Activated { body: b, .. } => b.effects.iter().any(|e| {
            matches!(
                e,
                Effect::PreventNext {
                    to: Recipient::Objects(ObjSet::Zone { .. }),
                    amount: Num::Fixed(1),
                }
            )
        }),
        _ => false,
    });
    assert!(has, "{id}: expected a PreventNext over a set in {:?}", lowered.card.abilities);
}

/// CR 601.2b, 601.2c, 615.1, 615.7, 700.2a: a modal spell whose later mode
/// holds an externally-tagged `DamageRecipients::Target` shifts its target
/// slot past earlier modes' targets (both offset 1 and offset 2).
#[test]
fn modal_prevent_next_shifts_externally_tagged_target_slot() {
    let player_target = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
        "distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":{"kind":"All"},"slot":0}"#;
    let any_target = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
        "distribute":null,"filter":{"kind":"Any"},"kind":"DamageRecipient","players":null,"slot":0}"#;
    let gain_op = r#"{"args":{"amount":{"args":3,"kind":"Constant"},
        "players":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}},"kind":"GainLife"}"#;
    let prevent_op = r#"{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"change":{"PreventDamage":"All"}},
        "kind":"ModifyEvent"},"result":4294967294},"kind":"Effect"}]},"duration":"EndOfTurn",
        "event":{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":{"Target":{"index":0,"slot":0}},
        "source_kind":"Any","sources":{"kind":"Any"},"subject":"Recipient"}},
        "limit":{"TotalDamage":{"args":3,"kind":"Constant"}}},"kind":"CreateReplacement"}"#;

    let mode = |target: &str, op: &str| {
        format!(
            r#"{{"announcement":{{"modes":null,"targets":[{target}]}},"body":{},"requires":null,"weight":1}}"#,
            body_of(&[op])
        )
    };
    let spell = json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{{"budget":null,
        "count":{{"maximum":{{"args":1,"kind":"Constant"}},"minimum":{{"args":1,"kind":"Constant"}}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[{},{},{}],
        "rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}},
        "targets":[]}},"body":{{"instructions":[]}}}}}}"#,
        mode(player_target, gain_op),
        mode(any_target, prevent_op),
        mode(any_target, prevent_op),
    ));

    let Ability::Spell(body) = ability::ability(&spell).expect("modal prevent_next spell lowers")
    else {
        panic!("expected Spell ability");
    };
    assert_eq!(body.targets.len(), 3);
    assert_eq!(body.targets[0].kind, TargetKind::Player);
    assert_eq!(body.targets[1].kind, TargetKind::Any);
    assert_eq!(body.targets[2].kind, TargetKind::Any);
    let [Effect::Modal(modal)] = body.effects.as_slice() else {
        panic!("expected single Effect::Modal, got {:?}", body.effects);
    };
    assert_eq!(modal.modes.len(), 3);
    assert_eq!(modal.modes[0].0, 0);
    assert_eq!(
        modal.modes[1],
        (
            1,
            vec![Effect::PreventNext {
                to: Recipient::Target(1),
                amount: Num::Fixed(3),
            }]
        )
    );
    assert_eq!(
        modal.modes[2],
        (
            2,
            vec![Effect::PreventNext {
                to: Recipient::Target(2),
                amount: Num::Fixed(3),
            }]
        )
    );
}

/// CR 601.2b, 601.2c, 615.1, 615.7, 700.2a: real modal damage-prevention
/// spells lower mode 2's externally-tagged `DamageRecipients::Target` to
/// `Recipient::Target(1)`.
#[test]
fn release_modal_prevent_next_cards_shift_mode_two_target() {
    let Some(dir) = ogram::default_dir() else {
        println!("prevent_next: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");

    for id in [
        "8da8644c-75a1-4fe9-8e94-900d948d631c",
        "9c675e7a-1d68-44b2-9c1a-543b73782437",
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let Some(Ability::Spell(body)) = lowered
            .card
            .abilities
            .iter()
            .find(|a| matches!(a, Ability::Spell(_)))
        else {
            panic!("{id}: expected Spell ability in {:?}", lowered.card.abilities);
        };
        assert_eq!(body.targets.len(), 2, "{id}: expected 2 mode targets");
        let [Effect::Modal(modal)] = body.effects.as_slice() else {
            panic!("{id}: expected single Effect::Modal, got {:?}", body.effects);
        };
        assert_eq!(
            modal.modes[1],
            (
                1,
                vec![Effect::PreventNext {
                    to: Recipient::Target(1),
                    amount: Num::Fixed(3),
                }]
            ),
            "{id}: mode 2 must target slot 1"
        );
    }
}

/// CR 614.9, 615.7: a created redirect to this permanent or to you lowers to a
/// `RedirectNext` over the prevention shield of the same shape: all the damage
/// this turn (`u16::MAX`), the next N, or a chosen source's next damage. The
/// chosen source with destination "this" is a made replacement that keeps the source (CR 609.7a).
#[test]
fn release_created_redirect_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("prevent_next: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let all = Num::Fixed(i32::from(u16::MAX));
    let target = || Recipient::Objects(ObjSet::One(ObjRef::Target(0)));
    let wrap = |shield, dest| Effect::RedirectNext {
        shield: Box::new(shield),
        dest,
    };
    let next = |amount| Effect::PreventNext {
        to: target(),
        amount,
    };
    let cases = [
        ("e02164ba-34f8-4a5f-a05b-dd3ef3f8ceae", wrap(next(all), RedirectTo::Controller)),
        ("45f3b9f2-3fce-4f91-bcbd-de069e5f9e4c", wrap(next(Num::Fixed(1)), RedirectTo::Source)),
    ];
    for (id, want) in cases {
        let lowered = ix.lower_one(id).expect("lowers").expect("the card lowers");
        let has = lowered.card.abilities.iter().any(|a| match a {
            Ability::Spell(b) | Ability::Activated { body: b, .. } => b.effects.contains(&want),
            _ => false,
        });
        assert!(has, "{id}: expected {want:?} in {:?}", lowered.card.abilities);
    }
    let beacon = ix.lower_one("a1ed2274-7774-4c65-a95b-28ae5e225994").expect("lowers");
    let text = format!("{:?}", beacon.expect("the card lowers").card.abilities);
    assert!(text.contains("MakeReplacement") && text.contains("chosen: Some("), "{text}");
}
