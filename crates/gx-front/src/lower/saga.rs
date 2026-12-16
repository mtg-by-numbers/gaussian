//! `gx-front::lower::saga`: Saga chapter abilities (CR 715.2).
//!
//! A Saga face is one face with one `Ability::Saga { chapters }` node (bare or
//! inside `WithPresentation`); each chapter is an ordinary triggered ability
//! whose event is `{"SagaChapter": N}`. Lowering flattens the node into one
//! `Ability::Triggered` per chapter, in printed order, each through the
//! shared triggered-ability lowering (so its announcement, intervening "if"
//! and limits are checked as for any trigger); the event itself lowers to
//! [`TriggerEvent::Chapter`]. The node holds no other field. A chapter that
//! is not a triggered ability on a chapter event, or a number outside
//! `1..=15`, refuses `shape:chapter`.
//!
//! Design: [design-layouts-1204.md](../../../../.spike/design-layouts-1204.md) 2.4.

use super::{Refusal, args, kind, push_ability, shape};
use crate::json::Value;
use gx_ir::ability::TriggerEvent;
use gx_ir::card::Card;

/// The most chapters the engine counts (the IR's `Chapter(u8)`, CR 715.2c).
const MAX_CHAPTER: i64 = 15;

/// The `Saga` node's args if `a` (through any `WithPresentation`) is one.
fn unwrap_saga(mut a: &Value) -> Option<&Value> {
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    (kind(a) == Some("Saga")).then(|| args(a))
}

/// The chapters of `a` when it is a Saga node (through any `WithPresentation`).
pub(crate) fn saga_chapters(a: &Value) -> Option<&[Value]> {
    unwrap_saga(a)?.get("chapters")?.arr()
}

/// Whether `a` is a triggered ability on a chapter event.
fn is_chapter(a: &Value) -> bool {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        match args(a).get("ability") {
            Some(x) => a = x,
            None => return false,
        }
    }
    kind(a) == Some("Triggered")
        && args(a)
            .get("event")
            .is_some_and(|e| e.get("SagaChapter").is_some())
}

/// Pushes the chapters of `a` onto `card` when it is a Saga node, `None`
/// for any other ability.
pub(crate) fn push(card: &mut Card, one_shot: bool, a: &Value) -> Option<Result<(), Refusal>> {
    let saga = unwrap_saga(a)?;
    Some(chapters(card, one_shot, saga))
}

fn chapters(card: &mut Card, one_shot: bool, saga: &Value) -> Result<(), Refusal> {
    let list = saga
        .get("chapters")
        .and_then(Value::arr)
        .filter(|l| !l.is_empty())
        .ok_or_else(|| shape("chapter"))?;
    let mut before: Option<&Value> = None;
    for ch in list {
        if !is_chapter(ch) {
            return Err(shape("chapter"));
        }
        // Wrong lowering the scenario crate turns on (docs/hld/16-scenarios.md): a
        // chapter that has the same effect as the one before it is left out.
        let twin = before.is_some_and(|b| args(b).get("body") == args(ch).get("body"));
        before = Some(ch);
        if twin && crate::toggle::on("chapters-with-one-effect-lower-once") {
            continue;
        }
        push_ability(card, one_shot, ch)?;
    }
    Ok(())
}

/// The chapter event `{"SagaChapter": n}`'s argument `n` (CR 715.2a).
pub(crate) fn event(n: &Value) -> Result<TriggerEvent, Refusal> {
    n.int()
        .filter(|n| (1..=MAX_CHAPTER).contains(n))
        .and_then(|n| u8::try_from(n).ok())
        .map(TriggerEvent::Chapter)
        .ok_or_else(|| shape("chapter"))
}
