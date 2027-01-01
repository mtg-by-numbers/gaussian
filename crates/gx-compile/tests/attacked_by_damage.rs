//! `Recipient::AttackedBy` (CR 120.3, 506.3, 508.1b): damage to the player
//! or planeswalker the source is attacking compiles to a `GET` of the
//! attacker's current attack target and a `DEAL_DAMAGE` that reads it, so a
//! target that does not exist (a battle, a departed planeswalker, an object
//! not attacking) leaves the register dead and the op skips. The object of the
//! event may be the attacker; any other refuses by name.
//!
//! The card is invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef};
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::op::{Arg, Instr, Opcode};

fn body(of: ObjRef) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Damage {
            to: Recipient::AttackedBy(of),
            amount: Value::Fixed(3),
        }],
        ..Default::default()
    }
}

fn attacker() -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: body(ObjRef::Source),
        }],
        ..Card::default()
    }
}

/// CR 120.3, 506.3: the attack target is read, then the source deals the
/// damage to it.
#[test]
fn the_source_deals_damage_to_what_it_attacks() {
    let row = layout::compile(&attacker(), &Subtypes::default())
        .expect("damage to what the source attacks compiles");
    let ops: Vec<Instr> = row.triggers[0]
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes"))
        .collect();
    let get = ops
        .iter()
        .position(|i| i.op == Opcode::Get)
        .expect("reads the attack target");
    let hit = ops
        .iter()
        .position(|i| i.op == Opcode::DealDamage)
        .expect("deals the damage");
    assert!(get < hit, "{ops:?}");
    // The property read is the attack target (the immediate of the GET).
    assert_eq!(
        ops[get].args[2],
        Arg::Imm(u16::from(prop::ATTACKED)),
        "{ops:?}"
    );
}

/// Any object but the ability's own source or its event's refuses by name.
#[test]
fn another_attacker_refuses() {
    let e = compile(&body(ObjRef::Target(0)), &Subtypes::default()).err();
    assert_eq!(e.as_deref(), Some("compile:attacked by object"));
}

/// The release's face for Oracle id c53ba31a, whole.
const FACE: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"entry":{"controller":null,"counters":[],"states":[],"tapped":false},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"tokens":[{"amount":{"args":4,"kind":"Constant"},"recipe":{"Defined":{"abilities":[],"abilities_of":null,"card_types":["Artifact","Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":[],"name":"FromSubtypes","power_toughness":[{"args":1,"kind":"Constant"},{"args":1,"kind":"Constant"}],"subtypes":["Myr"],"supertypes":[]}},"words":"CreatingEffect"}]},"kind":"CreateTokens"},"result":4294967295},"kind":"Effect"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"cost":{"parts":[{"ChangeTapState":{"selections":[{"choose":"AnyNumber","objects":{"args":{"filter":{"args":[{"args":"Myr","kind":"Subtype"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Tapped"},"kind":"Not"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}],"symbol":false,"tapped":true}}]},"optional":true,"player":{"kind":"AbilityController"}},"kind":"PayCost"},"result":0},"kind":"Effect"},{"args":{"condition":{"args":0,"kind":"PaymentChosen"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"value":{"args":{"args":{"component":[0],"payment":{"Resolution":0},"phase":"Before","view":"Performed"},"kind":"CostObjects"},"kind":"CountObjects"}},"kind":"BindValue"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"args":{"power":{"args":1,"kind":"BoundValue"},"toughness":{"args":0,"kind":"Constant"}},"kind":"Pump"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"},{"args":{"operation":{"args":{"amount":{"args":1,"kind":"BoundValue"},"preventable":true,"recipients":{"args":{"kind":"Source"},"kind":"AttackedBy"},"source":{"kind":"Source"}},"kind":"DealDamage"},"result":4294967294},"kind":"Effect"}]}},"kind":"If"}]},"event":{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Artifact","Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":7}],"power_toughness":[4,7],"subtypes":["Myr","Construct"],"supertypes":[]}}"#;

/// CR 120.3, 701.26a: the whole face, lowered from the release's JSON,
/// compiles: the tap of any number, the pump and the damage by the number
/// to what the source attacks.
#[test]
fn the_whole_face_compiles() {
    let f = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Myr".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(FACE.as_bytes()).expect("sample JSON parses"),
    };
    let card = lower::lower(&f).expect("the whole face lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("the whole face compiles");
    let ops: Vec<Opcode> = row
        .triggers
        .iter()
        .flat_map(|t| t.ops.iter())
        .map(|o| Instr::decode(*o).expect("a compiled op decodes").op)
        .collect();
    for want in [
        Opcode::ChooseObjs,
        Opcode::Tap,
        Opcode::Get,
        Opcode::DealDamage,
    ] {
        assert!(ops.contains(&want), "{want:?} in {ops:?}");
    }
}

/// CR 603.2, 608.2h: the attacker the event names is read in the loop over the event's group.
#[test]
fn the_object_of_the_event_may_be_the_attacker() {
    let mut card = attacker();
    card.abilities = vec![Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::Any),
        body: body(ObjRef::EventSubject),
    }];
    let row = layout::compile(&card, &Subtypes::default()).expect("it compiles");
    let ops: Vec<Instr> = row.triggers[0]
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes"))
        .collect();
    let at = |op| ops.iter().position(|i| i.op == op).expect("the op is there");
    let (each, get) = (at(Opcode::ForEachObj), at(Opcode::Get));
    assert!(each < get && get < at(Opcode::DealDamage), "{ops:?}");
    assert_eq!(ops[get].args[1], ops[each].args[0], "{ops:?}");
}

/// A spell attacks nothing.
#[test]
fn a_spell_refuses() {
    let e = compile(&body(ObjRef::Source), &Subtypes::default()).err();
    assert_eq!(e.as_deref(), Some("compile:attacked by outside a trigger"));
}
