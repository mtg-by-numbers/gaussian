//! Front-end lowering of "whenever you copy a spell" (CR 707.10, 603.2): the
//! `Spell` event `Copy` lowers to `TriggerEvent::Copies`, the copy's controller
//! and the spell filter; a copy is not a cast, so the two stay two events.

gx_alloc::install!();

use gx_front::ir::ability::TriggerEvent;
use gx_front::ir::filter::{PlayerRef, PlayerSet};
use gx_front::json::parse;
use gx_front::lower::ability::trigger_event;

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn ev(kind: &str) -> Result<TriggerEvent, String> {
    let s = format!(
        r#"{{"Spell":{{"event":"{kind}","players":{YOU},"spells":{{"kind":"Any"}}}}}}"#
    );
    trigger_event(&parse(s.as_bytes()).expect("sample JSON parses"))
}

/// CR 707.10: the copy event is its own variant, never the cast one.
#[test]
fn a_copy_event_lowers_to_copies() {
    let Ok(TriggerEvent::Copies { players, .. }) = ev("Copy") else {
        panic!("copy event refused: {:?}", ev("Copy"));
    };
    assert_eq!(players, PlayerSet::One(PlayerRef::You));
    assert!(matches!(ev("Cast"), Ok(TriggerEvent::Cast { .. })));
}
