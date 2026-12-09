//! Which face's abilities a permanent has: a copy
//! has its copiable values' activated and triggered abilities (CR 707.2,
//! 613.2a), a face-down permanent has none (708.2a), and a copy effect that
//! begins or ends relinks the trigger index for that slot alone (08
//! "Incremental behaviour"). Every pull is armed: zero allocations.

gx_alloc::install!();

use gx_prog::spell::{Ability, On, Spell, Trigger, seat, this};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, copy_val, layer};
use gx_view::derive::{self, Buffer, Source, ViewId};
use gx_view::{act_sets, chars, trig_index};

/// A vanilla creature.
const BEAR: u16 = 1;
/// A creature with an activated ability and a draw trigger.
const SAGE: u16 = 2;
/// The copy effect's routine (part 0: sublayer 1a).
const COPY: u16 = 105;
const NIL: u16 = 0xFFFF;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == 3 {
            let f = Face {
                colours: 1,
                power: 2,
                toughness: 1,
                mana_value: 3,
                ..Face::default()
            };
            return Face {
                types: 8,
                name: 3,
                ..f
            };
        }
        Face {
            types: 1 << 3,
            power: card as i16,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, c: u16, _: u8) -> gx_prog::filter::Subtypes {
        if c == 3 { [10, 11, 0, 0] } else { [0; 4] }
    }
    fn copy_except(&self, id: u16) -> gx_prog::copy_except::CopyExcept {
        use gx_prog::copy_except::{CopyExcept as E, flag as f};
        match id {
            1 => E::new(
                f::SET_COLOURS | f::SET_PT | f::NO_MANA_COST,
                4,
                (4, 4),
                [12, 0, 0, 0],
            ),
            2 => E::new(f::SET_COLOURS, 1, (0, 0), [13, 0, 0, 0]),
            _ => E::NONE,
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == COPY && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L1A,
            op: Op::Copy,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        (card == SAGE && face == 0 && i == 0).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: false,
            effect: Spell {
                routine: 30,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn has_triggers(&self) -> bool {
        true
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        (card == SAGE && face == 0 && i == 0).then_some(Trigger {
            on: On::Draw,
            seat: seat::YOU,
            this: this::ANY,
            filter: gx_prog::filter::Filter::ANY,
            effect: Spell {
                routine: 31,
                ..Spell::EMPTY
            },
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
        }
    }
    fn em(&mut self, ev: Event, payload: &[u16]) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, payload).expect("emit");
    }
    fn create(&mut self, slot: u32, card: u16) -> u32 {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(
            Event::zone_move(0, slot, to, Cause::Create).with_b(u32::from(card)),
            &[],
        );
        self.g.obj(slot as u16).expect("live").to_u32()
    }
    /// Sublayer 1a: `obj` becomes a copy of `card` face 0 with `patch` (record 0).
    fn copy_patched(&mut self, obj: u32, card: u16, patch: u8) {
        let mut r = CeRecord {
            src: obj,
            scope: obj,
            routine: COPY,
            regs: copy_val::to_regs(copy_val::pack(card, 0, patch)),
            layer: layer::L1A,
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        self.em(Event::new(EventKind::CeAdd, 0).with_c(0), &payload);
    }
    fn copy(&mut self, obj: u32, card: u16) {
        self.copy_patched(obj, card, 0);
    }
    /// Pulls the activation sets and the trigger index, armed, and returns
    /// (the slot's activator class, its trigger head).
    fn abilities(&mut self, si: usize) -> (Option<(usize, bool)>, u16) {
        let armed = gx_alloc::check::arm();
        for v in [ViewId::SbaCand, ViewId::TrigIndex] {
            derive::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w, v).expect("built");
        }
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        let f = self.g.facts();
        let v = self.d.view();
        let class = act_sets::classify(&f, &v, &Prog, si).map(|c| (c.seat, c.mana_any));
        let head = trig_index::read(&*self.d).expect("current").by_object(si);
        (class, head)
    }
}

/// CR 707.2, 613.2a: a vanilla creature that becomes a copy of one with an
/// activated and a triggered ability has both; when the copy effect ends it
/// has neither again.
#[test]
fn a_copy_has_its_copiable_values_abilities() {
    let mut w = World::new();
    let bear = w.create(0, BEAR);
    w.create(1, SAGE);
    assert_eq!(w.abilities(0), (None, NIL));
    w.copy(bear, SAGE);
    let (class, head) = w.abilities(0);
    assert_eq!(class, Some((0, false)), "the copied activated ability");
    assert_ne!(head, NIL, "the copied triggered ability");
    let v = w.d.view();
    assert!(chars::copies(v.ce_orders));
    assert_eq!(
        chars::ability_face(&Prog, true, &w.g.slots[0], v.chars, 0),
        Some((SAGE, 0))
    );
    w.em(Event::new(EventKind::CeEnd, 0).with_c(0), &[]);
    assert_eq!(w.abilities(0), (None, NIL), "the copy effect ended");
    assert!(!chars::copies(w.d.view().ce_orders));
}

/// CR 708.2a: a face-down permanent has no ability of its printed face; a
/// face-down copy keeps its profile (708.10), so none either.
#[test]
fn a_face_down_permanent_has_no_abilities() {
    let mut w = World::new();
    let sage = w.create(0, SAGE);
    let bear = w.create(1, BEAR);
    assert_eq!(w.abilities(0).0, Some((0, false)));
    w.em(Event::new(EventKind::TurnFaceDown, 0).with_a(sage), &[]);
    assert_eq!(w.abilities(0), (None, NIL));
    w.em(Event::new(EventKind::TurnFaceDown, 0).with_a(bear), &[]);
    w.copy(bear, SAGE);
    assert_eq!(w.abilities(1), (None, NIL), "a face-down copy");
}

#[test]
fn gx_state_copy_val_and_l1a_mirror_agrees_with_gx_view() {
    use gx_state::event::emit::{LAYER_L1A, copy_val as st_cv};
    use gx_view::ce::part::{copy_val as vw_cv, layer};

    assert_eq!(LAYER_L1A, layer::L1A);
    for &(card, face, patch) in &[
        (0u16, 0u8, 0u8),
        (1, 0, 1),
        (65026, 2, 40),
        (u16::MAX, 0x80, u8::MAX),
    ] {
        let v = vw_cv::pack(card, face, patch);
        assert_eq!(st_cv::pack(card, face, patch), v);
        assert_eq!(st_cv::patch(v), vw_cv::patch(v));
        let regs = vw_cv::to_regs(v);
        assert_eq!(st_cv::to_regs(v), regs);
        assert_eq!(st_cv::from_regs(regs), vw_cv::from_regs(regs));
    }
}

/// CR 707.9b, 707.3, 702.129a: patched tokens apply exceptions at layer 0,
/// sublayer-1a copies inherit them, and parent->child chains apply oldest first.
#[test]
fn copy_patch_chain_applies_at_layer0_and_sublayer1a() {
    use gx_state::event::emit::{CREATE_PATCH, CREATE_TOKEN, PATCH_WORDS, patch_to_words};

    let mut w = World::new();
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    let mut pay = [0u16; PATCH_WORDS * 2];
    patch_to_words(0, 1, &mut pay[..PATCH_WORDS]);
    patch_to_words(1, 2, &mut pay[PATCH_WORDS..]);
    let tok = |s: u32, p: u32| {
        Event::zone_move(0, s | 3 << 16, to, Cause::Create)
            .with_b(3 | p << 24)
            .with_seat(0)
            .with_flags(CREATE_TOKEN | CREATE_PATCH)
    };
    let mut batch = [
        Event::new(EventKind::PatchAdd, 0).with_a(0).with_c(1),
        tok(0, 1),
        Event::new(EventKind::PatchAdd, 0).with_a(2).with_c(2),
        tok(1, 2),
    ];
    let mut out = [gx_state::store::ObjRef::NONE; 4];
    let (g, d) = (&mut w.g, &mut w.d);
    gx_state::event::emit_batch::<NoJournal, (), St>(g, d, &mut (), &mut batch, &pay, &mut out)
        .unwrap();
    let clone = w.create(2, BEAR);
    w.copy_patched(clone, 3, 1);
    chars::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    let v = w.d.view();
    let subs: [u16; 4] = [10, 11, 12, 13];
    for (s, col, want) in [(0, 4, &subs[..3]), (1, 1, &subs[..]), (2, 4, &subs[..3])] {
        let e = chars::get(&v, s).unwrap();
        let got = (e.power, e.toughness, e.mana_value, chars::colours(&e));
        assert_eq!(got, (4, 4, 0, col));
        assert!(want.iter().all(|&sub| chars::has_subtype(&Prog, &e, sub)));
    }
    assert!(!chars::has_subtype(&Prog, &chars::get(&v, 0).unwrap(), 13));
}
