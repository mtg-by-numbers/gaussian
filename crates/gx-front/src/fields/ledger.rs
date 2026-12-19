//! Thread-local read log, copy-fallback digest and [`Ledger`] queries for
//! [`crate::fields`].

use super::is_present;
use crate::json::Value;
use core::cell::{Cell, RefCell};
use core::panic::Location;
use std::collections::{BTreeMap, BTreeSet};

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// How a present member was credited by the ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Credit {
    /// Read on the original tree by pointer address (`Value::get` or `fields::read`).
    ByAddr,
    /// Read on a cloned or rewritten tree, matched by `(key, digest(value))`.
    ByCopy,
    /// Credited by `fields::consume` on this value or an ancestor.
    Consumed,
}

/// One recorded [`super::consume`] call site, with its file, line, reason and count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsumeSite {
    pub file: &'static str,
    pub line: u32,
    pub why: &'static str,
    pub count: usize,
}

type ConsumeEntry = (usize, &'static str, u32, &'static str);

#[derive(Default)]
struct Active {
    orig_addrs: Vec<usize>,
    reads: Vec<usize>,
    copy_reads: Vec<(String, u64)>,
    consumes: Vec<ConsumeEntry>,
}

impl Active {
    const fn new() -> Self {
        Self {
            orig_addrs: Vec::new(),
            reads: Vec::new(),
            copy_reads: Vec::new(),
            consumes: Vec::new(),
        }
    }
}

struct Slot {
    armed: Cell<bool>,
    state: RefCell<Active>,
}

impl Slot {
    const fn new() -> Self {
        Self {
            armed: Cell::new(false),
            state: RefCell::new(Active::new()),
        }
    }

    #[cold]
    #[inline(never)]
    fn record_get(&self, k: &str, v: &Value) {
        let a = addr(v);
        let mut st = self.state.borrow_mut();
        st.reads.push(a);
        if st.orig_addrs.binary_search(&a).is_err() {
            st.copy_reads.push((k.to_owned(), digest(v)));
        }
    }

    #[cold]
    #[inline(never)]
    fn record_read(&self, v: &Value) {
        self.state.borrow_mut().reads.push(addr(v));
    }

    #[cold]
    #[inline(never)]
    fn record_consume(&self, v: &Value, why: &'static str, loc: &'static Location<'static>) {
        self.state
            .borrow_mut()
            .consumes
            .push((addr(v), loc.file(), loc.line(), why));
    }
}

thread_local! {
    static LEDGER: Slot = const { Slot::new() };
}

#[inline]
pub(crate) fn addr(v: &Value) -> usize {
    core::ptr::from_ref(v) as usize
}

/// Whether the thread-local field ledger is currently armed.
#[inline]
pub fn is_armed() -> bool {
    LEDGER.with(|slot| slot.armed.get())
}

/// Fast-path hook called by [`Value::get`]. Unarmed, costs one TLS load.
#[inline]
pub(crate) fn on_get(k: &str, v: &Value) {
    LEDGER.with(|slot| {
        if slot.armed.get() {
            slot.record_get(k, v);
        }
    });
}

/// The lengths of the read log and the copy-read log (`0` unarmed): a
/// [`super::Mark`].
pub(crate) fn reads_len() -> (usize, usize) {
    LEDGER.with(|slot| {
        if slot.armed.get() {
            let st = slot.state.borrow();
            (st.reads.len(), st.copy_reads.len())
        } else {
            (0, 0)
        }
    })
}

/// What was read after the [`super::Mark`] `since`: the addresses, and each
/// copy read's `(key, digest)`, both sorted.
pub(crate) fn reads_since((r, c): (usize, usize)) -> (Vec<usize>, Vec<(String, u64)>) {
    LEDGER.with(|slot| {
        let st = slot.state.borrow();
        let mut a = st.reads.get(r..).unwrap_or(&[]).to_vec();
        let mut k = st.copy_reads.get(c..).unwrap_or(&[]).to_vec();
        a.sort_unstable();
        k.sort_unstable();
        (a, k)
    })
}

#[inline]
pub(crate) fn on_read(v: &Value) {
    LEDGER.with(|slot| {
        if slot.armed.get() {
            slot.record_read(v);
        }
    });
}

/// Hook called by [`Value::obj`]: a one-member object is an externally tagged
/// enum (`{"Turn": {..}}`), and taking its members reads its tag, so the
/// member is credited, as [`Value::get`] of its tag would (so on a cloned or
/// rewritten tree it is credited by copy); its own members still need their
/// reads. A wider object's members are credited only by their own reads.
#[inline]
pub(crate) fn on_obj(members: &[(String, Value)]) {
    if let [(k, v)] = members {
        on_get(k, v);
    }
}

#[inline]
pub(crate) fn on_consume(v: &Value, why: &'static str, loc: &'static Location<'static>) {
    LEDGER.with(|slot| {
        if slot.armed.get() {
            slot.record_consume(v, why, loc);
        }
    });
}

fn collect_member_addrs(v: &Value, out: &mut Vec<usize>) {
    match v {
        Value::Obj(members) => {
            for (_, child) in members {
                out.push(addr(child));
                collect_member_addrs(child, out);
            }
        }
        Value::Arr(items) => items.iter().for_each(|x| collect_member_addrs(x, out)),
        _ => {}
    }
}

/// Runs `f` with the thread-local field ledger armed over `root`, returning
/// `f`'s result alongside the finished [`Ledger`]. Restores state on panic.
pub fn armed<R>(root: &Value, f: impl FnOnce() -> R) -> (R, Ledger) {
    struct Restore(bool, Active);
    impl Drop for Restore {
        fn drop(&mut self) {
            LEDGER.with(|slot| {
                slot.armed.set(self.0);
                *slot.state.borrow_mut() = core::mem::take(&mut self.1);
            });
        }
    }

    let mut orig_addrs = Vec::new();
    collect_member_addrs(root, &mut orig_addrs);
    orig_addrs.sort_unstable();
    let fresh = Active {
        orig_addrs,
        ..Active::new()
    };

    let guard = LEDGER.with(|slot| {
        Restore(
            slot.armed.replace(true),
            core::mem::replace(&mut *slot.state.borrow_mut(), fresh),
        )
    });

    let result = f();
    let finished = LEDGER.with(|slot| core::mem::take(&mut *slot.state.borrow_mut()));
    drop(guard);
    (result, Ledger::from_active(finished))
}

/// Runs a speculative lowering hook; if it returns `None` (or panics), rolls
/// back every read, copy read and consume recorded during the call.
pub fn attempt<R>(f: impl FnOnce() -> Option<R>) -> Option<R> {
    if !is_armed() {
        return f();
    }
    struct Rollback((usize, usize, usize), bool);
    impl Drop for Rollback {
        fn drop(&mut self) {
            if !self.1 {
                LEDGER.with(|slot| {
                    let mut st = slot.state.borrow_mut();
                    st.reads.truncate(self.0.0);
                    st.copy_reads.truncate(self.0.1);
                    st.consumes.truncate(self.0.2);
                });
            }
        }
    }

    let mark = LEDGER.with(|slot| {
        let st = slot.state.borrow();
        (st.reads.len(), st.copy_reads.len(), st.consumes.len())
    });
    let mut guard = Rollback(mark, false);
    let out = f();
    if out.is_some() {
        guard.1 = true;
    }
    out
}

/// Immutable record of the reads and consumes observed during one [`armed`] run.
#[derive(Clone, Debug, Default)]
pub struct Ledger {
    read_addrs: BTreeSet<usize>,
    copy_reads: BTreeMap<String, BTreeSet<u64>>,
    consumed_addrs: BTreeSet<usize>,
    consume_sites: Vec<ConsumeSite>,
}

impl Ledger {
    fn from_active(active: Active) -> Self {
        let read_addrs: BTreeSet<usize> = active.reads.into_iter().collect();
        let mut copy_reads: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
        for (k, d) in active.copy_reads {
            copy_reads.entry(k).or_default().insert(d);
        }
        let mut consumed_addrs = BTreeSet::new();
        let mut by_site: BTreeMap<(&'static str, u32, &'static str), usize> = BTreeMap::new();
        for (a, file, line, why) in active.consumes {
            consumed_addrs.insert(a);
            *by_site.entry((file, line, why)).or_default() += 1;
        }
        let consume_sites = by_site
            .into_iter()
            .map(|((file, line, why), count)| ConsumeSite {
                file,
                line,
                why,
                count,
            })
            .collect();
        Self {
            read_addrs,
            copy_reads,
            consumed_addrs,
            consume_sites,
        }
    }

    /// Whether `v` was directly passed to [`super::consume`].
    pub fn is_consumed(&self, v: &Value) -> bool {
        self.consumed_addrs.contains(&addr(v))
    }

    /// How a member `(key, v)` was credited, or `None` if unread.
    pub fn credit_of(&self, key: &str, v: &Value) -> Option<Credit> {
        let a = addr(v);
        if self.consumed_addrs.contains(&a) {
            return Some(Credit::Consumed);
        }
        if self.read_addrs.contains(&a) {
            return Some(Credit::ByAddr);
        }
        if let Some(digests) = self.copy_reads.get(key)
            && digests.contains(&digest(v))
        {
            return Some(Credit::ByCopy);
        }
        None
    }

    /// Every surviving [`super::consume`] site, sorted by `(file, line, why)`.
    pub fn consume_sites(&self) -> &[ConsumeSite] {
        &self.consume_sites
    }

    /// JSON paths of every present member under `root` that was neither read
    /// (by address or copy) nor covered by [`super::consume`].
    pub fn unread(&self, root: &Value) -> Vec<String> {
        let mut out = Vec::new();
        self.walk_unread(root, "", &mut out);
        out
    }

    fn walk_unread(&self, v: &Value, path: &str, out: &mut Vec<String>) {
        if self.is_consumed(v) {
            return;
        }
        match v {
            Value::Obj(members) => {
                for (k, child) in members {
                    if !is_present(child) || self.is_consumed(child) {
                        continue;
                    }
                    let child_path = if path.is_empty() {
                        k.clone()
                    } else {
                        format!("{path}.{k}")
                    };
                    if self.credit_of(k, child).is_some() {
                        self.walk_unread(child, &child_path, out);
                    } else {
                        out.push(child_path);
                    }
                }
            }
            Value::Arr(items) => {
                for (i, item) in items.iter().enumerate() {
                    self.walk_unread(item, &format!("{path}[{i}]"), out);
                }
            }
            _ => {}
        }
    }
}

/// FNV-1a 64 over a canonical, type-tagged, length-prefixed encoding of `v`.
pub(crate) fn digest(v: &Value) -> u64 {
    let mut h = FNV_OFFSET_BASIS;
    hash_value(&mut h, v);
    h
}

#[inline]
fn fnv_bytes(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h = (*h ^ u64::from(b)).wrapping_mul(FNV_PRIME);
    }
}

#[inline]
fn fnv_len(h: &mut u64, len: usize) {
    fnv_bytes(h, &(len as u64).to_le_bytes());
}

fn hash_value(h: &mut u64, v: &Value) {
    match v {
        Value::Null => fnv_bytes(h, &[0]),
        Value::Bool(b) => fnv_bytes(h, &[1, u8::from(*b)]),
        Value::Int(i) => match u64::try_from(*i) {
            Ok(u) => {
                fnv_bytes(h, &[3]);
                fnv_bytes(h, &u.to_le_bytes());
            }
            Err(_) => {
                fnv_bytes(h, &[2]);
                fnv_bytes(h, &i.to_le_bytes());
            }
        },
        Value::Uint(u) => {
            fnv_bytes(h, &[3]);
            fnv_bytes(h, &u.to_le_bytes());
        }
        Value::Num(f) => {
            let bits = if *f == 0.0 { 0.0_f64 } else { *f }.to_bits();
            fnv_bytes(h, &[4]);
            fnv_bytes(h, &bits.to_le_bytes());
        }
        Value::Str(s) => {
            fnv_bytes(h, &[5]);
            fnv_len(h, s.len());
            fnv_bytes(h, s.as_bytes());
        }
        Value::Arr(xs) => {
            fnv_bytes(h, &[6]);
            fnv_len(h, xs.len());
            for x in xs {
                hash_value(h, x);
            }
        }
        Value::Obj(ms) => hash_object(h, ms),
    }
}

fn hash_member(h: &mut u64, k: &str, val: &Value) {
    fnv_len(h, k.len());
    fnv_bytes(h, k.as_bytes());
    hash_value(h, val);
}

fn hash_object(h: &mut u64, ms: &[(String, Value)]) {
    fnv_bytes(h, &[7]);
    fnv_len(h, ms.len());
    if ms.windows(2).all(|w| w[0].0 <= w[1].0) {
        for (k, val) in ms {
            hash_member(h, k, val);
        }
        return;
    }
    let mut order: Vec<(&str, &Value)> = ms.iter().map(|(k, v)| (k.as_str(), v)).collect();
    order.sort_by_key(|(k, _)| *k);
    for (k, val) in order {
        hash_member(h, k, val);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    #[test]
    fn panic_inside_armed_restores_unarmed_state() {
        let v = parse(br#"{"a":1}"#).expect("parse");
        let res = std::panic::catch_unwind(|| {
            let _ = armed(&v, || {
                assert!(is_armed());
                let _ = v.get("a");
                panic!("boom");
            });
        });
        assert!(res.is_err() && !is_armed());
    }

    #[test]
    fn unarmed_operations_allocate_nothing() {
        let v = parse(br#"{"a":1,"b":2}"#).expect("parse");
        assert!(!is_armed());
        let _ = v.get("a");
        super::super::read(&v);
        super::super::consume(&v, "CR 100.1 unarmed");
        let _ = attempt(|| {
            let _ = v.get("b");
            None::<()>
        });
        LEDGER.with(|slot| {
            let st = slot.state.borrow();
            assert_eq!(st.orig_addrs.capacity(), 0);
            assert_eq!(st.reads.capacity(), 0);
            assert_eq!(st.copy_reads.capacity(), 0);
            assert_eq!(st.consumes.capacity(), 0);
        });
    }

    #[test]
    fn taking_a_tagged_enums_members_reads_its_tag_only() {
        let v = parse(br#"{"e":{"Turn":{"point":1,"who":2}},"s":{"a":1,"b":2}}"#).expect("parse");
        let ((), l) = armed(&v, || {
            let e = v.get("e").and_then(Value::obj).expect("e");
            let _ = e[0].1.get("point");
            let _ = v.get("s").and_then(Value::obj);
        });
        assert_eq!(l.unread(&v), ["e.Turn.who", "s.a", "s.b"]);
    }

    #[test]
    fn a_tagged_enums_tag_read_on_a_copy_is_credited_by_copy() {
        let v = parse(br#"{"parts":[{"Mana":{"g":1}},{"Tap":{"n":2}}]}"#).expect("parse");
        let copy = v.clone();
        let ((), l) = armed(&v, || {
            let ps = copy.get("parts").and_then(Value::arr).expect("parts");
            let m = ps[0].obj().expect("one member");
            let _ = m[0].1.get("g");
        });
        assert_eq!(l.unread(&v), ["parts[1].Tap"]);
    }

    /// A rewritten copy credits a member of the original only where the
    /// lowering read the copy's counterpart: `moved` changed but nothing read
    /// it, so it stays unread, as do the untouched `skip` and the dropped `gone`.
    #[test]
    fn a_rewritten_copy_credits_only_what_its_lowering_read() {
        let v = parse(br#"{"body":{"ref":0,"keep":1,"skip":2,"gone":3,"moved":{"t":4}}}"#)
            .expect("parse");
        let copy =
            parse(br#"{"body":{"ref":5,"keep":1,"skip":2,"moved":{"t":6}}}"#).expect("parse");
        let ((), l) = armed(&v, || {
            let since = super::super::mark();
            let _ = copy.get("body").and_then(|b| b.get("ref"));
            let _ = copy.get("body").and_then(|b| b.get("keep"));
            super::super::read_rewritten(since, &v, &copy);
        });
        assert_eq!(l.unread(&v), ["body.skip", "body.gone", "body.moved"]);
    }

    /// Reads before the mark are not the copy's lowering: none is credited (and
    /// the changed `body`, read on the copy, differs from the original's).
    #[test]
    fn reads_before_the_mark_are_not_credited() {
        let v = parse(br#"{"body":{"ref":0}}"#).expect("parse");
        let copy = parse(br#"{"body":{"ref":5}}"#).expect("parse");
        let ((), l) = armed(&v, || {
            let _ = copy.get("body").and_then(|b| b.get("ref"));
            let since = super::super::mark();
            super::super::read_rewritten(since, &v, &copy);
        });
        assert_eq!(l.unread(&v), ["body"]);
    }

    /// A lane may lower another lane's rewrite: the outer copy (`mid`, the
    /// event replaced) keeps `body` equal to the original's, and the inner
    /// rewrite (`inner`) marks `amount` and `other`. The inner credit reads
    /// `mid`'s `amount` (by address and by key and digest), so the original's
    /// `body.amount` is read; `other`, marked but never read, and `skip`,
    /// never read, stay unread, and the outer credit then finds `mid`'s
    /// `amount` read by address.
    #[test]
    fn a_rewrite_of_a_copy_credits_the_original_by_copy() {
        let v = parse(br#"{"ev":1,"body":{"amount":{"t":0},"other":{"t":1},"skip":2}}"#)
            .expect("parse");
        let mid = parse(br#"{"ev":2,"body":{"amount":{"t":0},"other":{"t":1},"skip":2}}"#)
            .expect("parse");
        let inner = parse(
            br#"{"ev":2,"body":{"amount":{"t":0,"effect":1},"other":{"t":1,"effect":1},"skip":2}}"#,
        )
        .expect("parse");
        let run = |credit: bool| {
            armed(&v, || {
                let outer = super::super::mark();
                let since = super::super::mark();
                let _ = inner.get("ev");
                let _ = inner
                    .get("body")
                    .and_then(|b| b.get("amount"))
                    .and_then(|a| a.get("t"));
                if credit {
                    super::super::read_rewritten(since, &mid, &inner);
                    super::super::read_rewritten(outer, &v, &mid);
                }
            })
            .1
        };
        assert_eq!(run(true).unread(&v), ["body.other", "body.skip"]);
        assert_eq!(
            run(false).unread(&v),
            ["ev", "body"],
            "without the credit the marked body is unread"
        );
    }

    #[test]
    fn digest_distinguishes_types_and_boundaries_and_ignores_key_order() {
        let d = |s: &str| digest(&parse(s.as_bytes()).expect("parse"));
        assert_ne!(d("null"), d("false"));
        assert_ne!(d("false"), d("0"));
        assert_ne!(d("0"), d(r#""""#));
        assert_ne!(d(r#"["ab","c"]"#), d(r#"["a","bc"]"#));
        assert_eq!(d(r#"{"a":1,"b":2}"#), d(r#"{"b":2,"a":1}"#));
        assert_eq!(digest(&Value::Num(-0.0)), digest(&Value::Num(0.0)));
        assert_eq!(digest(&Value::Int(5)), digest(&Value::Uint(5)));
    }
}
