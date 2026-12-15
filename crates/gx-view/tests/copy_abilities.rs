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
use gx_view::ce::part::features::Features;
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
        Face {
            types: 1 << 3,
            power: card as i16,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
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
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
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
    /// Sublayer 1a: `obj` becomes a copy of `card` face 0 (record 0).
    fn copy(&mut self, obj: u32, card: u16) {
        let mut r = CeRecord {
            src: obj,
            scope: obj,
            routine: COPY,
            regs: copy_val::to_regs(copy_val::pack(card, 0, 0)),
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        self.em(Event::new(EventKind::CeAdd, 0).with_c(0), &payload);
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
