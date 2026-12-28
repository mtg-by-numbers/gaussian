//! A card that gives control of a spell is refused by name: "if you cast it" is read as "it was
//! cast", with no record of who cast it (#2733, #7769; CR 109.5, 601.2a, 603.4).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::trigger_row;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Recipient, Target, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};

const REFUSED: Result<(), &str> = Err("engine:cast by another player");

fn target(kind: TargetKind) -> Target {
    Target {
        kind,
        filter: Filter::Any,
        players: gx_ir::effect::Players::All,
    }
}

fn takes(on: Recipient) -> Effect {
    Effect::Continuous(Continuous {
        duration: Duration::Indefinite,
        changes: vec![Change::Control],
        on,
    })
}

fn one(o: ObjRef) -> Recipient {
    Recipient::Objects(ObjSet::One(o))
}

fn body(targets: &[TargetKind], e: Effect) -> Body {
    Body {
        targets: targets.iter().map(|k| target(*k)).collect(),
        effects: vec![e],
        ..Default::default()
    }
}

/// What the effect table of a spell with this body says of it.
fn spell(b: Body) -> Result<(), String> {
    let c = Card {
        abilities: vec![Ability::Spell(b)],
        ..Default::default()
    };
    gx_compile::effects::rows(&c, &Subtypes::default()).map(drop)
}

fn says(r: &Result<(), String>) -> Result<(), &str> {
    r.as_ref().copied().map_err(String::as_str)
}

#[test]
fn control_of_a_targeted_spell_is_refused() {
    let (stack, land) = (
        TargetKind::Object(Zone::Stack),
        TargetKind::Object(Zone::Battlefield),
    );
    for k in [
        stack,
        TargetKind::Either(Zone::Battlefield, Zone::Stack),
        TargetKind::UpTo(TargetBase::Object(Zone::Stack), 0),
        TargetKind::KickedOnly(TargetBase::Object(Zone::Stack)),
    ] {
        let r = spell(body(&[k], takes(Recipient::Target(0))));
        assert_eq!(says(&r), REFUSED, "{k:?}");
    }
    let swap = Effect::ExchangeControl(ObjRef::Target(1), ObjRef::Target(0));
    assert_eq!(says(&spell(body(&[stack, land], swap))), REFUSED);
    let give = Effect::GainControlThen(PlayerRef::You, ObjRef::Target(0), Vec::new());
    assert_eq!(says(&spell(body(&[stack], give))), REFUSED);
    // Inside a "you may" it is the same instruction.
    let may = Effect::May(vec![takes(one(ObjRef::Target(0)))]);
    assert_eq!(says(&spell(body(&[stack], may))), REFUSED);
    let all = Recipient::Objects(ObjSet::Zone {
        zone: Zone::Stack,
        players: None,
        filter: Filter::Any,
    });
    assert_eq!(says(&spell(body(&[], takes(all)))), REFUSED);
}

/// "Up to N target spells" may be one run of targets (CR 601.2c).
#[test]
fn control_of_a_run_of_targeted_spells_is_refused() {
    let run = |zone| {
        let up_to = TargetKind::UpTo(TargetBase::Object(zone), 0);
        spell(body(&[up_to], takes(Recipient::Objects(ObjSet::RunWord))))
    };
    assert_eq!(says(&run(Zone::Stack)), REFUSED);
    assert_ne!(says(&run(Zone::Battlefield)), REFUSED);
}

/// "Whenever this becomes the target of a spell, gain control of that spell" (CR 603.2).
#[test]
fn control_of_the_spell_that_targets_something_is_refused() {
    let object = TriggerEvent::BecomesTarget {
        objects: Filter::Any,
        by: PlayerSet::All,
        of: Filter::Any,
    };
    let player = TriggerEvent::PlayerBecomesTarget {
        players: PlayerSet::All,
        of: Filter::Any,
    };
    let row = |ev: &TriggerEvent, e| {
        trigger_row(ev, &body(&[], e), &Subtypes::default()).map(drop)
    };
    for ev in [&object, &player] {
        assert_eq!(says(&row(ev, takes(one(ObjRef::EventOther)))), REFUSED);
        let swap = Effect::ExchangeControl(ObjRef::Source, ObjRef::EventOther);
        assert_eq!(says(&row(ev, swap)), REFUSED);
    }
    // The permanent that became the target is no spell.
    assert_ne!(says(&row(&object, takes(one(ObjRef::EventSubject)))), REFUSED);
}

/// The other target of the same body, a permanent, is not the spell.
#[test]
fn control_of_a_permanent_is_not_refused() {
    let both = [
        TargetKind::Object(Zone::Stack),
        TargetKind::Object(Zone::Battlefield),
    ];
    assert_eq!(spell(body(&both, takes(Recipient::Target(1)))), Ok(()));
    assert_eq!(spell(body(&both, takes(one(ObjRef::Source)))), Ok(()));
}

#[test]
fn control_of_the_spell_a_cast_trigger_is_about_is_refused() {
    let cast = |spells| TriggerEvent::Cast {
        players: PlayerSet::All,
        spells,
    };
    let row = |ev: &TriggerEvent, o| {
        trigger_row(ev, &body(&[], takes(one(o))), &Subtypes::default()).map(drop)
    };
    let any = cast(Filter::Any);
    assert_eq!(says(&row(&any, ObjRef::EventSubject)), REFUSED);
    let own = cast(Filter::SameObject(ObjRef::Source));
    assert_eq!(says(&row(&own, ObjRef::Source)), REFUSED);
    // Each batch and count of such an event is the same event.
    let nth = TriggerEvent::NthEachTurn(Box::new(any.clone()), 2);
    assert_eq!(says(&row(&nth, ObjRef::EventSubject)), REFUSED);
    // What a cast spell targets is the event's group: permanents, not the spell.
    let aimed = TriggerEvent::CastTargeting {
        players: PlayerSet::All,
        spells: Filter::Any,
        targets: Filter::Permanent,
    };
    assert_eq!(says(&row(&aimed, ObjRef::EventSubject)), REFUSED);
    let group = body(&[], takes(Recipient::Objects(ObjSet::EventGroup)));
    let of = |ev| trigger_row(ev, &group, &Subtypes::default()).map(drop);
    assert_eq!(says(&of(&aimed)), Ok(()));
    assert_eq!(says(&of(&any)), REFUSED);
    // The permanent whose trigger it is, and what enters, are no spells.
    assert_ne!(says(&row(&any, ObjRef::Source)), REFUSED);
    let enters = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Any,
    };
    assert_ne!(says(&row(&enters, ObjRef::EventSubject)), REFUSED);
}
