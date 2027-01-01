//! `gx-front::lower::lanes::core_word`: the CORE-3 lane's lowering. A choice
//! between two words with no rules meaning as a permanent enters
//! (CR 614.12b, 607.2f), and the abilities preceded by one of those words
//! (CR 607.2m, 614.12b). Every other shape falls through to the shared
//! lowering, and the lane keeps its own code in this one file (SEAM-M1).
//!
//! A `Replacement` whose `active` is `SourceEntering` and whose body is one
//! `ChooseValue` of kind `Word` lowers to [`Choose::Word`](gx_ir::enter::Choose):
//! the words have no rules meaning, so the IR keeps only how many there are,
//! and the engine offers an index per word. The choice is the face's when its
//! terms are its controller's, exactly one, with no exceptions, and its
//! options are two words; every other word choice refuses
//! `shape:word choice of n`.
//!
//! A `Conditional` whose condition is `ChosenWord` lowers its one `then`
//! ability to [`Ability::Anchored`], whose `word` is the index of that word in
//! the face's own choice: the words are the release's, so the index is
//! resolved against the face's entry (`face_words`, installed around every
//! ability of a face by `lower::lower_face`). A word the face does not offer
//! refuses `shape:anchor word unknown`, and an `otherwise` branch refuses
//! `shape:anchor otherwise`: only the abilities preceded by the chosen word
//! function (CR 607.2m), so there is no second branch to lower.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::statics::is_inert;
use crate::lower::{Refusal, args, empty, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::enter::{Choose, Entry};
use gx_ir::statics::StaticCond;
use std::cell::RefCell;

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

thread_local! {
    /// The words of the face being lowered, in its choice's order: what a
    /// `ChosenWord` condition's word indexes into (CR 607.2f, 607.2m).
    static WORDS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` with `words` as the words of the face being lowered, and restores
/// the previous list on the way out. `lower::lower_face` installs a face's own
/// words once, around the lowering of all its abilities.
pub fn with_words<R>(words: Vec<String>, f: impl FnOnce() -> R) -> R {
    struct Restore(Vec<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let old = std::mem::take(&mut self.0);
            WORDS.with(|w| *w.borrow_mut() = old);
        }
    }
    let _restore = Restore(WORDS.with(|w| w.replace(words)));
    f()
}

/// The words of the entry choice in a face's abilities `abs`, in order: the
/// two `Text` options of its one word choice, empty when it makes none or
/// makes a choice this lane refuses (the face refuses on that shape anyway).
pub fn face_words(abs: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for a in abs {
        let mut a = a;
        while kind(a) == Some("WithPresentation") {
            match args(a).get("ability") {
                Some(x) => a = x,
                None => break,
            }
        }
        if let Some(op) = word_choice(args(a))
            && let Some(o) = options(op)
        {
            out = o;
            break;
        }
    }
    out
}

/// The `Text` options of the word choice `op`, in order; empty when any
/// option is not a word.
fn options(op: &Value) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for o in op.get("terms")?.get("options")?.arr()? {
        if kind(o) != Some("Text") {
            return None;
        }
        out.push(o.get("args").and_then(Value::str)?.to_owned());
    }
    Some(out)
}

/// One ability, before `WithPresentation` is unwrapped: a word entry, or the
/// abilities preceded by a word.
fn ability(a: &Value) -> Answer<Ability> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    match kind(a) {
        Some("Conditional") if kind(args(a).get("condition")?) == Some("ChosenWord") => {
            Some(anchored(args(a)))
        }
        Some("Replacement") => word_choice(args(a)).map(|op| entry(args(a), op)),
        _ => None,
    }
}

/// The abilities a `Conditional` on `ChosenWord` lowers to when its one `then`
/// ability is a trigger on several events ("each of your main phases",
/// CR 505.1, 603.2): one anchored ability for each event, the same word on
/// all of them (CR 607.2m). `None` for any other shape.
pub fn anchored_split(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Conditional") || kind(x.get("condition")?) != Some("ChosenWord") {
        return None;
    }
    let [one] = x.get("then")?.arr()? else {
        return None;
    };
    let abs = crate::lower::anyof::abilities(one)?;
    Some(abs.and_then(|abs| {
        let word = word_index(args(x.get("condition").unwrap_or(&Value::Null)))?;
        if !empty(x.get("otherwise")) {
            return Err(shape("anchor otherwise"));
        }
        // Wrong lowering (scenario mutant): only the first alternative is anchored.
        let keep = if crate::toggle::on("anchored-main-phase-first-only") {
            1
        } else {
            usize::MAX
        };
        abs.into_iter()
            .take(keep)
            .map(|ability| of_word(word, ability))
            .collect()
    }))
}

/// The arguments of the `ChooseValue` of kind `Word` in the body of a
/// `SourceEntering` replacement `x`, if it makes one.
fn word_choice(x: &Value) -> Option<&Value> {
    if x.get("active").and_then(Value::str) != Some("SourceEntering") {
        return None;
    }
    let ins = x.get("body")?.get("instructions")?.arr()?;
    ins.iter().find_map(|i| {
        let op = args(i).get("operation")?;
        let a = args(op);
        (kind(op) == Some("ChooseValue") && a.get("kind").and_then(Value::str) == Some("Word"))
            .then_some(a)
    })
}

/// Whether the result number `r` is one no instruction reads: the word kept is named by its text.
fn unread(r: &Value) -> bool {
    r.int().is_some_and(|r| r >= 0x8000_0000)
}

/// The entry a `Word` choice `op` of replacement `x` lowers to (CR 614.12b,
/// 607.2f): one choice between its `n` words as the source itself enters, and
/// nothing else in the body.
fn entry(x: &Value, op: &Value) -> Result<Ability, Refusal> {
    let terms = op.get("terms").unwrap_or(&Value::Null);
    let n = terms
        .get("options")
        .and_then(Value::arr)
        .map_or(0, <[_]>::len);
    let refuse = || shape(&format!("word choice of {n}"));
    if options(op).is_none_or(|o| o.len() != 2) {
        return Err(refuse());
    }
    let one = terms
        .get("count")
        .and_then(|c| c.get("Exactly"))
        .is_some_and(|e| kind(e) == Some("Constant") && args(e).int() == Some(1));
    let plain = ["except", "ordered", "random", "secret", "unchosen"]
        .iter()
        .all(|k| terms.get(k).is_none_or(is_inert));
    let by_you = op
        .get("choosers")
        .is_some_and(|c| kind(c) == Some("One") && kind(args(c)) == Some("AbilityController"));
    let sole = matches!(
        x.get("body")
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr),
        Some([i]) if kind(i) == Some("Effect") && args(i).get("result").is_some_and(unread)
    );
    if !one || !plain || !by_you || !sole {
        return Err(refuse());
    }
    if !crate::lower::enter::own_entering(x.get("event")) {
        return Err(shape("word choice event"));
    }
    Ok(Ability::Enter(Box::new(Entry {
        choose: Some(Choose::Word(2)),
        ..Entry::default()
    })))
}

/// The index of the word `w` in the face's own choice, or
/// `shape:anchor word unknown` (CR 607.2f, 607.2m).
fn word_index(w: &Value) -> Result<u8, Refusal> {
    let unknown = || shape("anchor word unknown");
    let word = w.str().ok_or_else(unknown)?;
    let at = WORDS.with(|words| words.borrow().iter().position(|x| x == word));
    at.and_then(|i| u8::try_from(i).ok()).ok_or_else(unknown)
}

/// The ability a `Conditional` whose condition is `ChosenWord` `x` lowers to:
/// its one `then` ability, anchored to that word's index (CR 607.2m).
fn anchored(x: &Value) -> Result<Ability, Refusal> {
    let condition = x.get("condition").unwrap_or(&Value::Null);
    let word = word_index(args(condition))?;
    if !empty(x.get("otherwise")) {
        return Err(shape("anchor otherwise"));
    }
    let Some([one]) = x.get("then").and_then(Value::arr) else {
        return Err(shape("anchor then list"));
    };
    of_word(word, super::super::ability::ability(one)?)
}

/// `ability` for the word of index `word` alone (CR 607.2m): a static ability is one under the condition that
/// the word was chosen (CR 611.3a), any other is anchored to it.
fn of_word(word: u8, ability: Ability) -> Result<Ability, Refusal> {
    let Ability::Static(mut s) = ability else {
        return Ok(Ability::Anchored {
            word,
            ability: Box::new(ability),
        });
    };
    // A second condition has no place yet.
    if s.cond.replace(StaticCond::ChosenWord(word)).is_some() {
        return Err(shape("anchor word on Static"));
    }
    Ok(Ability::Static(s))
}
