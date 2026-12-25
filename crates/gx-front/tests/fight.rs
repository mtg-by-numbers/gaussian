//! The M1P-12b lane's lowering of modes and losing the game
//! (`gx_front::lower::lanes::m1p_fight`): a "choose one" trigger whose modes'
//! availability is `Unchosen(ThisTurn | ThisGame)` lowers to a body led by
//! `Effect::ModesUnchosen` before its `Modal` (CR 700.2b, 603.3c);
//! "you lose the game" by the controller lowers to `Effect::LoseGame` (CR
//! 104.3e), by anyone else refuses by shape.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// "You draw a card" as one body instruction.
const DRAW: &str = r#"{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}"#;

/// "<actor> loses the game" as one body instruction.
fn lose(actor: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"Keyword","args":{{"action":"LoseGame","actor":{{"kind":"One","args":{{"kind":"{actor}"}}}}}}}}}}}}"#
    )
}

/// One mode whose body is `instr`.
fn mode(instr: &str) -> String {
    format!(
        r#"{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{instr}]}},"requires":null,"weight":1}}"#
    )
}

/// An enchantment with one upkeep trigger: "choose one" of `modes` with
/// availability `avail`, and intervening "if" `cond`.
fn card(avail: &str, modes: &[String], cond: &str) -> FaceRec {
    let options = modes.join(",");
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{{"kind":"Triggered","args":{{"event":{{"Turn":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"point":"UpkeepBegins"}}}},"intervening_if":{cond},"limits":{{"per_turn":null,"total":null}},"body":{{"instructions":[]}},"announcement":{{"targets":[],"modes":{{"budget":null,"count":{{"maximum":{{"kind":"Constant","args":1}},"minimum":{{"kind":"Constant","args":1}}}},"mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},"options":[{options}],"rules":{{"acceptance":"Required","availability":{avail},"repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}}}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The lowered trigger's body effects, or the refusal.
fn body(c: &FaceRec) -> Result<Vec<Effect>, String> {
    let c = lower::lower(c)?;
    match &c.abilities[..] {
        [Ability::Triggered { body, .. }] => Ok(body.effects.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

/// CR 700.2b: "that hasn't been chosen this turn" and "that hasn't been
/// chosen" lead the modal body with their memory.
#[test]
fn unchosen_modes_lead_the_modal_body() {
    for (avail, this_turn) in [
        (r#"{"Unchosen":"ThisTurn"}"#, true),
        (r#"{"Unchosen":"ThisGame"}"#, false),
    ] {
        let got = body(&card(
            avail,
            &[mode(DRAW), mode(&lose("AbilityController"))],
            "null",
        ))
        .expect("lowers");
        assert!(
            matches!(&got[..], [Effect::ModesUnchosen { this_turn: t }, Effect::Modal(m)]
                if *t == this_turn && m.modes.len() == 2),
            "{got:?}"
        );
        let Effect::Modal(m) = &got[1] else {
            unreachable!()
        };
        assert_eq!(
            m.modes[1].1,
            [Effect::LoseGame(PlayerSet::One(PlayerRef::You))],
            "CR 104.3e"
        );
    }
}

/// Any availability keeps the plain modal body.
#[test]
fn any_availability_has_no_memory() {
    let got = body(&card(r#""Any""#, &[mode(DRAW), mode(DRAW)], "null")).expect("lowers");
    assert!(matches!(&got[..], [Effect::Modal(_)]), "{got:?}");
}

/// CR 603.2, 104.3e: the player the event names loses; a player named another
/// way refuses by shape.
#[test]
fn the_events_player_loses_and_another_loser_refuses() {
    let modes = |who: &str| card(r#""Any""#, &[mode(DRAW), mode(&lose(who))], "null");
    let got = body(&modes("EventSubject")).expect("lowers");
    let [Effect::Modal(m)] = &got[..] else {
        panic!("{got:?}");
    };
    assert_eq!(
        m.modes[1].1,
        [Effect::LoseGame(PlayerSet::One(PlayerRef::EventSubject))]
    );
    let err = body(&modes("ActivePlayer")).expect_err("refused");
    assert!(err.contains("lose game actor"), "{err}");
}
