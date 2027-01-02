//! A copy of a spell or ability on the stack lowers from the card data (CR 707.10,
//! 707.10c, 112.2): `CopyOnStack` of a target, the source or the triggering
//! spell (`EventSubject`), new targets "May" be chosen or kept the "Same", one
//! to three copies or a lowered count expression, by one player. Every other
//! shape refuses by name.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::effect::{CopySpell, CopySpellTo, CopyTo, Effect};
use gx_ir::filter::{ObjRef, PlayerRef};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

fn face_rec(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(card_json),
    }
}

/// An instant with one spell target and the one `operation`.
fn spell(operation: &str) -> String {
    format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],
        "mana_cost":[{{"Generic":1}}],"power_toughness":null}},
        "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[
        {{"chooser":null,"constraints":[],"count":{{"Exactly":{{"kind":"Constant","args":1}}}},
        "distribute":null,"filter":{{"kind":"Any"}},"kind":{{"Object":{{"kind":"Spell","zones":["Stack"]}}}},
        "players":null,"slot":0}}]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,
        "operation":{operation}}}}}]}}}}}}]}}"#
    )
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const TARGET: &str = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
const SOURCE: &str = r#"{"kind":"Source"}"#;
const ONE: &str = r#"{"kind":"Constant","args":1}"#;

/// A `CopyOnStack` with every member given.
fn copy(actor: &str, object: &str, targets: &str, times: &str, exceptions: &str) -> String {
    format!(
        r#"{{"kind":"CopyOnStack","args":{{"actor":{actor},"card":null,"exceptions":{exceptions},
        "object":{object},"targets":"{targets}","times":{times}}}}}"#
    )
}

fn effects(sample: &str) -> Vec<Effect> {
    let card = lower::lower(&face_rec(sample)).expect("the sample lowers");
    let [Ability::Spell(body)] = card.abilities.as_slice() else {
        panic!("one spell: {:?}", card.abilities);
    };
    body.effects.clone()
}

fn refusal(operation: &str) -> String {
    lower::lower(&face_rec(&spell(operation))).unwrap_err()
}

fn copy_of(spell: ObjRef, controller: PlayerRef, n: i32) -> Effect {
    Effect::CopySpell(Box::new(CopySpell {
        spell,
        controller,
        times: Num::Fixed(n),
        retarget: true,
        except: gx_ir::tokens::CopyExcept::default(),
    }))
}

/// CR 707.10c: copy a target spell, new targets may be chosen.
#[test]
fn a_target_spell_is_copied_with_new_targets() {
    let op = copy(YOU, TARGET, "May", ONE, "[]");
    assert_eq!(
        effects(&spell(&op)),
        vec![copy_of(ObjRef::Target(0), PlayerRef::You, 1)]
    );
}

/// CR 707.10, 112.2: the source itself, three times, for the target's controller.
#[test]
fn the_source_is_copied_for_another_player() {
    let who = format!(r#"{{"kind":"One","args":{{"kind":"ControllerOf","args":{TARGET}}}}}"#);
    let op = copy(&who, SOURCE, "May", r#"{"kind":"Constant","args":3}"#, "[]");
    let by = PlayerRef::ControllerOf(ObjRef::Target(0));
    assert_eq!(effects(&spell(&op)), vec![copy_of(ObjRef::Source, by, 3)]);
}

/// CR 707.10, 608.2h: the triggering spell (`EventSubject`), same targets, and
/// a counted expression (times your commander was cast from the command zone).
#[test]
fn event_subject_same_targets_and_counted_times_lower() {
    let ev = r#"{"kind":"EventSubject"}"#;
    let cmdr = r#"{"kind":"EventHistory","args":{"event":{"Filtered":{"condition":
        {"kind":"WasCastFrom","args":{"object":{"kind":"EventSubject"},"zone":"Command"}},
        "event":{"Spell":{"event":"Cast","players":{"kind":"One","args":{"kind":"AbilityController"}},
        "spells":{"kind":"State","args":"Commander"}}}}},"measure":"Occurrences","window":"ThisGame"}}"#;
    let op = copy(YOU, ev, "Same", cmdr, "[]");
    assert_eq!(
        effects(&spell(&op)),
        vec![Effect::CopySpell(Box::new(CopySpell {
            spell: ObjRef::EventSubject,
            controller: PlayerRef::You,
            times: Num::Expr(Box::new(Expr::CommanderCasts(PlayerRef::You))),
            retarget: false,
            except: gx_ir::tokens::CopyExcept::default(),
        }))]
    );
}

/// A `CopyOnStack` of the target spell with the raw `targets` member.
fn copy_to(targets: &str, times: &str) -> String {
    format!(
        r#"{{"kind":"CopyOnStack","args":{{"actor":{YOU},"card":null,"exceptions":[],
        "object":{TARGET},"targets":{targets},"times":{times}}}}}"#
    )
}

/// CR 707.10d, 707.10e: a copy that targets a named object, or one for each member of a
/// set, is one effect that asks nothing; any other count refuses.
#[test]
fn each_and_to_lower_to_one_effect_that_asks_nothing() {
    let to = copy_to(&format!(r#"{{"To":{{"kind":"One","args":{SOURCE}}}}}"#), ONE);
    let one = CopyTo::One(ObjRef::Source);
    let want = |to| {
        vec![Effect::CopySpellTo(Box::new(CopySpellTo {
            spell: ObjRef::Target(0),
            controller: PlayerRef::You,
            to,
        }))]
    };
    assert_eq!(effects(&spell(&to)), want(one));
    let set = r#"{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},
        "kind":"Permanent","scope":{"Shared":"Battlefield"}}}"#;
    let each = copy_to(&format!(r#"{{"Each":{set}}}"#), ONE);
    let got = effects(&spell(&each));
    let [Effect::CopySpellTo(x)] = got.as_slice() else {
        panic!("one copy effect");
    };
    assert!(matches!(x.to, CopyTo::Each(_)), "{:?}", x.to);
    let two = copy_to(&format!(r#"{{"Each":{set}}}"#), r#"{"kind":"Constant","args":2}"#);
    assert!(lower::lower(&face_rec(&spell(&two))).unwrap_err().contains("copy spell times"));
}

/// CR 707.9, 707.10: the exceptions are those a token copy has, read by the same reader; one it
/// does not know keeps its name, and a copy that takes its target has none.
#[test]
fn a_copy_with_an_exception_lowers_and_one_that_takes_its_target_refuses() {
    let plain = |targets: &str| copy(YOU, TARGET, targets, ONE, r#"[{"args":["Legendary"],"kind":"RemoveSupertypes"}]"#);
    let got = effects(&spell(&plain("May")));
    let [Effect::CopySpell(x)] = got.as_slice() else {
        panic!("one copy effect: {got:?}");
    };
    let want = gx_ir::tokens::CopyExcept {
        remove_supertypes: vec![gx_ir::filter::Supertype::Legendary],
        ..Default::default()
    };
    assert_eq!((&x.except, x.retarget), (&want, true));
    let to = copy_to(&format!(r#"{{"To":{{"kind":"One","args":{SOURCE}}}}}"#), ONE);
    let to = to.replace(r#""exceptions":[]"#, r#""exceptions":[{"args":["Legendary"],"kind":"RemoveSupertypes"}]"#);
    assert_eq!(refusal(&to), "shape:copy spell exceptions");
}

/// CR 107.3a, 707.10: as many copies as the X that was announced.
#[test]
fn an_announced_x_is_the_number_of_copies() {
    let got = effects(&spell(&copy(YOU, TARGET, "May", r#"{"kind":"AnnouncedX"}"#, "[]")));
    let [Effect::CopySpell(x)] = got.as_slice() else {
        panic!("one copy effect: {got:?}");
    };
    assert_eq!((&x.times, x.retarget), (&Num::X, true));
}

/// Every other shape refuses by name.
#[test]
fn other_shapes_refuse_by_name() {
    let bad = |t: &str| format!(r#"{{"kind":"Constant","args":{t}}}"#);
    let no = r#"{"kind":"All"}"#;
    let cases = [
        (copy(YOU, r#"{"kind":"EventStackObject"}"#, "May", ONE, "[]"), "object"),
        (copy(YOU, TARGET, "May", &bad("4"), "[]"), "times"),
        (copy(YOU, TARGET, "Each", ONE, "[]"), "targets"),
        (copy(no, TARGET, "May", ONE, "[]"), "actor"),
    ];
    for (op, what) in cases {
        assert_eq!(refusal(&op), format!("shape:copy spell {what}"), "{op}");
    }
}

/// A `Retarget` with every member given.
fn retarget(actor: &str, object: &str, targets: &str, suppress: &str) -> String {
    format!(
        r#"{{"kind":"Retarget","args":{{"actor":{actor},"object":{object},
        "suppress_triggers":{suppress},"targets":"{targets}"}}}}"#
    )
}

/// CR 115.7: "change the target" and "choose new targets" of the target spell
/// are one `ChangeTargets`; the source itself too.
#[test]
fn a_retarget_lowers_to_a_change_of_the_spells_targets() {
    let must = retarget(YOU, TARGET, "Must", "null");
    assert_eq!(
        effects(&spell(&must)),
        vec![Effect::MustChangeTarget(ObjRef::Target(0))]
    );
    let may = retarget(YOU, TARGET, "May", "null");
    assert_eq!(
        effects(&spell(&may)),
        vec![Effect::ChangeTargets(ObjRef::Target(0))]
    );
    let op = retarget(YOU, SOURCE, "May", "null");
    assert_eq!(
        effects(&spell(&op)),
        vec![Effect::ChangeTargets(ObjRef::Source)]
    );
    let that = retarget(YOU, r#"{"kind":"EventSubject"}"#, "May", "null");
    assert_eq!(
        effects(&spell(&that)),
        vec![Effect::ChangeTargets(ObjRef::EventSubject)]
    );
}

/// Another actor, another rule for the new target and a trigger suppression refuse by name.
#[test]
fn other_retargets_refuse_by_name() {
    let other = r#"{"kind":"One","args":{"kind":"Opponent"}}"#;
    let want = |op: String, shape: &str| {
        let r = refusal(&op);
        assert!(r.contains(shape), "{r}");
    };
    want(retarget(other, TARGET, "Must", "null"), "shape:retarget actor");
    want(retarget(YOU, TARGET, "Same", "null"), "shape:retarget targets");
    want(retarget(YOU, TARGET, "Must", r#"{"kind":"Any"}"#), "shape:retarget suppress");
}
