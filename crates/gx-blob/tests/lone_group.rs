//! An event group of one object, which its triggered ability names in `choice_at` itself instead of
//! through a word of the `choices` pool (08 "Event group", 12 "Invariants and verify"; #6576; CR
//! 603.2c, 608.2h, 707.10): every event that writes it and its undo, and the damaged blobs that are
//! refused.

gx_alloc::install!();

use gx_blob::codec::blob_hash;
use gx_blob::schema::{self, d12_state_blob::BlobHeader};
use gx_blob::{CodecError, Invalid, StoreCodec};
use gx_state::event::emit::{
    GROUP_NAMED_BIT, GROUP_TAG, NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, ability_giver,
    ability_group,
    ability_tag_run, bytes_to_words, encode_group, group_lki_cause, lki_to_bytes, lone_choice_at,
    lone_group_word, pend, pending_to_bytes, stack_word, trig_put,
};
use gx_state::event::push_ability::ACTIVATED;
use gx_state::event::{EmitError, Event, EventKind as K, emit, next_batch, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{Lki, Slot};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::n4::{Derived, Store};
use gx_state::zone::{self, Cause, Pos};

struct Game {
    g: Box<Store>,
    d: Box<Derived>,
}

/// Four permanents; the last is the source of every ability here.
fn game() -> (Game, [ObjRef; 4]) {
    let mut g = Box::new(Store::EMPTY);
    g.header.seat_fields[0] = 4;
    for i in 0..4u16 {
        g.create(i, 100 + i, 0, 0, zone::battlefield(4), Pos::Bottom)
            .unwrap();
    }
    let o = [0, 1, 2, 3].map(|i| g.obj(i).unwrap());
    let d = Box::new(Derived::ZERO);
    (Game { g, d }, o)
}

impl Game {
    fn emit(&mut self, ev: Event, words: &[u16]) -> Result<ObjRef, EmitError> {
        emit::<Undo, (), Store>(&mut self.g, &mut self.d, &mut (), &ev, words)
    }

    fn ev(&mut self, k: K) -> Event {
        Event::new(k, next_batch(&mut *self.g).unwrap())
    }

    /// A trigger of `source` about `members` waits in row 0.
    fn wait(&mut self, source: ObjRef, members: &[ObjRef]) {
        let p = Pending {
            source: source.to_u32(),
            subject: members[0].to_u32(),
            ability: 1,
            source_lki: NO_LKI,
            subject_lki: NO_LKI,
            ..Pending::ZERO
        };
        let mut w = [0u16; TRIG_RECORD_WORDS + 9];
        assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
        w[TRIG_RECORD_WORDS] = members.len() as u16;
        for (i, m) in members.iter().enumerate() {
            let at = TRIG_RECORD_WORDS + 1 + 2 * i;
            w[at] = m.to_u32() as u16;
            w[at + 1] = (m.to_u32() >> 16) as u16;
        }
        let ev = self.ev(K::TriggerPend).with_cause(pend::GROUP);
        self.emit(ev, &w[..TRIG_RECORD_WORDS + 1 + 2 * members.len()])
            .unwrap();
    }

    fn free_slot(&self) -> u32 {
        (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u32
    }

    /// The waiting row 0 goes on the stack.
    fn put(&mut self, source: ObjRef) -> ObjRef {
        let slot = self.free_slot();
        let push = self.ev(K::PushAbility).with_seat(0).with_a(slot);
        let ab = self
            .emit(push.with_b(source.to_u32()).with_c(1), &[])
            .unwrap();
        let put = self.ev(K::TriggerPut).with_a(ab.to_u32()).with_c(0);
        self.emit(put.with_cause(trig_put::PUT), &[]).unwrap();
        ab
    }

    /// A trigger about `members` on the stack.
    fn ability(&mut self, source: ObjRef, members: &[ObjRef]) -> ObjRef {
        self.wait(source, members);
        self.put(source)
    }

    /// `old` leaves: ability `ab` keeps what it last looked like.
    fn leave(&mut self, ab: ObjRef, old: ObjRef) {
        let mut w = [0u16; TRIG_LKI_WORDS];
        let rec = Lki {
            old: old.to_u32(),
            from: zone::battlefield(4),
            to: zone::graveyard(0),
            ..Lki::ZERO
        };
        assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
        let ev = self.ev(K::GroupLki).with_b(ab.to_u32());
        self.emit(ev.with_cause(group_lki_cause::STACK), &w)
            .unwrap();
    }

    fn copy(&mut self, ab: ObjRef) -> ObjRef {
        let slot = self.free_slot();
        let ev = self.ev(K::CopyStack).with_seat(0).with_a(slot);
        self.emit(ev.with_b(ab.to_u32()), &[]).unwrap()
    }

    fn pop(&mut self, ab: ObjRef) {
        let ev = self.ev(K::PopStack).with_a(ab.to_u32());
        self.emit(ev.with_cause(Cause::Resolve as u8), &[]).unwrap();
    }

    fn choice_at(&self, ab: ObjRef) -> u16 {
        self.g.slots[usize::from(ab.slot)].choice_at
    }

    /// The one entry of `ab`'s group, and whether it is last-known information.
    fn object(&self, ab: ObjRef) -> (ObjRef, bool) {
        let (at, lki) =
            ability_group(&self.g.slots, &self.g.choices, usize::from(ab.slot)).unwrap();
        let (first, 1) = stack_word::run(at).unwrap() else {
            panic!("one entry")
        };
        (self.g.targets[first], lki)
    }

    /// Whether the targets, choices and last-known-information pools are all free.
    fn pools_free(&self) -> [bool; 3] {
        let g = &self.g;
        [
            (0..g.targets.len()).all(|i| zone::bit(&g.targets_free, i)),
            (0..g.choices.len()).all(|i| zone::bit(&g.choices_free, i)),
            (0..g.lki.len()).all(|i| zone::bit(&g.lki_free, i)),
        ]
    }

    fn blob(&self) -> Vec<u8> {
        let mut b = vec![0u8; Store::MAX_BYTES];
        let n = self.g.encode(&mut b).unwrap();
        b.truncate(n);
        b
    }
}

fn load(b: &[u8]) -> Result<Game, CodecError> {
    let mut g = Box::new(Store::EMPTY);
    let r = g.decode(b);
    if r.is_err() {
        assert!(*g == Store::EMPTY, "a refused blob writes nothing");
    }
    r.map(|_| Game {
        g,
        d: Box::new(Derived::ZERO),
    })
}

/// A lone word and the word of a run of one say the same, with each flag; a longer group has none.
#[test]
fn a_lone_word_says_what_the_word_of_its_run_says() {
    for entry in 0..gx_state::store::n8::S / 2 {
        for lki in [false, true] {
            for named in [0, GROUP_NAMED_BIT] {
                let word = encode_group(stack_word::at(entry, 1), lki) | named;
                let at = lone_choice_at(word).unwrap();
                assert_ne!(at, 0);
                assert_eq!(stack_word::run(at), None);
                assert_eq!(lone_group_word(at), Some(word));
            }
        }
    }
    assert_eq!(
        lone_choice_at(encode_group(stack_word::at(4, 2), false)),
        None
    );
    assert_eq!(lone_choice_at(GROUP_TAG), None);
    // No run word of either form of `at` reads as a lone one, nor does "none".
    assert_eq!(lone_group_word(0), None);
    for n in 1..=stack_word::MAX_GROUP {
        for first in (0..gx_state::store::n8::S / 2).step_by(stack_word::LONG_STEP) {
            assert_eq!(lone_group_word(stack_word::at(first, n)), None);
        }
    }
}

/// An ability about one object takes no choice word; one about two takes one. Each of the events
/// that write the lone form (put, leave, copy, pop) undoes to the same bytes.
#[test]
fn each_event_that_writes_a_lone_object_undoes_to_the_same_bytes() {
    let (mut w, [a, b, _, src]) = game();
    w.wait(src, &[a]);
    let mut marks = Vec::new();
    let open = |w: &mut Game, marks: &mut Vec<_>| {
        let before = *w.g;
        marks.push((
            open_mark::<Undo, (), Store>(&mut w.g, &()).unwrap(),
            Box::new(before),
        ));
    };
    open(&mut w, &mut marks);
    let ab = w.put(src);
    assert_eq!(w.object(ab), (a, false));
    assert!(w.pools_free()[1], "no choice word");
    open(&mut w, &mut marks);
    let first = w.copy(ab);
    assert_eq!(w.object(first), (a, false));
    assert_ne!(
        w.choice_at(first),
        w.choice_at(ab),
        "the copy has its own entry"
    );
    open(&mut w, &mut marks);
    w.leave(ab, a);
    let row = ObjRef {
        slot: 0,
        incarnation: 0,
    };
    assert_eq!(w.object(ab), (row, true));
    assert_eq!(w.object(first), (a, false));
    open(&mut w, &mut marks);
    let second = w.copy(ab);
    assert_eq!(w.object(second), (row, true));
    assert_eq!(w.g.lki[0].refs, 2);
    // `MAX_MARKS` is 4: roll back the fourth mark to verify `copy` with LKI, then re-apply it
    // before opening the mark for `pop`.
    let (m, before) = marks.pop().unwrap();
    rollback::<Undo, (), Store>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*w.g == *before, "undo copy with lki");
    let second = w.copy(ab);
    assert_eq!(w.object(second), (row, true));
    assert_eq!(w.g.lki[0].refs, 2);
    open(&mut w, &mut marks);
    for x in [ab, first, second] {
        w.pop(x);
        assert_eq!(w.choice_at(x), 0);
    }
    assert_eq!(w.pools_free(), [true; 3]);
    let two = w.ability(src, &[a, b]);
    assert!(stack_word::run(w.choice_at(two)).is_some(), "a run");
    while let Some((m, before)) = marks.pop() {
        rollback::<Undo, (), Store>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*w.g == *before, "undo {}", marks.len());
    }
}

/// The object that gave a triggered ability (CR 113.10, 201.5a) is in the file with it, both while the
/// trigger waits and on the stack, for one member and for none; a game read back goes on the same way.
#[test]
fn the_object_that_gave_a_trigger_is_kept_in_the_file() {
    for members in [0usize, 1] {
        let (mut w, [a, b, _, src]) = game();
        let giver = b;
        let mut p = Pending {
            source: src.to_u32(),
            subject: a.to_u32(),
            ability: 1,
            source_lki: NO_LKI,
            subject_lki: NO_LKI,
            ..Pending::ZERO
        };
        p.set_giver();
        let run = [a, giver];
        let run = &run[1 - members..];
        let mut rec = [0u16; TRIG_RECORD_WORDS + 5];
        assert!(bytes_to_words(&pending_to_bytes(&p), &mut rec));
        rec[TRIG_RECORD_WORDS] = run.len() as u16;
        for (i, o) in run.iter().enumerate() {
            let at = TRIG_RECORD_WORDS + 1 + 2 * i;
            rec[at] = o.to_u32() as u16;
            rec[at + 1] = (o.to_u32() >> 16) as u16;
        }
        let ev = w.ev(K::TriggerPend).with_cause(pend::GROUP);
        w.emit(ev, &rec[..TRIG_RECORD_WORDS + 1 + 2 * run.len()]).unwrap();
        let mut back = load(&w.blob()).unwrap();
        assert!(*back.g == *w.g, "waiting");
        let ab = back.put(src);
        assert_eq!(w.put(src), ab);
        assert!(*back.g == *w.g, "put after the file is read");
        let back = load(&w.blob()).unwrap();
        assert!(*back.g == *w.g, "on the stack");
        let at = ability_giver(&back.g.slots, &back.g.choices, usize::from(ab.slot));
        assert_eq!(at.map(|i| back.g.targets[i]), Some(giver));
    }
}

/// A choice word is not written over a lone object: the run is released first, which frees the
/// name of the object and no word.
#[test]
fn a_choice_word_is_not_written_over_a_lone_object() {
    let (mut w, [a, _, _, src]) = game();
    let ab = w.ability(src, &[a]);
    let before = Box::new(*w.g);
    let c = stack_word::c(stack_word::CHOICES, 0, 1);
    let ev = w.ev(K::StackWord).with_a(ab.to_u32()).with_b(7).with_c(c);
    *w.g = *before;
    assert!(matches!(w.emit(ev, &[]), Err(EmitError::BadOperand(_))));
    assert!(*w.g == *before);
    let rel = Event::new(K::StackWord, ev.batch).with_a(ab.to_u32());
    w.emit(rel.with_c(c | stack_word::RELEASE), &[]).unwrap();
    assert_eq!(w.choice_at(ab), 0);
    assert!(w.pools_free()[1]);
    w.emit(ev, &[]).unwrap();
    assert_eq!(stack_word::run(w.choice_at(ab)), Some((0, 1)));
}

/// Every way a lone word can be wrong is refused before a byte is written.
#[test]
fn a_lone_object_that_is_not_its_own_is_refused() {
    let (mut w, [a, b, c, src]) = game();
    let ab = w.ability(src, &[a]);
    let other = w.ability(src, &[b]);
    let two = w.ability(src, &[b, c]);
    w.leave(other, b);
    w.wait(src, &[c]);
    load(&w.blob()).unwrap();
    let si = usize::from(ab.slot);
    let entry = |at: u16| match lone_group_word(at) {
        Some(x) => stack_word::run(x as u16).unwrap().0,
        None => stack_word::run(at).unwrap().0,
    };
    let own = entry(w.choice_at(ab));
    let of_two = ability_tag_run(&w.g.slots, &w.g.choices, usize::from(two.slot)).unwrap();
    let of_two = entry(of_two.0[0] as u16);
    let waiting = w
        .g
        .pending
        .iter()
        .find(|p| p.group_at != 0)
        .unwrap()
        .group_at;
    let lone = |e: usize| stack_word::lone(e, false, false);
    let free = (0..w.g.targets.len())
        .find(|&i| zone::bit(&w.g.targets_free, i))
        .unwrap();
    let past = w.g.targets.len();
    type Case<'a> = (&'static str, usize, &'a dyn Fn(&mut Store));
    let cases: [Case<'_>; 13] = [
        ("past the pool", si, &|g| {
            g.slots[si].choice_at = lone(past);
        }),
        ("the last entry the form can name", si, &|g| {
            g.slots[si].choice_at = lone(1023);
        }),
        ("a free entry", si, &|g| g.slots[si].choice_at = lone(free)),
        ("another ability's", si.min(usize::from(other.slot)), &|g| {
            g.slots[si].choice_at = g.slots[usize::from(other.slot)].choice_at;
        }),
        ("the second of another ability's two", si, &|g| {
            g.slots[si].choice_at = lone(of_two + 1);
        }),
        ("a waiting trigger's", si, &|g| {
            g.slots[si].choice_at = lone(entry(waiting));
        }),
        ("its own targets too", si, &|g| {
            g.slots[si].targets_at = stack_word::at(own, 1);
        }),
        ("a live object said to be last known", si, &|g| {
            g.slots[si].choice_at = stack_word::lone(own, true, false);
        }),
        (
            "last-known information said to be live",
            usize::from(other.slot),
            &|g| {
                let s = &mut g.slots[usize::from(other.slot)];
                s.choice_at = lone(entry(s.choice_at));
            },
        ),
        ("an activated ability's", si, &|g| {
            g.slots[si].cast_flags |= ACTIVATED;
        }),
        ("a permanent's", 0, &|g| {
            g.slots[0].choice_at = g.slots[si].choice_at;
        }),
        ("an object with no source", si, &|g| {
            g.slots[si].stack_source = 0;
        }),
        ("the older one-word choices run form", si, &|g| {
            let word = lone_group_word(g.slots[si].choice_at).unwrap();
            let at = (0..g.choices.len())
                .find(|&i| zone::bit(&g.choices_free, i))
                .unwrap();
            g.choices[at] = word;
            zone::set_bit(&mut g.choices_free, at, false);
            g.slots[si].choice_at = stack_word::at(at, 1);
        }),
    ];
    for (what, slot, edit) in cases {
        let keep = *w.g;
        edit(&mut w.g);
        // `encode` writes what the store holds; its own checks are not what is tested here.
        let r = load(&w.blob());
        assert_eq!(
            r.err(),
            Some(CodecError::Invalid(Invalid::LoneGroup { slot })),
            "{what}"
        );
        *w.g = keep;
    }
    // The same for a byte changed in the file itself.
    let mut b = w.blob();
    let mut at = BlobHeader::SIZE;
    for s in schema::n4::SECTIONS.iter().take_while(|s| s.name != "slots") {
        at += schema::frame::SIZE + s.bytes;
    }
    at += schema::frame::SIZE + si * Slot::SIZE + core::mem::offset_of!(Slot, choice_at);
    let good = u16::from_le_bytes([b[at], b[at + 1]]);
    assert_eq!(good, w.choice_at(ab));
    b[at..at + 2].copy_from_slice(&lone(past).to_le_bytes());
    let (head, body) = b.split_at(BlobHeader::SIZE);
    let h = blob_hash(head, body).to_le_bytes();
    let hash = core::mem::offset_of!(BlobHeader, hash);
    b[hash..hash + 16].copy_from_slice(&h);
    assert_eq!(
        load(&b).err(),
        Some(CodecError::Invalid(Invalid::LoneGroup { slot: si }))
    );
}
