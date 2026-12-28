//! `Effect::CopySpell` compiles (CR 707.10, 707.10c, 112.2): one
//! `COPY_STACK_OBJECT` for each copy, the spell as the target's register or
//! `ctx.self`, the seat the copy's controller; a loop's body refuses it.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{CopySpell, CopySpellTo, CopyTo, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value as Num;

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
        card: json::parse(card_json.as_bytes()).expect("valid json"),
    }
}

/// An instant with one spell target and one copy of it; the test replaces the effects.
const SAMPLE: &str = r#"{"characteristics":{"card_types":["Instant"],"supertypes":[],"subtypes":[],
    "mana_cost":[{"Generic":1}],"power_toughness":null},
    "abilities":[{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[
    {"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},
    "distribute":null,"filter":{"kind":"Any"},"kind":{"Object":{"kind":"Spell","zones":["Stack"]}},
    "players":null,"slot":0}]},
    "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,"operation":
    {"kind":"CopyOnStack","args":{"actor":{"kind":"One","args":{"kind":"AbilityController"}},
    "card":null,"exceptions":[],"object":{"kind":"Target","args":{"slot":0,"index":0}},
    "targets":"May","times":{"kind":"Constant","args":1}}}}}]}}}]}"#;

fn card(effects: Vec<Effect>) -> Card {
    let mut card = lower::lower(&face_rec(SAMPLE)).expect("the sample lowers");
    let [Ability::Spell(body)] = card.abilities.as_mut_slice() else {
        panic!("one spell");
    };
    body.effects = effects;
    card
}

fn copy(spell: ObjRef, controller: PlayerRef, n: i32, retarget: bool) -> Effect {
    Effect::CopySpell(Box::new(CopySpell {
        spell,
        controller,
        times: Num::Fixed(n),
        retarget,
        except: gx_ir::tokens::CopyExcept::default(),
    }))
}

fn compile(effects: Vec<Effect>) -> Result<String, String> {
    let row = layout::compile(&card(effects), &Subtypes::default())?;
    Ok(format!("{:?}", row.ops))
}

fn want(text: &str) -> String {
    format!("{:?}", assemble_text(text).expect("expected ops"))
}

/// CR 707.10: a copy of the target spell, controlled by the ability's controller.
#[test]
fn a_target_spell_is_copied() {
    let got = compile(vec![copy(ObjRef::Target(0), PlayerRef::You, 1, true)]);
    assert_eq!(got, Ok(want("COPY_STACK_OBJECT r1, r0, ctx.controller\nRET")));
}

/// CR 707.10, 112.2: the source itself, twice, each copy into its own register,
/// controlled by the target's last controller (read once, before the copies).
#[test]
fn the_source_is_copied_for_another_player_twice() {
    let got = compile(vec![copy(
        ObjRef::Source,
        PlayerRef::ControllerOf(ObjRef::Target(0)),
        2,
        true,
    )]);
    let ops = "GET r1, r0, #4\nCOPY_STACK_OBJECT r2, ctx.self, r1\n\
               COPY_STACK_OBJECT r3, ctx.self, r1\nRET";
    assert_eq!(got, Ok(want(ops)));
}

/// CR 707.10: the same-targets form makes the copy with the op that never asks
/// for new targets, once or counted.
#[test]
fn the_same_targets_form_uses_its_own_op() {
    let got = compile(vec![copy(ObjRef::Target(0), PlayerRef::You, 2, false)]);
    let ops = "COPY_STACK_OBJECT_SAME r1, r0, ctx.controller\n\
               COPY_STACK_OBJECT_SAME r2, r0, ctx.controller\nRET";
    assert_eq!(got, Ok(want(ops)));
}

/// Each refusal names its reason: the op flushes and suspends, so a loop's
/// body cannot hold it; a count that is not a constant waits for a loop.
#[test]
fn what_the_op_cannot_do_refuses_by_name() {
    let one = || copy(ObjRef::Target(0), PlayerRef::You, 1, true);
    let in_loop = Effect::ForEachPlayer(Box::new(ForEach {
        binding: 0,
        seats: Seats::Opponents,
        body: vec![one()],
    }));
    let x = Effect::CopySpell(Box::new(CopySpell {
        times: Num::X,
        ..match one() {
            Effect::CopySpell(c) => *c,
            _ => unreachable!(),
        }
    }));
    for (e, why) in [
        (in_loop, "engine:copy spell in a loop"),
        (x, "engine:copy spell times"),
        (copy(ObjRef::Target(0), PlayerRef::You, 4, true), "engine:copy spell times"),
    ] {
        assert_eq!(compile(vec![e]), Err(why.to_string()));
    }
}

/// CR 707.9, 707.10: a copy with exceptions is one op that holds the register, whether new targets may
/// be chosen, and the template; an ability among them refuses by name.
#[test]
fn a_copy_with_an_exception_names_its_template_in_the_op() {
    let with = |retarget, edit: fn(&mut gx_ir::tokens::CopyExcept)| {
        let mut e = copy(ObjRef::Target(0), PlayerRef::You, 1, retarget);
        if let Effect::CopySpell(x) = &mut e {
            edit(&mut x.except);
        }
        e
    };
    for retarget in [true, false] {
        let packed = gx_prog::copy::pack_op(1, retarget, 1);
        let text = format!("COPY_STACK_OBJECT_EXCEPT #{packed}, r0, ctx.controller\nRET");
        assert_eq!(compile(vec![with(retarget, |x| x.remove_supertypes = vec![gx_ir::filter::Supertype::Legendary])]), Ok(want(&text)));
    }
    assert_eq!(
        compile(vec![with(true, |x| x.this_ability = true)]),
        Err("engine:copy spell exceptions".to_string())
    );
}

/// CR 608.2h, 707.10: the spell may have left the stack when its own trigger
/// resolves, and the op makes no copy of it then: refused. The resolving spell
/// itself, and a trigger that copies its target, compile.
#[test]
fn a_trigger_that_copies_its_own_spell_refuses() {
    let on = |spell| {
        let one = copy(spell, PlayerRef::You, 1, true);
        let mut c = card(vec![one.clone()]);
        let [Ability::Spell(body)] = c.abilities.as_slice() else {
            panic!("one spell");
        };
        let event = TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        };
        let body = body.clone();
        c.abilities = vec![Ability::Triggered { event, body }];
        let trigger = layout::compile(&c, &Subtypes::default()).map(|_| ());
        (trigger, compile(vec![one]).map(|_| ()))
    };
    let why = "engine:copy spell from a trigger".to_string();
    assert_eq!(on(ObjRef::Source), (Err(why), Ok(())));
    assert_eq!(on(ObjRef::Target(0)), (Ok(()), Ok(())));
}

/// CR 702.40a: only the cast trigger of the spell itself copies it by a count.
#[test]
fn the_own_cast_trigger_copies_its_spell_by_a_count() {
    use gx_ir::arith::{Expr, History};
    use gx_ir::filter::PlayerSet;
    let counted = Num::Expr(Box::new(Expr::TurnHistory(
        PlayerSet::All,
        History::SpellsCast,
    )));
    let on = |spells| {
        let mut c = card(vec![Effect::CopySpell(Box::new(CopySpell {
            spell: ObjRef::Source,
            controller: PlayerRef::You,
            times: counted.clone(),
            retarget: true,
            except: gx_ir::tokens::CopyExcept::default(),
        }))]);
        let [Ability::Spell(body)] = c.abilities.as_slice() else {
            panic!("one spell");
        };
        let event = TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells,
        };
        let body = body.clone();
        c.abilities = vec![Ability::Triggered { event, body }];
        layout::compile(&c, &Subtypes::default()).map(|_| ())
    };
    assert_eq!(on(Filter::SameObject(ObjRef::Source)), Ok(()));
    assert_eq!(
        on(Filter::Any),
        Err("engine:copy spell from a trigger".to_string())
    );
}

/// CR 707.10, 608.2h: a cast trigger copies its triggering spell (`EventSubject`)
/// through its event group (retargetable, same targets, or counted); outside a
/// trigger it refuses by name.
#[test]
fn a_cast_trigger_copies_the_triggering_spell() {
    use gx_ir::arith::Expr;
    use gx_ir::filter::PlayerSet;
    let in_trigger = |times, retarget| {
        let mut c = card(vec![Effect::CopySpell(Box::new(CopySpell {
            spell: ObjRef::EventSubject,
            controller: PlayerRef::You,
            times,
            retarget,
            except: gx_ir::tokens::CopyExcept::default(),
        }))]);
        let [Ability::Spell(body)] = c.abilities.as_slice() else {
            panic!("one spell");
        };
        let event = TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::Any,
        };
        let mut body = body.clone();
        body.targets.clear();
        c.abilities = vec![Ability::Triggered { event, body }];
        let row = layout::compile(&c, &Subtypes::default())?;
        Ok::<String, String>(format!("{:?}", row.triggers[0].ops))
    };
    assert_eq!(
        in_trigger(Num::Fixed(1), true),
        Ok(want(
            "FOR_EACH_OBJ r0, #0, #3\nCOPY_STACK_OBJECT r1, r0, ctx.controller\nNEXT #0\nRET"
        ))
    );
    assert_eq!(
        in_trigger(Num::Fixed(1), false),
        Ok(want(
            "FOR_EACH_OBJ r0, #0, #3\nCOPY_STACK_OBJECT_SAME r1, r0, ctx.controller\nNEXT #0\nRET"
        ))
    );
    let cmdr = Num::Expr(Box::new(Expr::CommanderCasts(PlayerRef::You)));
    assert!(in_trigger(cmdr, true).is_ok());
    assert_eq!(
        compile(vec![copy(ObjRef::EventSubject, PlayerRef::You, 1, true)]),
        Err("engine:event subject outside a trigger".to_string())
    );
}

fn copy_to(spell: ObjRef, controller: PlayerRef, to: CopyTo) -> Effect {
    Effect::CopySpellTo(Box::new(CopySpellTo { spell, controller, to }))
}

/// CR 707.10e: the copy that targets a named object is one op that makes no
/// copy (its register dead) when the object is no legal target; CR 707.10d: one
/// such op for each member of a set, in a loop.
#[test]
fn a_copy_that_takes_its_target_is_one_op_for_one_object_or_each_of_a_set() {
    let one = copy_to(ObjRef::Target(0), PlayerRef::You, CopyTo::One(ObjRef::Source));
    assert_eq!(
        compile(vec![one]),
        Ok(want("COPY_STACK_OBJECT_TO r1, r0, ctx.self\nRET"))
    );
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Any,
    };
    let each = copy_to(ObjRef::Target(0), PlayerRef::You, CopyTo::Each(set));
    // The copies made are counted, a member that got none is passed over, and they are
    // ordered after the loop (CR 707.10d).
    let ops = "LOAD r2, #0\nFOR_EACH_OBJ r3, #0, #7\nCOPY_STACK_OBJECT_TO r1, r0, r3\n\
        JUMP_IF r1, #5\nJUMP #6\nADD r2, r2, #1\nNEXT #1\nORDER_COPIES r2\nRET";
    assert_eq!(compile(vec![each]), Ok(want(ops)));
}

/// CR 112.2, 707.10d: a copy another player controls is made by
/// `COPY_STACK_OBJECT_FOR`, which holds that player in its register on entry.
#[test]
fn a_copy_another_player_controls_loads_the_player_into_the_op_register() {
    let other = copy_to(ObjRef::Target(0), PlayerRef::ControllerOf(ObjRef::Target(0)), CopyTo::One(ObjRef::Source));
    let ops = compile(vec![other]).expect("compiles");
    let text = format!("{ops:?}");
    assert!(text.contains("opcode: 184"), "COPY_STACK_OBJECT_FOR (0xB8): {text}");
}

/// CR 115.7: the effect that changes the targets of the target spell is one
/// `CHANGE_TARGETS` of the spell's register.
#[test]
fn a_target_spell_has_its_targets_changed() {
    let got = compile(vec![Effect::ChangeTargets(ObjRef::Target(0))]);
    assert_eq!(got, Ok(want("CHANGE_TARGETS r0\nRET")));
}
