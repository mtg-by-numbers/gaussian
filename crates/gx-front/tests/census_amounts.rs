//! The census's unread effect amounts (#6229 slice 3, `gx_front::fields`): an
//! ability a lane lowers from a rewritten copy (a "this way" count marked with
//! its effect index, a pair of a choice and its act merged, a mode's target
//! slots shifted, a colour choice named per list) reads the original's members
//! through the copy, so a compiled card's amount is read, not dropped. Each
//! shape here lowers with no member left unread; the equip check refuses an
//! attach whose result a later step could read (CR 702.6a, 608.2c). Needs no
//! card data.

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, mech};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
const LIMITS: &str = r#""intervening_if":null,"limits":{"per_turn":null,"total":null}"#;
const ENTERS: &str = r#"{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}}"#;

/// An `Effect` instruction of `op` with result id `r`.
fn effect(op: &str, r: u64) -> String {
    format!(r#"{{"args":{{"operation":{op},"result":{r}}},"kind":"Effect"}}"#)
}

/// `CountObjects` of what the instruction with result `r` moved, as it was before.
fn moved(r: u64) -> String {
    format!(r#"{{"args":{{"args":{{"phase":"Before","result":{r}}},"kind":"Transition"}},"kind":"CountObjects"}}"#)
}

/// A spell of the instructions `ins` with no targets.
fn spell(ins: &[String]) -> Value {
    json(&format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}"#,
        ins.join(",")
    ))
}

/// A trigger on the source entering, of the instructions `ins`.
fn on_enter(ins: &[String]) -> Value {
    json(&format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}},"event":{ENTERS},{LIMITS}}},"kind":"Triggered"}}"#,
        ins.join(",")
    ))
}

/// `a` lowers (by the mechanic family first, as the face lowering asks it), and
/// its ledger names no member unread.
fn reads_all(a: &Value) {
    let (res, ledger) = fields::armed(a, || lower(a));
    let lowered = res.unwrap_or_else(|e| panic!("lowers: {e}"));
    let unread = ledger.unread(a);
    assert!(unread.is_empty(), "unread {unread:?} in {lowered:?}");
}

fn lower(a: &Value) -> Result<gx_front::ir::ability::Ability, String> {
    mech::ability(a).unwrap_or_else(|| ability::ability(a))
}

/// CR 608.2c: a draw counted by the cards an earlier move of the hand moved, the
/// count marked with the mover's effect index (`m1_thisway`).
#[test]
fn a_count_of_what_a_move_moved_is_read() {
    let hand = format!(
        r#"{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{YOU},"zone":"Hand"}}}}}},"kind":"Zone"}}"#
    );
    let shuffle = r#"{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":"Shuffled"}}"#;
    let mv = format!(
        r#"{{"args":{{"destination":{shuffle},"objects":{hand},"qualifiers":[]}},"kind":"Move"}}"#
    );
    let draw = format!(r#"{{"args":{{"amount":{},"players":{YOU}}},"kind":"Draw"}}"#, moved(0));
    reads_all(&spell(&[effect(&mv, 0), effect(&draw, 4_294_967_295)]));
}

/// CR 608.2d, 608.2c: a pick of any number of untapped permanents, their tap, and a
/// life gain twice the count tapped: the pair merged and its count bound (`m1p_choose`).
#[test]
fn a_count_of_what_a_chosen_tap_tapped_is_read() {
    let forests = format!(
        r#"{{"args":{{"filter":{{"args":[{{"args":"Forest","kind":"Subtype"}},{{"args":{YOU},"kind":"ControlledBy"}},{{"args":{{"kind":"Tapped"}},"kind":"Not"}}],"kind":"AllOf"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}}"#
    );
    let choose = format!(
        r#"{{"args":{{"constraints":[],"count":"AnyNumber","objects":{forests},"player":{{"kind":"AbilityController"}}}},"kind":"ChooseObjects"}}"#
    );
    let tap = r#"{"args":{"objects":{"args":0,"kind":"Selected"},"tapped":true},"kind":"SetTapped"}"#;
    let gain = format!(
        r#"{{"args":{{"amount":{{"args":[{{"args":2,"kind":"Constant"}},{}],"kind":"Multiply"}},"players":{YOU}}},"kind":"GainLife"}}"#,
        moved(1)
    );
    reads_all(&on_enter(&[effect(&choose, 0), effect(tap, 1), effect(&gain, 4_294_967_295)]));
}

/// CR 608.2d, 608.2c: a pick of any number of hand cards, their discard, and a draw of
/// the count discarded plus one.
#[test]
fn a_count_of_what_a_chosen_discard_discarded_is_read() {
    let hand = format!(
        r#"{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{YOU},"zone":"Hand"}}}}}},"kind":"Zone"}}"#
    );
    let choose = format!(
        r#"{{"args":{{"constraints":[],"count":"AnyNumber","objects":{hand},"player":{{"kind":"AbilityController"}}}},"kind":"ChooseObjects"}}"#
    );
    let discard = r#"{"args":{"objects":{"args":0,"kind":"Selected"}},"kind":"DiscardObjects"}"#;
    let draw = format!(
        r#"{{"args":{{"amount":{{"args":[{},{{"args":1,"kind":"Constant"}}],"kind":"Add"}},"players":{YOU}}},"kind":"Draw"}}"#,
        moved(1)
    );
    reads_all(&spell(&[effect(&choose, 0), effect(discard, 1), effect(&draw, 4_294_967_295)]));
}

/// CR 700.2, 601.2c: a second mode's target slots shift past the first mode's;
/// its life loss by its target's toughness (CR 608.2h) is read.
#[test]
fn a_shifted_modes_amount_is_read() {
    let target = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;
    let one = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    let destroy = format!(r#"{{"args":{{"objects":{one},"regeneration":true}},"kind":"Destroy"}}"#);
    let lose = format!(
        r#"{{"args":{{"amount":{{"args":{{"information":"CurrentOrLastKnown","object":{{"args":{{"index":0,"slot":0}},"kind":"Target"}},"property":"Toughness"}},"kind":"ObjectProperty"}},"players":{YOU}}},"kind":"LoseLife"}}"#
    );
    let mode = |ins: &[String]| {
        format!(
            r#"{{"announcement":{{"modes":null,"targets":[{target}]}},"body":{{"instructions":[{}]}},"requires":null,"weight":1}}"#,
            ins.join(",")
        )
    };
    let modes = format!(
        r#"{{"budget":null,"count":{{"maximum":{{"args":1,"kind":"Constant"}},"minimum":{{"args":1,"kind":"Constant"}}}},"mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},"options":[{},{}],"rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}}"#,
        mode(&[effect(&destroy, 4_294_967_295)]),
        mode(&[effect(&destroy, 4_294_967_294), effect(&lose, 4_294_967_293)]),
    );
    let a = json(&format!(
        r#"{{"args":{{"announcement":{{"modes":{modes},"targets":[]}},"body":{{"instructions":[]}}}},"kind":"Spell"}}"#
    ));
    reads_all(&a);
}

/// CR 608.2d, 105.1: a colour chosen on resolution and a life gain counted by the
/// permanents of it, lowered as one list per colour (`sb_colour`).
#[test]
fn a_count_of_the_chosen_colour_is_read() {
    let choose = format!(
        r#"{{"args":{{"choosers":{YOU},"kind":"Color","terms":{{"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"except":[],"options":[{{"args":{{"family":"ChoosableColor","form":"AnyColor","operands":[]}},"kind":"Term"}}],"ordered":false,"random":false,"secret":false,"unchosen":false}}}},"kind":"ChooseValue"}}"#
    );
    let gain = format!(
        r#"{{"args":{{"amount":{{"args":{{"args":{{"filter":{{"args":"Color","kind":"Chosen"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}},"kind":"CountObjects"}},"players":{YOU}}},"kind":"GainLife"}}"#
    );
    reads_all(&spell(&[effect(&choose, 4_294_967_295), effect(&gain, 4_294_967_294)]));
}

/// An equip ability whose one attach has result id `r`.
fn equip(r: u64) -> Value {
    let target = format!(
        r#"{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"args":[{{"args":"Creature","kind":"CardType"}},{{"args":{YOU},"kind":"ControlledBy"}}],"kind":"AllOf"}},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}"#
    );
    let attach = r#"{"args":{"attachments":{"args":{"kind":"Source"},"kind":"One"},"host":{"args":{"index":0,"slot":0},"kind":"Target"}},"kind":"Attach"}"#;
    json(&format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[{target}]}},"body":{{"instructions":[{}]}},"cost":{{"parts":[{{"Mana":[{{"Generic":3}}]}}]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":true}},"origin":"Equip"}},"kind":"Activated"}}"#,
        effect(attach, r)
    ))
}

/// CR 702.6a: equip attaches the source and nothing reads what it did: its result id
/// is read, the one no later step names; an id another step could name refuses.
#[test]
fn an_equips_result_is_read_and_a_named_one_refuses() {
    reads_all(&equip(4_294_967_295));
    let named = equip(0);
    let (res, _) = fields::armed(&named, || lower(&named));
    assert_eq!(res, Err("engine:equip variant".to_owned()));
}
