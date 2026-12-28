//! A card whose data holds a kind no reader knows is refused, wherever the kind stands (#7692).
//!
//! No list says which kinds are read: the reader of a part refuses what it does not read. This is
//! the proof that every reader does. A position holds a kind when the schema's own census
//! ([`Schema::ability`]) names it, so the positions come from the data. At each one, one at a time,
//! the kind is replaced by [`UNKNOWN`] and the card is lowered and compiled again. A card that
//! still compiles has a reader that ignores the part (`..`, `_ =>`), unless the lowered card carries
//! the word itself, as it does a subtype's name. A part that says nothing to
//! the game is dropped by its reader with a reason (`gx_front::fields::consume`); that reason is
//! the only one accepted here.
//!
//! As a test it takes one card for each kind in each place ([`Position::place`]).
//! `GX_UNKNOWN_KIND=all` takes every position of every compiled card.

gx_alloc::install!();

use crate::member_check::{Step, at_mut, kind, program};
use gx_compile::filter::Subtypes;
use gx_front::census::Schema;
use gx_front::json::Value;
use gx_front::ogram::FaceRec;
use gx_front::{fields, lower, ogram};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The environment variable that asks for every position.
const ALL: &str = "GX_UNKNOWN_KIND";
/// A kind the data never holds.
const UNKNOWN: &str = "NoSuchKind";

/// A place in a card's tree that holds a kind.
struct Position {
    face: usize,
    way: Vec<Step>,
    /// The value it holds names the kind by its one member, not by its text.
    member: bool,
    /// The tagged value around it, the path from there, and the kind.
    place: String,
}

/// Puts [`UNKNOWN`] at `p` of `tree`, and gives back what stood there.
fn put(tree: &mut Value, p: &Position, new: &str) -> String {
    let name = match at_mut(tree, &p.way) {
        Value::Obj(ms) if p.member => &mut ms[0].0,
        Value::Str(s) => s,
        v => unreachable!("not a kind: {v:?}"),
    };
    std::mem::replace(name, new.to_owned())
}

/// The nodes of `v` that may name a kind: a text, or an object of one member.
fn candidates(v: &Value, face: usize, way: &mut Vec<Step>, from: &str, out: &mut Vec<Position>) {
    let mut add = |member: bool, what: &str| {
        out.push(Position {
            face,
            way: way.clone(),
            member,
            place: format!("{from} {what}"),
        });
    };
    match v {
        Value::Str(s) => add(false, s),
        Value::Obj(ms) => {
            let tagged = v.get("kind").is_some();
            if ms.len() == 1 && !tagged {
                add(true, &ms[0].0);
            }
            let here = if tagged { kind(v) } else { from.to_owned() };
            for (i, (k, c)) in ms.iter().enumerate() {
                way.push(Step::Member(i));
                // The tag is the kind of this value, which stands where the value does.
                let from = if tagged && k == "kind" {
                    from.to_owned()
                } else {
                    format!("{here}.{k}")
                };
                candidates(c, face, way, &from, out);
                way.pop();
            }
        }
        Value::Arr(items) => {
            for (i, c) in items.iter().enumerate() {
                way.push(Step::Item(i));
                candidates(c, face, way, from, out);
                way.pop();
            }
        }
        _ => {}
    }
}

/// The positions of the abilities of `recs` that hold a kind, by the schema.
fn positions(schema: &Schema, recs: &mut [FaceRec]) -> Vec<Position> {
    let mut out = Vec::new();
    for (face, r) in recs.iter_mut().enumerate() {
        let Value::Obj(ms) = &r.card else { continue };
        let Some(m) = ms.iter().position(|(k, _)| k == "abilities") else {
            continue;
        };
        let mut all = Vec::new();
        candidates(&ms[m].1, face, &mut vec![Step::Member(m)], "", &mut all);
        all.retain(|p| {
            let was = put(&mut r.card, p, UNKNOWN);
            let mut kinds = BTreeSet::new();
            schema.ability(at_mut(&mut r.card, &p.way[..2]), &mut kinds);
            put(&mut r.card, p, &was);
            kinds.iter().any(|k| k.contains(UNKNOWN))
        });
        out.append(&mut all);
    }
    out
}

/// The path of `p` in `tree`, for the report.
fn path(tree: &Value, p: &Position) -> String {
    let mut v = tree;
    let mut out = String::new();
    for s in &p.way {
        v = match (v, s) {
            (Value::Obj(ms), Step::Member(i)) => {
                out += &format!(".{}", ms[*i].0);
                &ms[*i].1
            }
            (Value::Arr(a), Step::Item(i)) => {
                out += &format!("[{i}]");
                &a[*i]
            }
            _ => unreachable!("the way was read from this tree"),
        };
    }
    out
}

/// Whether the reader of the card dropped the part at `p`, or one around it, with a reason.
fn dropped(tree: &Value, p: &Position, led: &fields::Ledger) -> bool {
    let mut v = tree;
    p.way.iter().any(|s| {
        v = match (v, s) {
            (Value::Obj(ms), Step::Member(i)) => &ms[*i].1,
            (Value::Arr(a), Step::Item(i)) => &a[*i],
            _ => unreachable!("the way was read from this tree"),
        };
        led.is_consumed(v)
    })
}

/// Whether the lowered card still holds the unknown word: a name (a subtype, CR 205.3) is read by
/// carrying it, and the compiler gives a name it has not met a number of its own.
fn carried(schema: &Schema, recs: &[FaceRec]) -> bool {
    lower::judge_card(schema, &recs.iter().collect::<Vec<_>>())
        .is_ok_and(|l| format!("{:?}{:?}", l.card, l.faces).contains(UNKNOWN))
}

/// A position whose unknown kind the card compiles with, and whether its program is the same.
fn ignored(
    schema: &Schema,
    recs: &mut [FaceRec],
    st: &Subtypes,
    todo: &[Position],
) -> Vec<(String, bool, String)> {
    let base = program(schema, recs, st);
    let mut out = Vec::new();
    for p in todo {
        let was = put(&mut recs[p.face].card, p, UNKNOWN);
        let now = program(schema, recs, st).filter(|_| !carried(schema, recs));
        put(&mut recs[p.face].card, p, &was);
        if now.is_none() {
            continue;
        }
        let tree = &recs[p.face].card;
        let ((), led) = fields::armed(tree, || {
            let _ = lower::judge_card(schema, &recs.iter().collect::<Vec<_>>());
        });
        if !dropped(tree, p, &led) {
            let id = &recs[p.face].oracle_id[..8];
            let at = format!("{id} {}{}", p.face, path(tree, p));
            out.push((p.place.clone(), now == base, at));
        }
    }
    out
}

#[test]
fn an_unknown_kind_is_refused_wherever_it_stands() {
    let Some(dir) = ogram::default_dir() else {
        println!("unknown kind: SKIP: {}", ogram::ABSENT);
        return;
    };
    let all = std::env::var(ALL).is_ok_and(|v| v == "all");
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let lowered: BTreeSet<&str> = cards.iter().map(|l| l.oracle_id.as_str()).collect();
    let mut faces: BTreeMap<String, Vec<FaceRec>> = BTreeMap::new();
    rel.faces(|r, _| {
        if r.pool && lowered.contains(r.oracle_id.as_str()) {
            faces.entry(r.oracle_id.clone()).or_default().push(r.clone());
        }
    })
    .expect("the faces decode");
    let faces: Vec<Vec<FaceRec>> = faces.into_values().collect();
    let (next, tried, compiled) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let (seen, found) = (
        Mutex::new(BTreeSet::<String>::new()),
        Mutex::new(BTreeMap::<String, (bool, Vec<String>)>::new()),
    );
    // A change may make the front end panic: that is a refusal here, and not worth a trace.
    std::panic::set_hook(Box::new(|_| {}));
    std::thread::scope(|sc| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) {
            sc.spawn(|| {
                let schema = Schema::new(&rel.schema).expect("the schema");
                let st = Subtypes::default();
                st.set_card_names(
                    (cards.iter().enumerate()).map(|(i, l)| (l.name.as_str(), i as u16 + 1)),
                );
                while let Some(recs) = faces.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut recs = recs.clone();
                    recs.sort_by_key(|r| r.face_index);
                    if program(&schema, &recs, &st).is_none() {
                        continue;
                    }
                    compiled.fetch_add(1, Ordering::Relaxed);
                    let mut todo = positions(&schema, &mut recs);
                    if !all {
                        let mut seen = seen.lock().expect("no panic under the lock");
                        todo.retain(|p| seen.insert(p.place.clone()));
                    }
                    tried.fetch_add(todo.len(), Ordering::Relaxed);
                    for (place, same, at) in ignored(&schema, &mut recs, &st, &todo) {
                        let mut found = found.lock().expect("no panic under the lock");
                        let f = found.entry(place).or_insert((true, Vec::new()));
                        f.0 &= same;
                        f.1.push(at);
                    }
                }
            });
        }
    });
    let _ = std::panic::take_hook();
    let (tried, compiled) = (tried.into_inner(), compiled.into_inner());
    let found = found.into_inner().expect("no panic under the lock");
    println!("unknown kind: {compiled} cards compile, {tried} positions tried");
    for (place, (same, ids)) in &found {
        let what = if *same { "ignored" } else { "read as another" };
        println!("@ {}\t{what}\t{place}\t{}", ids.len(), ids[..ids.len().min(4)].join(" | "));
    }
    assert!(compiled > 0 && tried > 0, "no position was tried");
    assert!(
        found.is_empty(),
        "an unknown kind compiles in {} places: the reader of each ignores it; refuse what is not \
         read, or drop it with a reason (`gx_front::fields::consume`)",
        found.len()
    );
}
