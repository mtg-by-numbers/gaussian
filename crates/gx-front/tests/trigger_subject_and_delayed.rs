//! Synthetic lowering tests for trigger event subjects, single-object
//! sacrifices, plain next-end-step delayed triggers, and self-leaves queries
//! (CR 400.7, 603.2, 603.7, 603.10a, 701.21a).

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Step, TriggerEvent};
use gx_front::ir::effect::{Destination, Effect, Recipient};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::json::parse;
use gx_front::lower::ability::ability;

const ATT: &str = r#"{"kind":"SameObject","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}"#;
const CTL: &str = r#"{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"EventSubject"}}}"#;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const END: &str = r#"{"Turn":{"players":{"kind":"All"},"point":"EndStepBegins"}}"#;
const LIM: &str = r#"{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}"#;

fn lower(s: &str) -> Result<Ability, String> {
    ability(&parse(s.as_bytes()).expect("JSON"))
}

fn trig(ev: &str, ii: &str, tgts: &str, ins: &str) -> String {
    format!(
        r#"{{"kind":"Triggered","args":{{"event":{ev},"intervening_if":{ii},"limits":{{"per_turn":null,"total":null}},"announcement":{{"modes":null,"targets":[{tgts}]}},"body":{{"instructions":[{ins}]}}}}}}"#
    )
}

fn act(ins: &str) -> String {
    format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary","cost":{{"parts":["TapSymbol"]}},"limits":{LIM},"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{ins}]}}}}}}"#
    )
}

fn eff(op: &str) -> String {
    format!(r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{op}}}}}"#)
}

#[test]
fn object_trigger_event_subject_and_leaves_if() {
    let lose = eff(&format!(
        r#"{{"kind":"LoseLife","args":{{"amount":{{"kind":"Constant","args":2}},"players":{CTL}}}}}"#
    ));
    for ev_k in ["BecomesTapped", "Blocks"] {
        let ev = format!(r#"{{"Object":{{"event":"{ev_k}","objects":{ATT}}}}}"#);
        let Ability::Triggered { body, .. } = lower(&trig(&ev, "null", "", &lose)).unwrap() else {
            panic!()
        };
        assert!(matches!(
            body.effects.as_slice(),
            [Effect::LoseLife(
                PlayerSet::One(PlayerRef::ControllerOf(ObjRef::EventSubject)),
                _
            )]
        ));
    }
    let dmg_ev = format!(
        r#"{{"Damage":{{"grouping":"Recipient","kind":"Any","source_kind":"Any","sources":{{"kind":"Any"}},"subject":"Recipient","recipients":{{"Objects":{ATT}}}}}}}"#
    );
    let dmg_op = eff(&format!(
        r#"{{"kind":"DealDamage","args":{{"additional":[],"preventable":true,"rider":null,"source":{{"kind":"Source"}},"amount":{{"kind":"EventAmount"}},"recipients":{{"kind":"Players","args":{CTL}}}}}}}"#
    ));
    assert!(
        matches!(lower(&trig(&dmg_ev, "null", "", &dmg_op)).unwrap(), Ability::Triggered { body, .. } if matches!(body.effects.as_slice(), [Effect::Damage { to: Recipient::Players(PlayerSet::One(PlayerRef::ControllerOf(ObjRef::EventSubject))), .. }]))
    );
    let p_ev = format!(
        r#"{{"Damage":{{"grouping":"SourceRecipient","kind":"Any","source_kind":"Any","sources":{{"kind":"Any"}},"subject":"Source","recipients":{{"Players":{YOU}}}}}}}"#
    );
    // CR 113.7a, 608.2h: a source of any sort is one object of the event, a spell that is gone too.
    assert!(
        matches!(lower(&trig(&p_ev, "null", "", &lose)).unwrap(), Ability::Triggered { body, .. } if matches!(body.effects.as_slice(), [Effect::LoseLife(PlayerSet::One(PlayerRef::ControllerOf(ObjRef::EventSubject)), _)]))
    );

    let atk_ev = format!(r#"{{"Object":{{"event":"Attacks","objects":{ATT}}}}}"#);
    let tgt = r#"{"slot":0,"chooser":null,"constraints":[],"distribute":null,"count":{"Exactly":{"kind":"Constant","args":1}},"filter":{"kind":"Any"},"kind":"DamageRecipient","players":null}"#;
    let atk_dmg = eff(
        r#"{"kind":"DealDamage","args":{"additional":[],"preventable":true,"rider":null,"source":{"kind":"EventSubject"},"amount":{"kind":"Constant","args":2},"recipients":{"kind":"Targets","args":0}}}"#,
    );
    assert!(
        matches!(lower(&trig(&atk_ev, "null", tgt, &atk_dmg)).unwrap(), Ability::Triggered { body, .. } if matches!(body.effects.as_slice(), [Effect::DamageFrom { source: ObjRef::EventSubject, .. }]))
    );

    let ltb_ev = format!(r#"{{"Object":{{"event":"LeavesBattlefield","objects":{ATT}}}}}"#);
    let ii = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"EventSubject"},"filter":{"kind":"CardType","args":"Artifact"}}}"#;
    let draw = eff(&format!(
        r#"{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":2}},"players":{YOU}}}}}"#
    ));
    assert!(
        matches!(lower(&trig(&ltb_ev, ii, "", &draw)).unwrap(), Ability::Triggered { event: TriggerEvent::Leaves(Filter::AllOf(ref fs)), .. } if fs.contains(&Filter::SameObject(ObjRef::AttachedToSource)) && fs.contains(&Filter::Type(CardType::Artifact)))
    );
}

#[test]
fn sacrifice_plain_delayed_end_and_self_leaves_query() {
    let bt_ev = r#"{"BecomesTarget":{"by":{"kind":"Term","args":{"family":"SpellsAndAbilities","form":"AnySpellOrAbility","operands":[]}},"kind":"SpellOrAbility","objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#;
    let sac_subj = eff(&format!(
        r#"{{"kind":"Sacrifice","args":{{"choose":null,"objects":{{"kind":"One","args":{{"kind":"EventSubject"}}}},"players":{YOU}}}}}"#
    ));
    assert!(
        matches!(lower(&trig(bt_ev, "null", "", &sac_subj)).unwrap(), Ability::Triggered { body, .. } if body.effects == vec![Effect::Sacrifice { players: PlayerSet::One(PlayerRef::You), set: ObjSet::One(ObjRef::Source), one: false }])
    );

    let lki = r#"{"kind":"AttachedToCurrentOrLastKnown","args":{"kind":"Source"}}"#;
    let sac_host = eff(&format!(
        r#"{{"kind":"Sacrifice","args":{{"choose":null,"objects":{{"kind":"One","args":{lki}}},"players":{{"kind":"One","args":{{"kind":"ControllerOf","args":{lki}}}}}}}}}"#
    ));
    let upk = format!(r#"{{"Turn":{{"players":{YOU},"point":"UpkeepBegins"}}}}"#);
    assert!(
        matches!(lower(&trig(&upk, "null", "", &sac_host)).unwrap(), Ability::Triggered { body, .. } if body.effects == vec![Effect::Sacrifice { players: PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSourceLki)), set: ObjSet::One(ObjRef::AttachedToSourceLki), one: false }])
    );

    let sac_self = eff(
        r#"{"kind":"Sacrifice","args":{"choose":null,"objects":{"kind":"One","args":{"kind":"Source"}},"players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Source"}}}}}"#,
    );
    let del = eff(&format!(
        r#"{{"kind":"CreateDelayedTrigger","args":{{"start":"Immediately","expires":null,"intervening_if":null,"event":{END},"body":{{"instructions":[{sac_self}]}}}}}}"#
    ));
    let Ability::Activated { body, .. } = lower(&act(&del)).unwrap() else {
        panic!()
    };
    assert!(
        matches!(body.effects.as_slice(), [Effect::DelayedTrigger(d)] if d.event == TriggerEvent::Step { step: Step::End, players: PlayerSet::All } && d.hold.is_none() && d.once && d.next)
    );

    let zc = r#"{"ZoneChange":{"from":"Battlefield","to":"Graveyard","objects":{"kind":"AllOf","args":[{"kind":"OwnedBy","args":{"kind":"All"}},{"kind":"SameObject","args":{"kind":"Source"}}]}}}"#;
    let mv_q = eff(
        r#"{"kind":"Move","args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"kind":"One","args":{"kind":"Query","args":{"index":0,"objects":{"kind":"InZone","args":{"zone":"Graveyard","objects":{"kind":"One","args":{"kind":"EventDestination"}}}}}}},"qualifiers":[]}}"#,
    );
    assert!(
        matches!(lower(&trig(zc, "null", "", &mv_q)).unwrap(), Ability::Triggered { event: TriggerEvent::ZoneChange { from: Some(Zone::Battlefield), to: Zone::Graveyard, .. }, body } if body.effects == vec![Effect::Move(ObjSet::One(ObjRef::SourceBecame), Destination::Hand)])
    );
}

/// A made trigger may follow a target as the source of damage, or as the object that is dealt it, and says which
/// (CR 603.7c, 510.2, 120.3).
#[test]
fn a_made_trigger_follows_the_source_or_the_damaged_object() {
    use gx_front::ir::ability::Followed;
    let target = r#"{"kind":"SameObject","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;
    let made = |sources: &str, recipients: &str, subject: &str| {
        let ev = format!(
            r#"{{"Damage":{{"grouping":"SourceRecipient","kind":"Any","recipients":{recipients},"source_kind":"Any","sources":{sources},"subject":"{subject}"}}}}"#
        );
        let body = eff(
            r#"{"kind":"Draw","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"EventAmount"}}}"#,
        );
        let op = format!(
            r#"{{"kind":"CreateTrigger","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{body}]}},"duration":"EndOfTurn","event":{ev},"intervening_if":null,"once":false}}}}"#
        );
        match lower(&act(&eff(&op))).unwrap() {
            Ability::Activated { body, .. } => match &body.effects[..] {
                [Effect::DelayedTrigger(d)] => d.subject,
                x => panic!("{x:?}"),
            },
            x => panic!("{x:?}"),
        }
    };
    let any = r#"{"kind":"Any"}"#;
    let (all, hit) = (r#"{"Players":{"kind":"All"}}"#, format!(r#"{{"Objects":{target}}}"#));
    assert_eq!(made(target, all, "Source"), Some(Followed::Target(0)));
    for subject in ["Source", "Recipient"] {
        assert_eq!(made(any, &hit, subject), Some(Followed::Damaged(0)));
    }
}

/// The `CreateTrigger` until end of turn on `ev` with the body `ins`.
fn made(ev: &str, ins: &str) -> Result<gx_front::ir::ability::DelayedTrigger, String> {
    let make = eff(&format!(
        r#"{{"kind":"CreateTrigger","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{ins}]}},"duration":"EndOfTurn","event":{ev},"intervening_if":null,"once":false}}}}"#
    ));
    match lower(&act(&make))? {
        Ability::Activated { body, .. } => match body.effects.as_slice() {
            [Effect::DelayedTrigger(d)] => Ok((**d).clone()),
            other => Err(format!("{other:?}")),
        },
        other => Err(format!("{other:?}")),
    }
}

/// CR 603.7c: a body that names the target the event follows reads the event's object; one whose
/// event names none holds the target; another target of the creating ability is refused.
#[test]
fn a_made_trigger_reads_the_target_it_follows_or_holds_it() {
    let target = |slot: u8| format!(r#"{{"kind":"Target","args":{{"index":0,"slot":{slot}}}}}"#);
    let dies = format!(
        r#"{{"ZoneChange":{{"from":"Battlefield","objects":{{"kind":"SameObject","args":{}}},"to":"Graveyard"}}}}"#,
        target(0)
    );
    let lose = |slot: u8| {
        eff(&format!(
            r#"{{"kind":"LoseLife","args":{{"amount":{{"kind":"Constant","args":2}},"players":{{"kind":"One","args":{{"kind":"ControllerOf","args":{}}}}}}}}}"#,
            target(slot)
        ))
    };
    let d = made(&dies, &lose(0)).expect("the event's object");
    assert_eq!((d.subject, d.hold), (Some(gx_ir::ability::Followed::Target(0)), None));
    // Its controller as it died (CR 603.10a), which the pending trigger carries.
    assert!(matches!(
        d.body.effects.as_slice(),
        [Effect::LoseLife(PlayerSet::One(PlayerRef::EventSubject), _)]
    ));
    let refused = Err("shape:delayed trigger reads the creating targets".to_owned());
    assert_eq!(made(&dies, &lose(1)).map(|d| d.hold), refused, "a second slot");
    let both = format!("{},{}", lose(0), lose(1));
    assert_eq!(made(&dies, &both).map(|d| d.hold), refused, "a second slot beside the first");
    let second = lose(0).replace(r#""index":0"#, r#""index":1"#);
    assert!(second != lose(0) && made(&dies, &second).is_err(), "a second object of the slot");
    let gone = r#"{"Object":{"event":"LeavesBattlefield","objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#;
    let destroy = eff(&format!(
        r#"{{"kind":"Destroy","args":{{"objects":{{"kind":"One","args":{}}},"regeneration":true}}}}"#,
        target(0)
    ));
    let d = made(gone, &destroy).expect("the target held");
    assert_eq!((d.subject, d.hold), (None, Some(ObjSet::One(ObjRef::Target(0)))));
}
