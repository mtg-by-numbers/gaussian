//! `KeywordAct::Manifest` compiles to `MANIFEST` ops (CR 701.40a, 701.40e,
//! 701.58a, 701.62a). Invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect, KeywordAct, ManifestKind};
use gx_ir::filter::{Filter, PlayerRef, Zone};
use gx_ir::value::Value;
use gx_prog::op::disassemble;

fn compile(who: PlayerRef, kind: ManifestKind, n: i32) -> Result<String, String> {
    compile_from(who, None, kind, n)
}

fn compile_from(
    who: PlayerRef,
    library: Option<PlayerRef>,
    kind: ManifestKind,
    n: i32,
) -> Result<String, String> {
    let ev = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::Any,
    };
    let a = KeywordAct::Manifest {
        who,
        library,
        kind,
        count: Value::Fixed(n),
    };
    let b = Body {
        effects: vec![Effect::KeywordAct(Box::new(a))],
        ..Default::default()
    };
    let row = layout::trigger_row(&ev, &b, &Subtypes::default())?;
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    Ok(text)
}

fn count(text: &str, op: &str) -> usize {
    text.lines().filter(|l| l.starts_with(op)).count()
}

/// Red on origin/main: the variant does not exist.
#[test]
fn a_manifest_is_one_op_for_the_player() {
    let text = compile(PlayerRef::You, ManifestKind::Manifest, 1).expect("compiles");
    assert_eq!(count(&text, "MANIFEST"), 1, "{text}");
    assert!(text.contains(", ctx.controller, #0"), "{text}");
}

/// CR 701.40a: the high byte of the player word is the library's player plus one.
#[test]
fn another_players_library_is_in_the_player_word() {
    let from = Some(PlayerRef::OwnerOf(gx_ir::filter::ObjRef::Source));
    let text = compile_from(PlayerRef::You, from, ManifestKind::Manifest, 1).expect("compiles");
    assert_eq!(count(&text, "MANIFEST"), 1, "{text}");
    assert!(text.contains(", #256"), "{text}");
    assert!(!text.contains(", ctx.controller, #0"), "{text}");
}

#[test]
fn a_cloak_and_a_dread_name_their_kind() {
    let cloak = compile(PlayerRef::You, ManifestKind::Cloak, 1).expect("compiles");
    assert!(cloak.contains(", ctx.controller, #1"), "{cloak}");
    let dread = compile(PlayerRef::You, ManifestKind::Dread, 1).expect("compiles");
    assert!(dread.contains(", ctx.controller, #2"), "{dread}");
}

#[test]
fn several_cards_are_a_loop_of_one_op() {
    let text = compile(PlayerRef::You, ManifestKind::Manifest, 3).expect("compiles");
    assert_eq!(count(&text, "MANIFEST"), 1, "{text}");
    assert_eq!(count(&text, "JUMP_IF_NOT"), 1, "{text}");
    assert_eq!(count(&text, "JUMP #"), 1, "{text}");
}

#[test]
fn a_count_below_one_does_nothing() {
    let text = compile(PlayerRef::You, ManifestKind::Manifest, 0).expect("compiles");
    assert_eq!(count(&text, "MANIFEST"), 0, "{text}");
}
