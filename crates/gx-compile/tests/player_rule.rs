//! A rule whose subject is a player compiles to the face's `player_rules`
//! (CR 402.2) and no layer part. Every player rule has its reader now; a
//! player rule under an object scope, another seat's rule and a fifth rule on
//! one face refuse by their own reason.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::ir::change::Change;
use gx_front::ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::rule::Rule;
use gx_front::ir::statics::{Scope as IrScope, StaticAbility};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::player_rule::{MAX_PER_FACE, PlayerRule, kind};

fn face_rec(card_json: &str) -> FaceRec {
    let v = gx_front::json::parse(card_json.as_bytes()).expect("valid json");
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
        card: v,
    }
}

/// A card whose one static is `changed` over `affected`: an enchantment.
fn card(affected: &str, changes: &[&str]) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 0}}]
            }},
            "abilities": [{{
                "kind": "Static",
                "args": {{
                    "kind": "Ordinary",
                    "affected": {affected},
                    "changes": [{}]
                }}
            }}]
        }}"#,
        changes.join(",")
    )
}

fn compile(json: &str) -> Result<Row, String> {
    let card = lower::lower(&face_rec(json))?;
    layout::compile(&card, &Subtypes::default())
}

/// "You", the static's controller.
const YOU: &str = r#"{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}"#;

fn player_rule(rule: &str) -> String {
    format!(r#"{{"kind":"PlayerRule","args":{rule}}}"#)
}

fn rules(json: &str) -> Vec<PlayerRule> {
    compile(json).expect("compiles").player_rules
}

#[test]
fn an_unlimited_hand_size_compiles_to_one_rule() {
    let r = rules(&card(YOU, &[&player_rule(r#"{"HandSize":"Unlimited"}"#)]));
    assert_eq!(
        r,
        vec![PlayerRule {
            kind: kind::HAND_SIZE,
            ..PlayerRule::NONE
        }]
    );
}

/// CR 402.2, 305.2, 109.5: a rule says whom it binds beside what it grants; a play permission is its
/// controller's alone, and a spell filter that reads the source's controller refuses for others.
#[test]
fn a_rule_for_more_than_its_controller_says_whom_it_binds() {
    use gx_ir::filter::{Filter, Relation};
    use gx_prog::player_rule::whom;
    let of = |set, c| {
        let stat = StaticAbility {
            scope: IrScope::Players(set),
            changes: vec![c],
            cond: None,
        };
        let mut out = Vec::new();
        gx_compile::player_rule::row(&stat, &Subtypes::default(), &mut out).map(|_| out)
    };
    let hand = || Change::Rule(Box::new(Rule::NoMaxHandSize));
    let foes = PlayerSet::Opponents(PlayerRef::You);
    for (set, bits) in [(PlayerSet::All, whom::EACH), (foes, whom::OPPONENTS)] {
        let r = of(set, hand()).expect("compiles");
        assert_eq!(r[0].kind, kind::HAND_SIZE | bits);
        assert!(r[0].is_wide() && r[0].binds(false));
        assert_eq!(r[0].binds(true), bits == whom::EACH);
    }
    let refused = Err("engine:player rule scope".to_owned());
    let active = PlayerSet::One(PlayerRef::ActivePlayer);
    assert_eq!(of(active, hand()), refused);
    assert_eq!(of(PlayerSet::All, Change::PlayFromGraveyardPerType), refused);
    let own = Change::FlashFor(Box::new(Filter::Controller(Relation::You)));
    assert_eq!(of(PlayerSet::All, own), refused);
}

/// CR 101.2, 704.5j: a rule about spells or about legends is one of the board, whose filter names
/// "you" itself; under a condition, or over another zone, it refuses.
#[test]
fn a_rule_about_objects_keeps_their_filter() {
    use gx_front::ir::filter::{Filter, Relation};
    use gx_front::ir::statics::StaticCond;
    use gx_prog::player_rule::whom;
    let mine = || Filter::Controller(Relation::You);
    let of = |zone: Zone, rule: Rule, cond: Option<StaticCond>| {
        let stat = StaticAbility {
            scope: IrScope::Objects(ObjSet::Zone {
                zone,
                players: None,
                filter: mine(),
            }),
            changes: vec![Change::Rule(Box::new(rule))],
            cond,
        };
        let mut row = Row::default();
        gx_compile::player_rule::of_the_seat(&stat)
            .then(|| gx_compile::player_rule::seat_static(&stat, &Subtypes::default(), &mut row))
            .map(|r| r.map(|()| row.player_rules))
    };
    let filter = gx_compile::filter::compile(
        &mine(),
        gx_compile::filter::Site::Other,
        &Subtypes::default(),
    )
    .expect("compiles");
    for (zone, rule, k) in [
        (Zone::Stack, Rule::CantBeCountered, kind::CANT_BE_COUNTERED),
        (Zone::Battlefield, Rule::NoLegendRule, kind::NO_LEGEND_RULE),
    ] {
        let want = PlayerRule {
            kind: k | whom::EACH,
            n: 0,
            filter,
        };
        assert!(want.is_wide());
        assert_eq!(of(zone, rule.clone(), None), Some(Ok(vec![want])));
        let refused = Some(Err("engine:player rule scope".to_owned()));
        let when = Some(StaticCond::SourceAttackingAlone);
        assert_eq!(of(zone, rule.clone(), when), refused);
        assert_eq!(of(Zone::Graveyard, rule, None), None);
    }
}

/// CR 402.2, 305.2: a changed hand size keeps its sign, and a ban on land plays is asked for in every
/// program that has one, though it binds its controller alone.
#[test]
fn a_changed_hand_size_and_a_land_ban_are_rules_of_the_seat() {
    let of = |rule: Rule| {
        let stat = StaticAbility {
            scope: IrScope::Players(PlayerSet::One(PlayerRef::You)),
            changes: vec![Change::Rule(Box::new(rule))],
            cond: None,
        };
        let mut out = Vec::new();
        gx_compile::player_rule::row(&stat, &Subtypes::default(), &mut out).map(|_| out[0])
    };
    let less = of(Rule::HandSizeBy(-2)).expect("compiles");
    assert_eq!((less.kind, less.n as i8), (kind::HAND_SIZE, -2));
    assert!(!less.is_wide());
    use gx_ir::value::Value;
    let set = of(Rule::HandSizeIs(Value::Fixed(31))).expect("compiles");
    assert_eq!((set.kind, set.n), (kind::HAND_SIZE_IS, 31));
    let over = of(Rule::HandSizeIs(Value::Fixed(32)));
    assert_eq!(over.err().as_deref(), Some("engine:hand size number"));
    let ban = of(Rule::CantPlayLands).expect("compiles");
    assert_eq!(ban.kind, kind::CANT_PLAY_LANDS);
    assert!(ban.is_wide() && !ban.binds(false));
}

/// CR 614.1, 611.3a: the floor and the place of its condition share a byte; a condition on anything but the
/// seat refuses.
#[test]
fn a_life_floor_holds_its_amount_beside_its_condition() {
    use gx_front::ir::filter::CardType;
    use gx_front::ir::statics::StaticCond;
    use gx_prog::player_rule::gate;
    let of = |n: u8, cond: Option<StaticCond>| {
        let mut row = Row::default();
        let s = StaticAbility {
            scope: IrScope::Players(PlayerSet::One(PlayerRef::You)),
            changes: vec![Change::Rule(Box::new(Rule::DamageFloor(n)))],
            cond,
        };
        gx_compile::player_rule::seat_static(&s, &Subtypes::default(), &mut row).map(|()| row)
    };
    let row = of(1, None).expect("compiles");
    assert_eq!((row.player_rules[0].kind, row.player_rules[0].n), (kind::DAMAGE_FLOOR, 1));
    for cond in [
        StaticCond::LifeAtLeast(7),
        StaticCond::ControlsAtLeast(CardType::Creature, 1),
    ] {
        let row = of(7, Some(cond)).expect("compiles");
        let n = row.player_rules[0].n;
        assert_eq!((gate::plain(n), gate::index(n), row.repl_conds.len()), (7, Some(0), 1));
    }
    // CR 120.3a: a floor of 0 is damage that takes no life at all.
    assert_eq!(of(0, None).expect("compiles").player_rules[0].n, 0);
    assert!(of(32, None).is_err());
    assert!(of(1, Some(StaticCond::SourceAttackingAlone)).is_err());
}

/// CR 502.3, 611.3a: a limit on what untaps counts for a program whomever it binds, and may hang on the
/// state of its source.
#[test]
fn an_untap_limit_may_ask_whether_its_source_is_untapped() {
    use gx_front::ir::filter::{CardType, Filter};
    use gx_front::ir::statics::StaticCond;
    use gx_prog::player_rule::{gate, whom};
    let of = |n: u8, who: PlayerSet, cond: Option<StaticCond>| {
        let mut row = Row::default();
        let lands = Filter::Type(CardType::Land);
        let s = StaticAbility {
            scope: IrScope::Players(who),
            changes: vec![Change::Rule(Box::new(Rule::UntapLimit(n, lands)))],
            cond,
        };
        gx_compile::player_rule::seat_static(&s, &Subtypes::default(), &mut row).map(|()| row)
    };
    let you = PlayerSet::One(PlayerRef::You);
    let row = of(1, you, None).expect("compiles");
    assert_eq!((row.player_rules[0].kind, row.player_rules[0].n), (kind::UNTAP_LIMIT, 1));
    assert!(row.player_rules[0].is_wide());
    let row = of(2, PlayerSet::All, Some(StaticCond::SourceUntapped)).expect("compiles");
    let r = row.player_rules[0];
    assert_eq!(r.kind, kind::UNTAP_LIMIT | whom::EACH);
    assert_eq!((gate::plain(r.n), gate::index(r.n), row.repl_conds.len()), (2, Some(0), 1));
    assert!(of(0, you, None).is_err());
    assert!(of(1, you, Some(StaticCond::LifeAtLeast(7))).is_ok());
    assert!(of(1, you, Some(StaticCond::SourceAttackingAlone)).is_err());
}

/// CR 115.1, 113.7: the objects stand in the rule and what may not target them in a condition row, the
/// clause about abilities as one about their source.
#[test]
fn a_target_ban_keeps_what_it_guards_apart_from_what_it_bars() {
    use gx_front::ir::filter::{Colour, Filter};
    use gx_front::ir::statics::StaticCond;
    use gx_prog::player_rule::guard;
    let ban = |f: Filter| Change::Rule(Box::new(Rule::CantBeTargeted(f)));
    let of = |scope: IrScope, changes: Vec<Change>, cond: Option<StaticCond>| {
        let mut row = Row::default();
        let s = StaticAbility { scope, changes, cond };
        gx_compile::player_rule::seat_static(&s, &Subtypes::default(), &mut row).map(|()| row)
    };
    let black = Filter::Colour(Colour::B);
    let by_ability = Filter::AbilityOf(Box::new(black.clone()));
    let row = of(
        IrScope::This,
        vec![
            ban(Filter::AllOf(vec![black.clone(), Filter::Spell])),
            ban(by_ability.clone()),
        ],
        None,
    )
    .expect("compiles");
    assert_eq!((row.player_rules.len(), row.repl_conds.len()), (2, 2));
    for (k, r) in row.player_rules.iter().enumerate() {
        assert_eq!(r.what(), kind::CANT_BE_TARGETED);
        assert_eq!((guard::index(r.n) as usize, r.n & guard::GRAVEYARDS), (k, 0));
        assert!(!r.is_wide());
    }
    assert_ne!(row.repl_conds[0].0.filter, row.repl_conds[1].0.filter);
    let yard = IrScope::Objects(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::All),
        filter: Filter::Any,
    });
    let row = of(yard, vec![ban(Filter::Any)], None).expect("compiles");
    assert_eq!(row.player_rules[0].n, guard::GRAVEYARDS);
    let when = Some(StaticCond::SourceAttackingAlone);
    let not = Filter::Not(Box::new(by_ability));
    assert!(of(IrScope::This, vec![ban(black)], when).is_err());
    assert!(of(IrScope::This, vec![ban(not)], None).is_err());
}

/// CR 602.5: "its activated abilities can't be activated" names its objects in the rule's filter, for
/// every player; one said of a player binds that player, and none has a condition.
#[test]
fn an_activation_ban_names_its_sources_in_its_filter() {
    use gx_front::ir::filter::Filter;
    use gx_front::ir::rule::Activated;
    use gx_front::ir::statics::StaticCond;
    use gx_prog::player_rule::unusable;
    let of = |scope: IrScope, which: Activated, cond: Option<StaticCond>| {
        let mut row = Row::default();
        let rule = Rule::CantActivateSome(which, Filter::Any);
        let changes = vec![Change::Rule(Box::new(rule))];
        let s = StaticAbility { scope, changes, cond };
        gx_compile::player_rule::seat_static(&s, &Subtypes::default(), &mut row).map(|()| row)
    };
    let row = of(IrScope::This, Activated::NotMana, None).expect("compiles");
    let r = row.player_rules[0];
    assert_eq!((r.what(), unusable::which(r.n)), (kind::CANT_ACTIVATE, unusable::NOT_MANA));
    assert!(r.binds(false) && !r.is_wide());
    let you = IrScope::Players(PlayerSet::One(PlayerRef::You));
    let row = of(you, Activated::Loyalty, None).expect("compiles");
    let r = row.player_rules[0];
    assert_eq!((r.kind, unusable::which(r.n)), (kind::CANT_ACTIVATE, unusable::LOYALTY));
    let when = Some(StaticCond::SourceAttackingAlone);
    assert!(of(IrScope::This, Activated::NotMana, when).is_err());
}

/// CR 702.11c: the seat's hexproof is one rule, with no filter.
#[test]
fn player_hexproof_compiles_to_one_rule() {
    let r = rules(&card(
        YOU,
        &[&player_rule(r#"{"GrantKeyword":"Hexproof"}"#)],
    ));
    assert_eq!(
        r,
        vec![PlayerRule {
            kind: kind::HEXPROOF,
            ..PlayerRule::NONE
        }]
    );
}

/// CR 305.2: the count rides in `n`.
#[test]
fn an_additional_land_compiles_to_its_count() {
    let r = rules(&card(
        YOU,
        &[&player_rule(
            r#"{"AdditionalLandPlays":{"Exactly":{"kind":"Constant","args":2}}}"#,
        )],
    ));
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].kind, kind::EXTRA_LANDS);
    assert_eq!(r[0].n, 2);
}

/// The row of `n` additional land plays for the controller.
fn extra_lands(n: u8) -> Result<Vec<PlayerRule>, String> {
    let stat = StaticAbility {
        scope: IrScope::Players(PlayerSet::One(PlayerRef::You)),
        changes: vec![Change::Rule(Box::new(Rule::ExtraLands(n)))],
        cond: None,
    };
    let mut out = Vec::new();
    gx_compile::player_rule::row(&stat, &Subtypes::default(), &mut out).map(|_| out)
}

/// Zero more lands is no rule the reader would count.
#[test]
fn zero_additional_lands_refuses() {
    assert_eq!(extra_lands(0).expect_err("refused"), "engine:extra lands");
}

/// A count that reaches the bits of a rule's condition would read as one: refused, never cut.
#[test]
fn additional_lands_past_the_count_bits_refuse() {
    assert_eq!(extra_lands(31).expect("compiles")[0].n, 31);
    for n in [32, 64, 255] {
        assert_eq!(extra_lands(n).expect_err("refused"), "engine:extra lands", "{n}");
    }
}

/// CR 601.3e: the spell filter is the compiled one, tested on a spell's
/// printed characteristics.
#[test]
fn a_flash_grant_compiles_its_filter() {
    let r = rules(&card(
        YOU,
        &[&player_rule(
            r#"{"SpellTiming":{"spells":{"kind":"CardType","args":"Creature"},"timing":"Flash"}}"#,
        )],
    ));
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].kind, kind::FLASH_FOR);
    assert!(!r[0].filter.is_any(), "the creature filter is compiled");
}

/// A player rule is not a layer part: the static holds none, so the layer
/// walk has nothing to sweep.
#[test]
fn a_player_rule_is_no_layer_part() {
    let row =
        compile(&card(YOU, &[&player_rule(r#"{"HandSize":"Unlimited"}"#)])).expect("compiles");
    assert!(row.statics.is_empty());
    assert_eq!(row.player_rules.len(), 1);
}

/// CR 101.2: the stack-scoped prohibition of a counter is a face fact, not a
/// static row. The face is a creature, so no spell ability is needed.
#[test]
fn cant_be_countered_is_a_face_fact() {
    let json = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Bear"],
                "mana_cost": [{{"Generic": 0}}],
                "power_toughness": [2, 2]
            }},
            "abilities": [{{
                "kind": "Keyword",
                "args": {{"kind": "Flash"}}
            }}, {{
                "kind": "Scoped",
                "args": {{
                    "zones": ["Stack"],
                    "condition": null,
                    "ability": {{
                        "kind": "Static",
                        "args": {{
                            "kind": "Ordinary",
                            "affected": {AFFECTED},
                            "changes": [{{"kind": "Rule", "args": {{"Prohibit": "Counter"}}}}]
                        }}
                    }}
                }}
            }}]
        }}"#
    );
    let row = compile(&json).expect("compiles");
    assert_eq!(row.cant_be_countered, Some(gx_prog::spell::Cond::NONE));
    assert!(row.statics.is_empty());
}

/// The source spell on the stack, as the release writes it.
const AFFECTED: &str = r#"{"Objects":{"kind":"Zone","args":{"kind":"Spell","scope":{"Shared":"Stack"},"filter":{"kind":"SameObject","args":{"kind":"Source"}}}}}"#;

/// A fifth rule on one face refuses: routine ids leave room for four.
#[test]
fn a_fifth_player_rule_refuses() {
    let rule = player_rule(r#"{"HandSize":"Unlimited"}"#);
    let five = vec![rule.as_str(); 5];
    assert_eq!(MAX_PER_FACE, 4);
    assert_eq!(
        compile(&card(YOU, &five)).expect_err("refused"),
        "engine:player rules"
    );
}

/// A player rule under an object scope is a layer part the engine cannot
/// make, so it refuses rather than drop the rule (a hand-built static).
#[test]
fn a_player_rule_under_an_object_scope_refuses() {
    let stat = StaticAbility {
        scope: this(),
        changes: vec![Change::Rule(Box::new(Rule::NoMaxHandSize))],
        cond: None,
    };
    let mut out = Vec::new();
    assert_eq!(
        gx_compile::statics::row(&stat, &Subtypes::default(), &mut out).expect_err("refused"),
        "engine:player rule scope"
    );
    assert!(out.is_empty());
}

/// The source itself on the battlefield (an object scope).
fn this() -> IrScope {
    IrScope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: gx_front::ir::filter::Filter::Type(gx_front::ir::filter::CardType::Creature),
    })
}

/// "Untap this during each other player's untap step" and the same of "all artifacts you control"
/// are rules of the seat whose filters say what untaps (CR 502.3); of permanents that are not its
/// controller's there is no such rule.
#[test]
fn untap_in_each_other_players_step_keeps_what_untaps() {
    use gx_front::ir::filter::{CardType, Filter, Relation};
    let rule = |scope: IrScope| {
        let stat = StaticAbility {
            scope,
            changes: vec![Change::Rule(Box::new(Rule::UntapEachOtherStep))],
            cond: None,
        };
        let mut out = Vec::new();
        gx_compile::player_rule::row(&stat, &Subtypes::default(), &mut out)
            .map(|taken| (taken, out))
    };
    let yours = |fs: Vec<Filter>| {
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(fs),
        })
    };
    let (taken, own) = rule(IrScope::This).expect("compiles");
    assert!(taken && own.len() == 1 && own[0].kind == kind::UNTAP_OTHERS);
    let of = |t| rule(yours(vec![Filter::Type(t), Filter::Controller(Relation::You)]));
    let artifacts = of(CardType::Artifact).expect("compiles").1;
    let lands = of(CardType::Land).expect("compiles").1;
    assert!(!own[0].filter.is_any() && !artifacts[0].filter.is_any());
    assert_ne!(artifacts, lands);
    assert_ne!(own, artifacts);
    let all = rule(yours(vec![Filter::Controller(Relation::You)])).expect("compiles");
    assert!(all.1[0].filter.is_any());
    let anyones = rule(yours(vec![Filter::Type(CardType::Artifact)]));
    assert_eq!(anyones, Ok((false, Vec::new())));
}

/// "`who`" of an Aura or an artifact, as the one player it names.
fn named(who: &str) -> String {
    format!(r#"{{"Players":{{"kind":"One","args":{who}}}}}"#)
}

/// The card `json` with "as this enters, choose an opponent" before its other abilities (CR 607.2d).
fn choosing(json: &str) -> String {
    const CHOICE: &str = r#"{"args": {"active": "SourceEntering", "body": {"instructions": [{"args": {"operation": {"args":
        {"choosers": {"args": {"kind": "AbilityController"}, "kind": "One"}, "kind": "Player", "terms":
        {"count": {"Exactly": {"args": 1, "kind": "Constant"}}, "except": [], "options": [{"args":
        {"args": {"kind": "AbilityController"}, "kind": "OpponentsOf"}, "kind": "Players"}], "ordered":
        false, "random": false, "secret": false, "unchosen": false}}, "kind": "ChooseValue"}, "result":
        4294967295}, "kind": "Effect"}]}, "event": {"Enter": {"objects": {"args": {"kind": "Source"},
        "kind": "SameObject"}}}}, "kind": "Replacement"},"#;
    let at = json.find(r#"{
                "kind": "Static""#).expect("a static ability");
    format!("{}{CHOICE}{}", &json[..at], &json[at..])
}

#[test]
fn a_rule_about_the_player_its_source_names_binds_nobody_by_control() {
    let four = player_rule(r#"{"HandSize":{"Set":{"kind":"Constant","args":4}}}"#);
    for who in [
        r#"{"kind":"Chosen"}"#,
        r#"{"kind":"EnchantedBy","args":{"kind":"Source"}}"#,
        r#"{"kind":"ControllerOf","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}"#,
    ] {
        let r = rules(&choosing(&card(&named(who), &[&four])));
        assert_eq!(r.len(), 1, "{who}");
        assert_eq!((r[0].what(), r[0].n), (kind::HAND_SIZE_IS, 4));
        assert!(r[0].names_player() && r[0].is_wide());
        assert!(!r[0].binds(true) && !r[0].binds(false));
    }
    // The land limit is read where nobody can say whom the permanent names.
    let land = player_rule(r#"{"Prohibit":{"PlayLand":{"filter":"Any","from":null}}}"#);
    let chosen = named(r#"{"kind":"Chosen"}"#);
    assert!(compile(&card(YOU, &[&land])).is_ok());
    assert!(compile(&choosing(&card(&chosen, &[&land]))).is_err());
    // An attachment names what it is attached to, so a chosen player beside that refuses.
    let worn = choosing(&card(&chosen, &[&four])).replace(r#""subtypes": []"#, r#""subtypes": ["Equipment"]"#)
        .replace(r#"["Enchantment"]"#, r#"["Artifact"]"#);
    assert_eq!(
        compile(&worn).expect_err("refuses"),
        "engine:player rule of a chosen player on an attachment"
    );
}

#[test]
fn a_ban_on_all_but_mana_and_loyalty_abilities_is_one_rule() {
    use gx_prog::player_rule::unusable;
    let ban = player_rule(
        r#"{"Prohibit":{"Activate":{"All":[{"Not":"Mana"},{"Not":{"Is":"Loyalty"}}]}}}"#,
    );
    let r = rules(&card(YOU, &[&ban]));
    assert_eq!((r.len(), r[0].what()), (1, kind::CANT_ACTIVATE));
    assert_eq!(unusable::which(r[0].n), unusable::NOT_MANA_OR_LOYALTY);
}
