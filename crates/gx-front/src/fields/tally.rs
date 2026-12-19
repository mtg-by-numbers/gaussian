//! The census's field tally (#3536 part 2): while [`tallied`] runs, every face
//! the lowering judges through [`face`] is lowered under an armed [`Ledger`]
//! and the paths of its members present and not read are kept, by Oracle id
//! and face index. `gx-compile`'s census test counts them per compiled card
//! and holds each card's count as its ceiling (`census.counts`, `unread-card`).
//!
//! Off (no [`tallied`] on the thread), [`face`] is one thread-local check.

use super::{Ledger, armed, consume};
use crate::json::Value;
use core::cell::RefCell;
use std::collections::BTreeMap;

/// Unread member paths ([`Ledger::unread`]) by `(Oracle id, face index)`.
pub type Tally = BTreeMap<(String, i64), Vec<String>>;

thread_local! {
    static TALLY: RefCell<Option<Tally>> = const { RefCell::new(None) };
}

/// Runs `f` with the tally on for this thread, returning its result and every
/// face [`face`] lowered meanwhile. A face lowered twice keeps its last paths.
/// Restores the previous tally after `f`, also on panic.
pub fn tallied<R>(f: impl FnOnce() -> R) -> (R, Tally) {
    struct Restore(Option<Tally>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TALLY.with(|t| *t.borrow_mut() = self.0.take());
        }
    }
    let mut guard = Restore(TALLY.with(|t| t.borrow_mut().replace(Tally::new())));
    let out = f();
    let got = TALLY.with(|t| core::mem::replace(&mut *t.borrow_mut(), guard.0.take()));
    (out, got.unwrap_or_default())
}

/// Whether a [`tallied`] run is on for this thread.
pub fn is_tallying() -> bool {
    TALLY.with(|t| t.borrow().is_some())
}

/// Runs the lowering `f` of one face whose card IR is `root`; inside
/// [`tallied`], under an armed ledger, keeping `root`'s unread member paths.
/// The card's `name` and `schema_version` are the record's, not the
/// lowering's, and every presentation `reminder` flag ([`reminders`]) is
/// consumed first.
pub fn face<R>(oracle_id: &str, face_index: i64, root: &Value, f: impl FnOnce() -> R) -> R {
    if !is_tallying() {
        return f();
    }
    let (out, ledger): (R, Ledger) = armed(root, || {
        if let Some(n) = root.get("name") {
            consume(
                n,
                "#3536: the face's name is the record's (`FaceRec::name`)",
            );
        }
        if let Some(v) = root.get("schema_version") {
            consume(
                v,
                "#3536: the schema version is the release's, pinned when it opens",
            );
        }
        reminders(root);
        f()
    });
    let paths = ledger.unread(root);
    TALLY.with(|t| {
        if let Some(t) = t.borrow_mut().as_mut() {
            t.insert((oracle_id.to_owned(), face_index), paths);
        }
    });
    out
}

/// Consumes the `reminder` flag of every `WithPresentation` and `WithReminder`
/// under `v`: it marks printed reminder text, which has no game function
/// (CR 207.2, 207.2a). Matches the tree directly, so it credits no other member.
fn reminders(v: &Value) {
    match v {
        Value::Obj(m) => {
            let kind = m.iter().find(|(k, _)| k == "kind").map(|(_, k)| k);
            if matches!(kind, Some(Value::Str(k)) if k == "WithPresentation" || k == "WithReminder")
                && let Some((_, Value::Obj(args))) = m.iter().find(|(k, _)| k == "args")
                && let Some((_, flag)) = args.iter().find(|(k, _)| k == "reminder")
            {
                consume(
                    flag,
                    "CR 207.2a: reminder text is italic text with no game function",
                );
            }
            m.iter().for_each(|(_, x)| reminders(x));
        }
        Value::Arr(xs) => xs.iter().for_each(reminders),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    #[test]
    fn a_face_outside_a_tally_is_not_armed_or_kept() {
        let v = parse(br#"{"a":1}"#).expect("parse");
        assert!(!face("x", 0, &v, super::super::is_armed));
        let ((), t) = tallied(|| {});
        assert!(t.is_empty());
    }

    #[test]
    fn a_tally_keeps_each_faces_unread_paths_and_restores_after() {
        let v =
            parse(br#"{"name":"n","schema_version":1,"a":1,"b":{"c":2,"d":3}}"#).expect("parse");
        let ((), t) = tallied(|| {
            face("x", 0, &v, || {
                let _ = v.get("a");
                let _ = v.get("b").and_then(|b| b.get("c"));
            });
            face("x", 1, &v, || ());
        });
        assert_eq!(t[&("x".into(), 0)], ["b.d"]);
        assert_eq!(t[&("x".into(), 1)], ["a", "b"]);
        assert!(!is_tallying());
    }

    #[test]
    fn a_reminder_flag_is_consumed_and_nothing_beside_it() {
        let v = parse(
            br#"{"abilities":[{"kind":"WithPresentation","args":{"ability":1,"label":"L","reminder":true}},
            {"kind":"Keyword","args":{"kind":"WithReminder","args":{"keyword":2,"reminder":false}}}]}"#,
        )
        .expect("parse");
        let ((), t) = tallied(|| face("x", 0, &v, || ()));
        assert_eq!(t[&("x".into(), 0)], ["abilities"]);
        let ((), t) = tallied(|| {
            face("x", 0, &v, || {
                for a in v.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
                    let (_, x) = (a.get("kind"), a.get("args"));
                    let _ = x.map(|x| (x.get("kind"), x.get("args")));
                }
            });
        });
        assert_eq!(
            t[&("x".into(), 0)],
            [
                "abilities[0].args.ability",
                "abilities[0].args.label",
                "abilities[1].args.args.keyword"
            ]
        );
    }
}
