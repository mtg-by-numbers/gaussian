//! `ce` header bits `CONTROL_REACHED` and `CONTROL_ENTRY` stay equal to a
//! rebuild's (#515; 06 "Incremental behaviour", "Header bits"; CR 613.1b,
//! 613.7e, 701.3d).

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::{self, Pull, ViewId};

/// `ce_orders` header `SPECIAL` offset and bit values (06 "Header bits").
const SPECIAL_AT: usize = 8;
const SP_CONTROLS: u16 = 2;
const SP_CONTROL_ENTRY: u16 = 8;
const SP_CONTROL_REACHED: u16 = 16;

fn special(d: &Dv) -> u16 {
    u16::from_le_bytes([d.ce_orders[SPECIAL_AT], d.ce_orders[SPECIAL_AT + 1]])
}

const fn st(routine: u16, parts: u8) -> [Static; 1] {
    [Static {
        routine,
        parts,
        zones: 0,
    }]
}

const fn part(layer: u8, op: Op, arg: u64, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

/// Cards:
/// - 1: 2/2 creature
/// - 2: control Aura (layer 2, `Op::Control`, `Filter::ATTACHED`)
/// - 3: control attachment (layer 2, `Op::Control`, `Filter::ATTACHED`)
/// - 4: Equipment with non-control attached static (+1/+0 to equipped creature)
/// - 5: Equipment with no static ability
/// - 6: creature with a non-control static (anthem +1/+1 to all creatures)
struct Prog;

const S_CTL_AURA: [Static; 1] = st(2, 1);
const S_CTL_ATT: [Static; 1] = st(3, 1);
const S_EQUIP: [Static; 1] = st(4, 1);
const S_ANTHEM: [Static; 1] = st(6, 1);

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            2 | 3 => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                name,
                ..Face::default()
            },
            4 | 5 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            2 => &S_CTL_AURA,
            3 => &S_CTL_ATT,
            4 => &S_EQUIP,
            6 => &S_ANTHEM,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (2, 0) | (3, 0) => part(
                layer::L2,
                Op::Control,
                Part::EFFECT_CONTROLLER,
                0,
                0,
                Filter::ATTACHED,
            ),
            (4, 0) => part(layer::L7C, Op::ModPt, 0, 1, 0, Filter::ATTACHED),
            (6, 0) => part(
                layer::L7C,
                Op::ModPt,
                0,
                1,
                1,
                Filter {
                    self_only: false,
                    types_any: CREATURE,
                    ctl: gx_view::ce::part::Rel::Any,
                    other: false,
                    attached: false,
                },
            ),
            _ => return None,
        })
    }
}

/// Counting wrapper around [`Prog`] to observe whether `ce` rebuilt or stayed quiet.
struct Counting {
    statics: Cell<u64>,
}

impl Program for Counting {
    fn face(&self, card: u16, face: u8) -> Face {
        Prog.face(card, face)
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        self.statics.set(self.statics.get() + 1);
        Prog.statics(card, face)
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Prog.part(routine, i)
    }
}

/// A program whose only control parts sit in layer 4 (not layer 2).
struct LayerFourControlProg;

const S_L4_CTL: [Static; 1] = st(10, 1);

impl Program for LayerFourControlProg {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: ENCHANTMENT,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            10 => &S_L4_CTL,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (10, 0) | (11, 0) => part(
                layer::L4,
                Op::Control,
                Part::EFFECT_CONTROLLER,
                0,
                0,
                Filter::SELF,
            ),
            _ => return None,
        })
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    emit::<J, (), St>(g, d, &mut (), &ev, p).expect("emit")
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(card | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[]).to_u32()
}

fn attach_to<J: Journal>(g: &mut St, d: &mut Dv, a: u32, b: u32) {
    em::<J>(g, d, Event::new(K::Attach, 0).with_a(a).with_b(b), &[]);
}

fn unattach<J: Journal>(g: &mut St, d: &mut Dv, a: u32) {
    em::<J>(g, d, Event::new(K::Unattach, 0).with_a(a), &[]);
}

fn pull_all<P: Program>(g: &St, d: &mut Dv, p: &P, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, p, w, v).expect("pull");
    }
}

/// (a) `Unattach` of a control attachment A2 attached to a control Aura A1
/// clears `CONTROL_REACHED` so incremental `ce_orders` matches a fresh rebuild;
/// re-`Attach` and rollback of `Unattach` both restore `CONTROL_REACHED`.
#[test]
fn unattach_of_control_attachment_clears_and_reattach_restores_control_reached() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);

    let c = create(&mut g, &mut d, 0, 1, 0);
    let a1 = create(&mut g, &mut d, 1, 2, 1);
    let a2 = create(&mut g, &mut d, 2, 3, 2);
    attach_to::<NoJournal>(&mut g, &mut d, a1, c);
    attach_to::<NoJournal>(&mut g, &mut d, a2, a1);

    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &Prog, &mut w);
    assert_ne!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "A2 attached to A1 sets CONTROL_REACHED"
    );

    // Unattach A2 under an undo mark: incremental ce_orders must match a rebuild
    // with CONTROL_REACHED clear.
    let mark = open_mark::<Undo, (), St>(&mut g, &()).expect("mark");
    unattach::<Undo>(&mut g, &mut d, a2);
    pull_all(&g, &mut d, &Prog, &mut w);
    *full = Dv::ZERO;
    pull_all(&g, &mut full, &Prog, &mut w);
    assert_eq!(
        special(&full) & SP_CONTROL_REACHED,
        0,
        "rebuild clears CONTROL_REACHED after Unattach"
    );
    assert_eq!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "incremental pull clears CONTROL_REACHED after Unattach"
    );
    assert_eq!(
        d.ce_orders, full.ce_orders,
        "incremental ce_orders equals rebuild after Unattach"
    );

    // Rollback of Unattach restores A2 -> A1 with ATTACH only (no TIMESTAMP):
    // CONTROL_REACHED must come back.
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [], &[]).expect("rollback");
    pull_all(&g, &mut d, &Prog, &mut w);
    *full = Dv::ZERO;
    pull_all(&g, &mut full, &Prog, &mut w);
    assert_ne!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "rollback of Unattach restores CONTROL_REACHED"
    );
    assert_eq!(
        d.ce_orders, full.ce_orders,
        "incremental ce_orders equals rebuild after rollback"
    );

    // Forward Unattach followed by re-Attach: clear then set, both ways.
    unattach::<NoJournal>(&mut g, &mut d, a2);
    pull_all(&g, &mut d, &Prog, &mut w);
    *full = Dv::ZERO;
    pull_all(&g, &mut full, &Prog, &mut w);
    assert_eq!(special(&d) & SP_CONTROL_REACHED, 0);
    assert_eq!(d.ce_orders, full.ce_orders);

    attach_to::<NoJournal>(&mut g, &mut d, a2, a1);
    pull_all(&g, &mut d, &Prog, &mut w);
    *full = Dv::ZERO;
    pull_all(&g, &mut full, &Prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        special(&full) & SP_CONTROL_REACHED,
        0,
        "rebuild restores CONTROL_REACHED after re-Attach"
    );
    assert_ne!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "incremental pull restores CONTROL_REACHED after re-Attach"
    );
    assert_eq!(
        d.ce_orders, full.ce_orders,
        "incremental ce_orders equals rebuild after re-Attach"
    );
}

/// (b) A Control part outside layer 2 sets `CONTROLS` (some entry changes
/// control) and leaves `CONTROL_ENTRY` clear (no layer-2 control entry), for
/// both static entries and store `CeRecord` entries.
#[test]
fn non_layer2_control_part_sets_controls_without_control_entry() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);

    // Static layer-4 Control part.
    create(&mut g, &mut d, 0, 10, 0);
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &LayerFourControlProg, &mut w);
    assert_ne!(
        special(&d) & SP_CONTROLS,
        0,
        "static layer-4 Control sets CONTROLS"
    );
    assert_eq!(
        special(&d) & SP_CONTROL_ENTRY,
        0,
        "static layer-4 Control leaves CONTROL_ENTRY clear"
    );

    // Store CeRecord layer-4 Control part (no statics on board).
    (*g, *d) = (St::EMPTY, Dv::ZERO);
    let obj = create(&mut g, &mut d, 0, 1, 0);
    let mut rec = CeRecord {
        src: obj,
        scope: obj,
        routine: 11,
        ..CeRecord::ZERO
    };
    rec.set_controller(1);
    let mut payload = [0u16; 192];
    assert!(record_to_words(&rec, &mut payload));
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::CeAdd, 0).with_c(0),
        &payload[..RECORD_WORDS],
    );
    pull_all(&g, &mut d, &LayerFourControlProg, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        special(&d) & SP_CONTROLS,
        0,
        "record layer-4 Control sets CONTROLS"
    );
    assert_eq!(
        special(&d) & SP_CONTROL_ENTRY,
        0,
        "record layer-4 Control leaves CONTROL_ENTRY clear"
    );
}

/// (c) On a board with no control entries (`CONTROL_REACHED` clear), an
/// `Unattach` of a non-control static Equipment and a re-equip of a non-static
/// Equipment off a static host stay quiet: `ce` rewrites no entries and leaves
/// its header unchanged.
#[test]
fn attach_edits_without_control_entries_stay_quiet() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let counting = Counting {
        statics: Cell::new(0),
    };

    let c1 = create(&mut g, &mut d, 0, 6, 0); // anthem creature (non-control static)
    let c2 = create(&mut g, &mut d, 1, 1, 0); // vanilla creature
    let eq_static = create(&mut g, &mut d, 2, 4, 0); // Equipment with +1/+0 static
    let eq_plain = create(&mut g, &mut d, 3, 5, 0); // Equipment with no static
    attach_to::<NoJournal>(&mut g, &mut d, eq_static, c2);
    attach_to::<NoJournal>(&mut g, &mut d, eq_plain, c1);

    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &Prog, &mut w);
    assert_eq!(special(&d) & (SP_CONTROL_ENTRY | SP_CONTROL_REACHED), 0);

    // 1. Unattach of the static Equipment: only ATTACH is dirty; ce stays quiet.
    let before_entries = d.ce_entries;
    let before_orders = d.ce_orders;
    counting.statics.set(0);
    unattach::<NoJournal>(&mut g, &mut d, eq_static);
    let p1 = derive::pull(&*g, &mut *d, &counting, &mut *w, ViewId::Ce).expect("ce pull");
    let entries_written = match p1 {
        Pull::Fresh => 0,
        Pull::Refreshed { entries, .. } => entries,
    };
    assert_eq!(
        entries_written, 0,
        "Unattach of static Equipment must not rebuild ce"
    );
    assert_eq!(
        counting.statics.get(),
        0,
        "quiet Unattach checks no slot statics"
    );
    assert_eq!(d.ce_entries, before_entries);
    assert_eq!(d.ce_orders, before_orders);
    pull_all(&g, &mut d, &Prog, &mut w);
    *full = Dv::ZERO;
    pull_all(&g, &mut full, &Prog, &mut w);
    assert_eq!(d.ce_entries, full.ce_entries);
    assert_eq!(d.ce_orders, full.ce_orders);

    // 2. Re-equip of non-static Equipment from static host c1 to c2:
    // c1 gets ATTACH only, eq_plain gets ATTACH|TIMESTAMP with no statics;
    // ce must stay quiet.
    let before_entries = d.ce_entries;
    let before_orders = d.ce_orders;
    counting.statics.set(0);
    attach_to::<NoJournal>(&mut g, &mut d, eq_plain, c2);
    let p2 = derive::pull(&*g, &mut *d, &counting, &mut *w, ViewId::Ce).expect("ce pull");
    let entries_written = match p2 {
        Pull::Fresh => 0,
        Pull::Refreshed { entries, .. } => entries,
    };
    assert_eq!(
        entries_written, 0,
        "re-equip of non-static Equipment off static host must not rebuild ce"
    );
    assert!(
        counting.statics.get() <= 1,
        "quiet re-equip inspects at most the moved attachment, not the board (got {})",
        counting.statics.get()
    );
    assert_eq!(d.ce_entries, before_entries);
    assert_eq!(d.ce_orders, before_orders);
    pull_all(&g, &mut d, &Prog, &mut w);
    *full = Dv::ZERO;
    pull_all(&g, &mut full, &Prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(d.ce_entries, full.ce_entries);
    assert_eq!(d.ce_orders, full.ce_orders);
}
