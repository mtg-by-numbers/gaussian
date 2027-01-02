//! A delayed trigger that acts on one object the creating ability made known:
//! the object a move of a target made (`Result`), or the new object the
//! creating trigger's subject became (`EventDestination`, the query for it).
//! The trigger holds that object as the creating ability resolves and its body
//! reads the held set (CR 603.7c, 400.7). Any other outer reference, two
//! different ones, and a named event subject keep `shape:delayed return`.
//! Invented shapes only.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::library::{Chosen, Library};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}: {s}"))
}

const PLAIN: &str = r#"{"controller": null, "counters": [], "states": [], "tapped": false}"#;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const ANY: &str = r#"{"kind":"All"}"#;

/// Another creature's move from the battlefield to a graveyard.
const OTHER_DIES: &str = r#"{"ZoneChange":{"from":"Battlefield",
    "objects":{"kind":"CardType","args":"Creature"},"to":"Graveyard"}}"#;
/// The source's own move to the graveyard.
const DIES: &str = r#"{"ZoneChange":{"from":"Battlefield",
    "objects":{"kind":"SameObject","args":{"kind":"Source"}},"to":"Graveyard"}}"#;

const DEST: &str = r#"{"kind":"EventDestination"}"#;
const QUERY: &str = r#"{"kind":"Query","args":{"index":0,"objects":{"kind":"InZone","args":{
    "objects":{"kind":"One","args":{"kind":"EventDestination"}},"zone":"Graveyard"}}}}"#;

fn result(r: u32) -> String {
    format!(r#"{{"kind":"Result","args":{{"index":0,"phase":"After","result":{r}}}}}"#)
}

/// A move of `of` (an object reference) to the battlefield.
fn put(of: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Move","args":{{
        "destination":{{"Battlefield":{{"arrival":{PLAIN},"controller":"Owner"}}}},
        "objects":{{"kind":"One","args":{of}}},"qualifiers":[]}}}}}}}}"#
    )
}

/// "At the beginning of `players` next end step": a delayed trigger of `ins`.
fn delayed(players: &str, ins: &[String]) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"CreateDelayedTrigger","args":{{
        "body":{{"instructions":[{}]}},
        "event":{{"Turn":{{"players":{players},"point":"EndStepBegins"}}}},
        "expires":null,"intervening_if":null,"start":"Immediately"}}}}}}}}"#,
        ins.join(",")
    )
}

/// A trigger on `event` whose body is `ins`.
fn triggered(event: &str, ins: &[String]) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":null,"limits":{{}},
        "announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{}]}},"event":{event}}}}}"#,
        ins.join(",")
    ))
}

fn held(a: Result<Ability, String>) -> Result<(Option<ObjSet>, Vec<Effect>), String> {
    let Ability::Triggered { body, .. } = a? else {
        return Err("not a trigger".into());
    };
    match body.effects.as_slice() {
        [Effect::DelayedTrigger(d)] => Ok((d.hold.clone(), d.body.effects.clone())),
        other => Err(format!("{other:?}")),
    }
}

fn of_trigger(event: &str, ref_: &str, players: &str) -> Result<(Option<ObjSet>, Vec<Effect>), String> {
    held(ability::ability(&triggered(event, &[delayed(players, &[put(ref_)])])))
}

fn is_held_move(body: &[Effect]) -> bool {
    let [Effect::Library(l)] = body else {
        return false;
    };
    matches!(&**l, Library::Put { from: Chosen::Set(ObjSet::Held), .. })
}

/// CR 603.7c, 400.7: "when another creature dies, return that card at the
/// next end step": the card it became is held, by the query and by the bare
/// reference alike.
#[test]
fn another_objects_new_card_is_held() {
    for r in [DEST, QUERY] {
        let (hold, body) = of_trigger(OTHER_DIES, r, ANY).expect("lowers");
        assert_eq!(hold, Some(ObjSet::One(ObjRef::EventDestination)), "{r}");
        assert!(is_held_move(&body), "{body:?}");
    }
}

/// CR 603.7c, 603.7d: the source's own death holds its new card too, at the
/// creating player's own end step.
#[test]
fn the_sources_own_new_card_is_held() {
    for r in [DEST, QUERY] {
        let (hold, body) = of_trigger(DIES, r, YOU).expect("lowers");
        assert_eq!(hold, Some(ObjSet::One(ObjRef::EventDestination)), "{r}");
        assert!(is_held_move(&body), "{body:?}");
    }
}

/// CR 400.7: the same references of an event that makes no new object findable
/// (an upkeep, a move to a hand) keep their refusal.
#[test]
fn a_reference_with_no_new_object_refuses() {
    let upkeep = r#"{"Turn":{"players":{"kind":"All"},"point":"UpkeepBegins"}}"#;
    let to_hand = r#"{"ZoneChange":{"from":"Battlefield",
        "objects":{"kind":"CardType","args":"Creature"},"to":"Hand"}}"#;
    for ev in [upkeep, to_hand] {
        let got = of_trigger(ev, DEST, ANY);
        assert!(got.is_err(), "{ev}: {got:?}");
    }
}

/// CR 603.7c, 608.2h: the event subject itself ("it" of the creating trigger, not
/// the object it became) is held as it is when the trigger resolves.
#[test]
fn the_event_subject_is_held() {
    let (hold, body) = of_trigger(OTHER_DIES, r#"{"kind":"EventSubject"}"#, ANY).expect("lowers");
    assert_eq!(hold, Some(ObjSet::One(ObjRef::EventSubject)));
    assert!(is_held_move(&body), "{body:?}");
}

/// CR 603.7c: two different outer references in one body refuse.
#[test]
fn two_different_references_refuse() {
    let body = [put(DEST), put(&result(0))];
    let got = held(ability::ability(&triggered(OTHER_DIES, &[delayed(ANY, &body)])));
    assert!(got.is_err(), "{got:?}");
}

/// "Exile target creature (result 0), ... at the next end step return that card":
/// a spell of one or two targets, each moved to exile.
fn spell(two: bool, ins: &[String]) -> Value {
    let target = |slot: u32| {
        format!(
            r#"{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},
            "distribute":null,"filter":{{"args":"Creature","kind":"CardType"}},
            "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":{slot}}}"#
        )
    };
    let exile = |slot: u32| {
        format!(
            r#"{{"kind":"Effect","args":{{"result":{slot},"operation":{{"kind":"Move","args":{{
            "destination":{{"Exile":{{"arrival":{{"counters":[],"states":[]}},"visibility":"FaceUp"}}}},
            "objects":{{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":{slot}}}}}}},
            "qualifiers":[]}}}}}}}}"#
        )
    };
    let mut targets = vec![target(0)];
    let mut all = vec![exile(0)];
    if two {
        targets.push(target(1));
        all.push(exile(1));
    }
    all.extend(ins.iter().cloned());
    json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{}]}},
        "body":{{"instructions":[{}]}}}}}}"#,
        targets.join(","),
        all.join(",")
    ))
}

fn spell_hold(two: bool, ins: &[String]) -> Result<(Option<ObjSet>, Vec<Effect>), String> {
    match ability::ability(&spell(two, ins))? {
        Ability::Spell(body) => match body.effects.as_slice() {
            [_, Effect::DelayedTrigger(d)] | [_, _, Effect::DelayedTrigger(d)] => {
                Ok((d.hold.clone(), d.body.effects.clone()))
            }
            other => Err(format!("{other:?}")),
        },
        _ => Err("not a spell".into()),
    }
}

/// CR 603.7c, 400.7: the object a move of a target made is held, with the
/// target the move named (not target 0 whatever the result names).
#[test]
fn the_object_a_move_made_is_held() {
    let (hold, body) = spell_hold(true, &[delayed(YOU, &[put(&result(1))])]).expect("lowers");
    assert_eq!(hold, Some(ObjSet::One(ObjRef::TargetBecame(1))));
    assert!(is_held_move(&body), "{body:?}");
    let (hold, _) = spell_hold(false, &[delayed(ANY, &[put(&result(0))])]).expect("lowers");
    assert_eq!(hold, Some(ObjSet::One(ObjRef::TargetBecame(0))));
}

/// CR 400.7: a result of no earlier move, two different results, and the event
/// destination of a spell (no event) refuse.
#[test]
fn a_result_or_destination_left_unresolved_refuses() {
    let none = spell_hold(false, &[delayed(ANY, &[put(&result(7))])]);
    assert!(none.is_err(), "{none:?}");
    let two = spell_hold(true, &[delayed(ANY, &[put(&result(0)), put(&result(1))])]);
    assert!(two.is_err(), "{two:?}");
    let dest = spell_hold(false, &[delayed(ANY, &[put(DEST)])]);
    assert!(dest.is_err(), "{dest:?}");
}

/// An intervening "if" (CR 603.4): "at least one creature is on the battlefield".
const IF_CREATURE: &str = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{
    "kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Permanent",
    "scope":{"Shared":"Battlefield"}}}},"test":{"kind":"Compare","args":{
    "comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#;

/// A trigger on `event` with the intervening "if" `cond` and a body of `ins`.
fn triggered_if(event: &str, cond: &str, ins: &[String]) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":{cond},"limits":{{}},
        "announcement":{{"modes":null,"targets":[{TARGET}]}},
        "body":{{"instructions":[{}]}},"event":{event}}}}}"#,
        ins.join(",")
    ))
}

const TARGET: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
    "distribute":null,"filter":{"args":"Creature","kind":"CardType"},
    "kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;

/// "Exile target creature (result 0)" as a trigger's first instruction.
fn exile_target() -> String {
    r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Move","args":{
    "destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},
    "objects":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}},
    "qualifiers":[]}}}}"#
        .to_owned()
}

/// "Return the exiled card" at the next end step, under its owner's control.
fn return_exiled() -> String {
    r#"{"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"CreateDelayedTrigger","args":{
    "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Move","args":{
        "destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},
            "controller":"Owner"}},
        "objects":{"kind":"InZone","args":{"zone":"Exile","objects":{"kind":"Transition","args":{
            "phase":"After","result":0}}}},"qualifiers":[]}}}}]},
    "event":{"Turn":{"players":{"kind":"All"},"point":"EndStepBegins"}},
    "expires":null,"intervening_if":null,"start":"Immediately"}}}}"#
        .to_owned()
}

/// CR 603.4, 603.7c: the intervening "if" is the body's first effect, so the
/// exile the delayed return names is effect 1, not 0.
#[test]
fn an_intervening_if_shifts_the_exile_index() {
    let ev = r#"{"ZoneChange":{"from":null,"objects":{"kind":"SameObject","args":{"kind":"Source"}},"to":"Battlefield"}}"#;
    let a = triggered_if(ev, IF_CREATURE, &[exile_target(), return_exiled()]);
    let Ok(Ability::Triggered { body, .. }) = ability::ability(&a) else {
        panic!("lowers");
    };
    assert!(matches!(body.effects.as_slice(), [
        Effect::Intervening(_),
        Effect::Move(..),
        Effect::ReturnAtNextEndStep { set: ObjSet::Moved(1), under_owner: true },
    ]), "{:?}", body.effects);
}

/// CR 603.4, 603.7c, 400.7: "when a creature dies, if a creature is on the
/// battlefield, return that card at the next end step" holds the new card.
#[test]
fn an_intervening_if_does_not_stop_the_held_card() {
    let a = triggered_if(OTHER_DIES, IF_CREATURE, &[delayed(ANY, &[put(QUERY)])]);
    let Ok(Ability::Triggered { body, .. }) = ability::ability(&a) else {
        panic!("lowers");
    };
    let [Effect::Intervening(_), Effect::DelayedTrigger(d)] = body.effects.as_slice() else {
        panic!("{:?}", body.effects);
    };
    assert_eq!(d.hold, Some(ObjSet::One(ObjRef::EventDestination)));
    assert!(is_held_move(&d.body.effects), "{:?}", d.body.effects);
}

/// "Exile the top X cards of your library. You may play them until your next end step. At the
/// beginning of your next end step, deal 2 damage to each opponent for each of those cards still
/// exiled" (CR 603.7a, 603.7c, 400.7, 608.2c): the exile and its permission are the impulse lane's
/// one effect, and the delayed trigger holds what that effect took (`ObjSet::Moved(0)`), counting
/// the cards it still holds.
#[test]
fn a_delayed_trigger_that_counts_the_impulse_cards_holds_them() {
    let cards = r#"{"kind":"Zone","args":{"kind":"Card","scope":{"Shared":"Exile"},"filter":{"kind":"InSet","args":{"kind":"Transition","args":{"phase":"After","result":0}}}}}"#;
    let exile = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Move","args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"qualifiers":[],"objects":{"kind":"Take","args":{"count":{"kind":"Constant","args":2},"from":"Top","objects":{"kind":"Zone","args":{"kind":"Card","filter":{"kind":"Any"},"scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}}}}}}"#.to_owned();
    let permit = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Players":{YOU}}},"duration":{{"UntilNext":{{"players":{YOU},"point":"EndStepBegins"}}}},"evaluation":"LiveObjects","source":{{"kind":"Source"}},"changes":[{{"kind":"PlayerRule","args":{{"PlayPermission":{{"action":"Either","cards":{cards},"cast_effects":null,"counter_payment":null,"filter":{{"kind":"Any"}},"origins":["Exile"],"terms":null}}}}}}]}}}}}}}}"#
    );
    let damage = r#"{"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"DealDamage","args":{"additional":[],"preventable":true,"rider":null,"source":{"kind":"Source"},"recipients":{"kind":"Players","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}},"amount":{"kind":"Multiply","args":[{"kind":"Constant","args":2},{"kind":"CountObjects","args":{"kind":"Transition","args":{"phase":"After","result":0}}}]}}}}}"#.to_owned();
    let when = r#"{"ZoneChange":{"from":null,"objects":{"kind":"SameObject","args":{"kind":"Source"}},"to":"Battlefield"}}"#;
    let (hold, effects) = held_second(ability::ability(&triggered(
        when,
        &[exile, permit, delayed(YOU, &[damage])],
    )))
    .expect("lowers");
    assert_eq!(hold, Some(ObjSet::Moved(0)));
    assert_eq!(effects.len(), 1, "{effects:?}");
}

/// The delayed trigger of the body's second effect (the first is the impulse exile).
fn held_second(a: Result<Ability, String>) -> Result<(Option<ObjSet>, Vec<Effect>), String> {
    let Ability::Triggered { body, .. } = a? else {
        return Err("not a trigger".into());
    };
    match body.effects.as_slice() {
        [Effect::Library(_), Effect::DelayedTrigger(d)] => Ok((d.hold.clone(), d.body.effects.clone())),
        other => Err(format!("{other:?}")),
    }
}

/// An Aura's host leaving to a graveyard.
const HOST_DIES: &str = r#"{"ZoneChange":{"from":"Battlefield",
    "objects":{"kind":"SameObject","args":{"kind":"AttachedTo","args":{"kind":"Source"}}},"to":"Graveyard"}}"#;
const AURA_CARD: &str = r#"{"kind":"AuraAfterEnchantedLeft","args":{
    "aura":{"kind":"Source"},"host":{"kind":"EventSubject"}}}"#;

/// CR 603.7c, 400.7, 704.5m: "when enchanted creature dies, return this card at the
/// next end step" holds the card the Aura became, read as the host's trigger resolves.
#[test]
fn the_card_an_aura_became_is_held() {
    let (hold, body) = of_trigger(HOST_DIES, AURA_CARD, ANY).expect("lowers");
    assert_eq!(hold, Some(ObjSet::One(ObjRef::SourceBecame)));
    assert!(is_held_move(&body), "{body:?}");
}

/// The Aura's own card is the only one read that way: another host reference refuses.
#[test]
fn an_aura_read_for_another_host_refuses() {
    let other = AURA_CARD.replace("EventSubject", "Source");
    let got = of_trigger(HOST_DIES, &other, ANY);
    assert!(got.is_err(), "{got:?}");
}

/// "Populate; ... sacrifice it at the next end step": the token the populate
/// made is the one the delayed trigger holds, by its result, as a token creation's.
#[test]
fn the_token_a_populate_made_is_held() {
    let populate = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Keyword","args":{
        "action":{"Populate":{"times":null}},"actor":{"kind":"One","args":{"kind":"AbilityController"}}}}}}"#;
    let created = r#"{"kind":"Created","args":0}"#;
    let sacrifice = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Sacrifice","args":{{
        "choose":null,"objects":{created},"players":{YOU}}}}}}}}}"#
    );
    let delayed = delayed(ANY, &[sacrifice]);
    let a = ability::ability(&triggered(
        r#"{"Turn":{"players":{"kind":"All"},"point":"CombatBegins"}}"#,
        &[populate.to_owned(), delayed],
    ))
    .expect("lowers");
    let Ability::Triggered { body, .. } = a else {
        panic!("not a trigger");
    };
    let Some(Effect::DelayedTrigger(d)) = body.effects.last() else {
        panic!("{:?}", body.effects);
    };
    assert!(matches!(d.hold, Some(ObjSet::Created(_))), "{:?}", d.hold);
    assert!(d.once, "{d:?}");
}

/// CR 700.2a, 603.7a, 603.7c: a modal option with an exile and delayed return
/// lowers its own mode body (both plain next-end-step return and held arrival).
#[test]
fn a_modal_option_exile_and_delayed_return_lowers() {
    let opt = |ret: &str| {
        format!(
            r#"{{"announcement":{{"modes":null,"targets":[{TARGET}]}},"body":{{"instructions":[{},{ret}]}},"requires":null,"weight":1}}"#,
            exile_target()
        )
    };
    let ret_you = delayed(
        ANY,
        &[r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Move","args":{
            "destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},
            "controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"kind":"InZone","args":{"objects":
            {"kind":"Transition","args":{"phase":"After","result":0}},"zone":"Exile"}},"qualifiers":[]}}}}"#
            .to_owned()],
    );
    let spell = parse(
        format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{{"budget":null,
        "count":{{"maximum":{{"kind":"Constant","args":1}},"minimum":{{"kind":"Constant","args":1}}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[{},{}],
        "rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}},
        "targets":[]}},"body":{{"instructions":[]}}}}}}"#,
        opt(&return_exiled()),
        opt(&ret_you)
    )
    .as_bytes())
    .expect("json");
    let Ability::Spell(body) = ability::ability(&spell).expect("modal exile+return lowers") else {
        panic!("not a spell");
    };
    let [Effect::Modal(m)] = body.effects.as_slice() else {
        panic!("{:?}", body.effects);
    };
    assert!(matches!(
        m.modes[0].1.as_slice(),
        [Effect::Move(..), Effect::ReturnAtNextEndStep { set: ObjSet::Moved(0), under_owner: true }]
    ), "{:?}", m.modes[0].1);
    assert!(matches!(
        m.modes[1].1.as_slice(),
        [Effect::Move(..), Effect::DelayedTrigger(d)] if d.hold == Some(ObjSet::Moved(0))
    ), "{:?}", m.modes[1].1);
}

/// CR 603.7c, 400.7, 608.2c: a search put onto the battlefield followed by a
/// delayed trigger on `Result(After)` holds that moved set, and a graveyard-to-
/// battlefield `Move` followed by a delayed sacrifice on `Transition(After)`
/// holds the entered permanents as `Created`.
#[test]
fn search_put_and_zone_put_delayed_triggers_hold_what_entered() {
    let search = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Search","args":{
        "also":[],"choices":[{"constraints":[],"count":{"UpTo":{"kind":"Constant","args":1}},
        "filter":{"kind":"CardType","args":"Creature"}}],"either":false,
        "library_owner":{"kind":"AbilityController"},"outside":false,
        "searcher":{"kind":"AbilityController"},"top":null}}}}"#;
    let put_sel = r#"{"kind":"Effect","args":{"result":1,"operation":{"kind":"Move","args":{
        "destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},
        "controller":{"Player":{"kind":"AbilityController"}}}},
        "objects":{"kind":"Selected","args":0},"qualifiers":[]}}}}"#;
    let exile_found = delayed(
        ANY,
        &[r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Move","args":{
            "destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},
            "objects":{"kind":"One","args":{"kind":"Result","args":{"index":0,"phase":"After","result":1}}},
            "qualifiers":[]}}}}"#
            .to_owned()],
    );
    let spell = parse(
        format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{search},{put_sel},{exile_found}]}}}}}}"#
    )
    .as_bytes())
    .expect("json");
    let Ability::Spell(body) = ability::ability(&spell).expect("search+put+delayed lowers") else {
        panic!("not a spell");
    };
    let Some(Effect::DelayedTrigger(d)) = body.effects.last() else {
        panic!("{:?}", body.effects);
    };
    assert_eq!(d.hold, Some(ObjSet::Moved(1)), "{:?}", body.effects);

    let put_gy = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Move","args":{
        "destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},
        "controller":{"Player":{"kind":"AbilityController"}}}},
        "objects":{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Card",
        "scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}},
        "qualifiers":[]}}}}"#;
    let sac_entered = delayed(
        ANY,
        &[format!(
            r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Sacrifice","args":{{
            "choose":null,"objects":{{"kind":"Transition","args":{{"phase":"After","result":0}}}},
            "players":{YOU}}}}}}}}}"#
        )],
    );
    let spell2 = parse(
        format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{put_gy},{sac_entered}]}}}}}}"#
    )
    .as_bytes())
    .expect("json");
    let Ability::Spell(body2) = ability::ability(&spell2).expect("zone put+delayed lowers") else {
        panic!("not a spell");
    };
    let Some(Effect::DelayedTrigger(d2)) = body2.effects.last() else {
        panic!("{:?}", body2.effects);
    };
    assert_eq!(d2.hold, Some(ObjSet::Created(0)), "{:?}", body2.effects);
}

/// The top card of the library exiled face down with result 0.
const EXILE_TOP: &str = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Move","args":{
    "destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceDown"}},
    "objects":{"kind":"Take","args":{"count":{"kind":"Constant","args":1},"from":"Top",
    "objects":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{
    "players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}},"qualifiers":[]}}}}"#;

/// CR 603.7c, 400.7: what a move of the top card made is kept under an id of its own, and the
/// delayed trigger holds that set. "It" of a move of two cards names no one object and refuses.
#[test]
fn the_kept_set_of_a_move_of_one_card_is_held() {
    let body = |top: &str| {
        let ins = [top.to_owned(), delayed(YOU, &[put(&result(0))])];
        match ability::ability(&triggered(OTHER_DIES, &ins))? {
            Ability::Triggered { body, .. } => Ok::<_, String>(body.effects),
            other => Err(format!("{other:?}")),
        }
    };
    let got = body(EXILE_TOP).expect("lowers");
    let [Effect::Kept(id, _), Effect::DelayedTrigger(d)] = got.as_slice() else {
        panic!("{got:?}");
    };
    assert_eq!(d.hold, Some(ObjSet::Moved(*id)));
    assert!(is_held_move(&d.body.effects), "{d:?}");
    // CR 603.4: "if it was not played, put it into the graveyard" is a condition of the trigger.
    let unplayed = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Move","args":{{"destination":{{
        "OwnersGraveyard":{{"counters":[],"states":[]}}}},"objects":{{"kind":"InZone","args":{{
        "objects":{{"kind":"One","args":{}}},"zone":"Exile"}}}},"qualifiers":[]}}}}}}}}"#,
        result(0)
    );
    let ins = |last: &str| [EXILE_TOP.to_owned(), delayed(ANY, &[last.to_owned()])];
    let to_hand = unplayed.replace("OwnersGraveyard", "OwnersHand");
    let asks = |last: &str| match ability::ability(&triggered(OTHER_DIES, &ins(last))) {
        Ok(Ability::Triggered { body, .. }) => match body.effects.last() {
            Some(Effect::DelayedTrigger(d)) => matches!(d.body.effects[0], Effect::Intervening(_)),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    assert!(asks(&unplayed) && !asks(&to_hand));
    let two = EXILE_TOP.replace(r#""kind":"Constant","args":1"#, r#""kind":"Constant","args":2"#);
    assert_ne!(two, EXILE_TOP);
    let refused = body(&two);
    assert!(refused.is_err(), "{refused:?}");
}

/// CR 603.7c: "when you lose control of that permanent, unattach it": the trigger follows the
/// target, and its body names the event's object. A body that names another target refuses.
#[test]
fn the_followed_target_is_the_events_object_in_the_body() {
    let lose = |slot: u32| {
        format!(
            r#"{{"kind":"Effect","args":{{"result":4294967292,"operation":{{"kind":"CreateDelayedTrigger","args":{{
            "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967293,"operation":{{"kind":"Keyword",
            "args":{{"action":{{"Unattach":{{"object":{{"kind":"Target","args":{{"index":0,"slot":{slot}}}}}}}}},
            "actor":{YOU}}}}}}}}}]}},"event":{{"Player":{{"event":"LosesControl","objects":{{"kind":"SameObject",
            "args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}},"players":{YOU}}}}},
            "expires":null,"intervening_if":null,"start":"Immediately"}}}}}}}}"#
        )
    };
    let of = |slot| match ability::ability(&spell(true, &[lose(slot)]))? {
        Ability::Spell(body) => Ok::<_, String>(body.effects),
        other => Err(format!("{other:?}")),
    };
    let got = of(0).expect("lowers");
    let Some(Effect::DelayedTrigger(d)) = got.last() else {
        panic!("{got:?}");
    };
    assert_eq!((d.subject, &d.hold), (Some(gx_ir::ability::Followed::Target(0)), &None));
    let text = format!("{:?}", d.body.effects);
    assert!(text.contains("Event") && !text.contains("Target("), "{text}");
    let other = of(1);
    assert!(other.is_err(), "{other:?}");
}
