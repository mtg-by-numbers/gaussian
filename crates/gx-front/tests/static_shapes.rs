//! One JSON fixture per accepted static ability shape in `gx_front::lower::statics`
//! (with `lower::cda` and `lower::rule`), built from kind names only (no card text
//! or card names), asserting the lowered `gx_ir::statics::StaticAbility` scope and
//! changes (CR 604.1, 604.2, 613.1, 613.4, 613.11). Needs no card data.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::ability;
use gx_ir::ability::Ability;
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility};

const SCOPE_SELF: &str = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
const SCOPE_ATTACHED: &str =
    r#"{"Objects":{"kind":"One","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}}"#;
const SCOPE_ALL_YOUR_CREATURES: &str = r#"{"Objects":{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}"#;
const SCOPE_OTHER_YOUR_CREATURES: &str = r#"{"Objects":{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]}}}}"#;

fn lower_static(affected: &str, changes: &str) -> StaticAbility {
    let text = format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{affected},"changes":[{changes}]}}}}"#
    );
    let v = json::parse(text.as_bytes()).expect("valid json");
    match ability::ability(&v).expect("static shape lowers") {
        Ability::Static(s) => {
            assert_eq!(s.cond, None);
            s
        }
        other => panic!("expected Ability::Static, got {other:?}"),
    }
}

fn cda(change: CdaChange) -> Change {
    Change::Cda(Box::new(Cda { change, cda: false }))
}

fn rule(r: Rule) -> Change {
    Change::Rule(Box::new(r))
}

fn pump(p: i16, t: i16) -> String {
    format!(
        r#"{{"kind":"Pump","args":{{"power":{{"kind":"Constant","args":{p}}},"toughness":{{"kind":"Constant","args":{t}}}}}}}"#
    )
}

#[test]
fn pump_all_yours() {
    let s = lower_static(SCOPE_ALL_YOUR_CREATURES, &pump(1, 1));
    assert_eq!(
        s.scope,
        Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::You),
                ]),
            ]),
        })
    );
    assert_eq!(
        s.changes,
        vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }]
    );
}

#[test]
fn pump_others_yours() {
    let s = lower_static(SCOPE_OTHER_YOUR_CREATURES, &pump(1, 1));
    assert_eq!(
        s.scope,
        Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::You),
                    Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
                ]),
            ]),
        })
    );
    assert_eq!(
        s.changes,
        vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }]
    );
}

#[test]
fn pump_self() {
    let s = lower_static(SCOPE_SELF, &pump(2, -1));
    assert_eq!(s.scope, Scope::This);
    assert_eq!(
        s.changes,
        vec![Change::Pump {
            power: Amount::Fixed(2),
            toughness: Amount::Fixed(-1),
        }]
    );
}

#[test]
fn attached_pump_and_multiple_changes() {
    let changes = format!(
        "{},{}",
        pump(2, 2),
        r#"{"kind":"GrantKeyword","args":{"kind":"Trample"}}"#
    );
    let s = lower_static(SCOPE_ATTACHED, &changes);
    assert_eq!(s.scope, Scope::Attached);
    assert_eq!(
        s.changes,
        vec![
            Change::Pump {
                power: Amount::Fixed(2),
                toughness: Amount::Fixed(2),
            },
            Change::GrantKeyword(Keyword::Trample),
        ]
    );
}

#[test]
fn keyword_grant_plain_and_with_reminder() {
    let plain = lower_static(
        SCOPE_ALL_YOUR_CREATURES,
        r#"{"kind":"GrantKeyword","args":{"kind":"Flying"}}"#,
    );
    assert_eq!(plain.changes, vec![Change::GrantKeyword(Keyword::Flying)]);

    let reminder = lower_static(
        SCOPE_ATTACHED,
        r#"{"kind":"GrantKeyword","args":{"kind":"WithReminder","args":{"keyword":{"kind":"Vigilance"}}}}"#,
    );
    assert_eq!(reminder.scope, Scope::Attached);
    assert_eq!(
        reminder.changes,
        vec![Change::GrantKeyword(Keyword::Vigilance)]
    );
}

#[test]
fn set_controller_on_attached() {
    let s = lower_static(
        SCOPE_ATTACHED,
        r#"{"kind":"SetController","args":{"kind":"AbilityController"}}"#,
    );
    assert_eq!(s.scope, Scope::Attached);
    assert_eq!(s.changes, vec![Change::Control]);
}

#[test]
fn card_type_and_creature_type_changes() {
    let add = lower_static(
        SCOPE_ATTACHED,
        r#"{"kind":"AddCardType","args":"Artifact"}"#,
    );
    assert_eq!(add.scope, Scope::Attached);
    assert_eq!(
        add.changes,
        vec![cda(CdaChange::AddTypes(vec![CardType::Artifact]))]
    );

    let set = lower_static(
        SCOPE_ATTACHED,
        r#"{"kind":"SetCardTypes","args":["Enchantment"]}"#,
    );
    assert_eq!(
        set.changes,
        vec![cda(CdaChange::SetTypes(vec![CardType::Enchantment]))]
    );

    let replace = lower_static(
        SCOPE_SELF,
        r#"{"kind":"ReplaceCardTypes","args":["Artifact","Creature"]}"#,
    );
    assert_eq!(replace.scope, Scope::This);
    assert_eq!(
        replace.changes,
        vec![cda(CdaChange::SetTypes(vec![
            CardType::Artifact,
            CardType::Creature,
        ]))]
    );

    let add_subtypes = lower_static(
        SCOPE_ATTACHED,
        r#"{"kind":"CreatureTypes","args":{"mode":"Add","types":{"Listed":["TypeA","TypeB"]}}}"#,
    );
    assert_eq!(
        add_subtypes.changes,
        vec![cda(CdaChange::CreatureTypes {
            mode: Mode::Add,
            set: Types::Listed(vec!["TypeA".into(), "TypeB".into()]),
        })]
    );

    let all_subtypes = lower_static(
        SCOPE_SELF,
        r#"{"kind":"CreatureTypes","args":{"mode":"Set","types":"All"}}"#,
    );
    assert_eq!(
        all_subtypes.changes,
        vec![cda(CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: Types::All,
        })]
    );
}

#[test]
fn color_changes_add_set_and_colourless() {
    let add = lower_static(
        SCOPE_ATTACHED,
        r#"{"kind":"Colors","args":{"mode":"Add","colors":["Blue","Black"]}}"#,
    );
    assert_eq!(add.scope, Scope::Attached);
    assert_eq!(
        add.changes,
        vec![cda(CdaChange::Colors {
            mode: Mode::Add,
            colours: vec![Colour::U, Colour::B],
        })]
    );

    let set = lower_static(
        SCOPE_SELF,
        r#"{"kind":"Colors","args":{"mode":"Set","colors":["White"]}}"#,
    );
    assert_eq!(
        set.changes,
        vec![cda(CdaChange::Colors {
            mode: Mode::Set,
            colours: vec![Colour::W],
        })]
    );

    let colourless = lower_static(
        SCOPE_SELF,
        r#"{"kind":"Colors","args":{"mode":"Set","colors":[]}}"#,
    );
    assert_eq!(
        colourless.changes,
        vec![cda(CdaChange::Colors {
            mode: Mode::Set,
            colours: vec![],
        })]
    );
}

#[test]
fn base_power_toughness_and_remove_all_abilities() {
    let pt = lower_static(
        SCOPE_ATTACHED,
        r#"{"kind":"SetBasePowerToughness","args":{"power":{"kind":"Constant","args":3},"toughness":{"kind":"Constant","args":3}}}"#,
    );
    assert_eq!(pt.scope, Scope::Attached);
    assert_eq!(pt.changes, vec![cda(CdaChange::SetBasePt(3, 3))]);

    let p = lower_static(
        SCOPE_SELF,
        r#"{"kind":"SetPower","args":{"kind":"Constant","args":4}}"#,
    );
    assert_eq!(p.changes, vec![cda(CdaChange::SetPower(4))]);

    let t = lower_static(
        SCOPE_SELF,
        r#"{"kind":"SetToughness","args":{"kind":"Constant","args":5}}"#,
    );
    assert_eq!(t.changes, vec![cda(CdaChange::SetToughness(5))]);

    let lose = lower_static(SCOPE_ATTACHED, r#"{"kind":"RemoveAllAbilities"}"#);
    assert_eq!(lose.scope, Scope::Attached);
    assert_eq!(lose.changes, vec![cda(CdaChange::LoseAllAbilities)]);
}

#[test]
fn rule_prohibition_flags() {
    let cant_attack = lower_static(
        SCOPE_ATTACHED,
        r#"{"kind":"Rule","args":{"Prohibit":{"Attack":"Any"}}}"#,
    );
    assert_eq!(cant_attack.scope, Scope::Attached);
    assert_eq!(cant_attack.changes, vec![rule(Rule::CantAttack)]);

    let cant_block = lower_static(
        SCOPE_SELF,
        r#"{"kind":"Rule","args":{"Prohibit":{"Block":{"kind":"Any"}}}}"#,
    );
    assert_eq!(cant_block.scope, Scope::This);
    assert_eq!(cant_block.changes, vec![rule(Rule::CantBlock)]);

    let cant_be_blocked = lower_static(
        SCOPE_ATTACHED,
        r#"{"kind":"Rule","args":{"Prohibit":{"BeBlocked":{"kind":"Any"}}}}"#,
    );
    assert_eq!(cant_be_blocked.scope, Scope::Attached);
    assert_eq!(cant_be_blocked.changes, vec![rule(Rule::CantBeBlocked)]);
}
