//! Incremental view oracle for attachment lifecycles: attaching, reattaching
//! across hosts, unattaching, and moving an Equipment or Aura across zones
//! (hand to battlefield, battlefield to graveyard), plus host departure and
//! active locked records. Compares every derived view (`ce`, `chars`,
//! `trig_index`, `repl_index`, `sba_cand`, `act_sets`) against a full rebuild
//! from a zeroed `derived` after each step (CR 301.5c, 303.4e, 400.7, 613.1b,
//! 613.1f, 613.7e, 701.3, 704.5m, 704.5n).

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_state::event::emit::{RECORD_WORDS, ce_scope, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::derive::{self, Buffer, Pull, ViewId};
use gx_view::{chars, repl_index, trig_index};

/// Cards:
/// - 1: plain 2/2 creature
/// - 2: 2/2 lord (+1/+1 to other creatures you control)
/// - 10: Equipment (+2/+1 to equipped creature)
/// - 11: Aura (enchant creature, +1/+3 to enchanted creature)
/// - 12: control Aura (enchant creature, controller controls enchanted creature, 613.1b)
/// - 13: ability-removing Aura (enchant creature, loses all abilities, 613.1f)
/// - 14: Equipment (sets equipped creature's P/T to 4/4, L7b, 613.7e)
/// - 15: Aura (sets enchanted creature's P/T to 1/3, L7b, 613.7e)
/// - trigger/replacement stub ids: 2/2 creatures with indexed abilities.
struct Prog;

const LORD: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];
const EQUIP_PUMP: [Static; 1] = [Static {
    routine: 10,
    parts: 1,
    zones: 0,
}];
const AURA_PUMP: [Static; 1] = [Static {
    routine: 11,
    parts: 1,
    zones: 0,
}];
const AURA_CTL: [Static; 1] = [Static {
    routine: 12,
    parts: 1,
    zones: 0,
}];
const AURA_STRIP: [Static; 1] = [Static {
    routine: 13,
    parts: 1,
    zones: 0,
}];
const EQUIP_SET: [Static; 1] = [Static {
    routine: 14,
    parts: 1,
    zones: 0,
}];
const AURA_SET: [Static; 1] = [Static {
    routine: 15,
    parts: 1,
    zones: 0,
}];

const fn part(layer: u8, op: Op, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg: 0,
        p,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            10 | 14 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            11..=13 | 15 => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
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
            2 => &LORD,
            10 => &EQUIP_PUMP,
            11 => &AURA_PUMP,
            12 => &AURA_CTL,
            13 => &AURA_STRIP,
            14 => &EQUIP_SET,
            15 => &AURA_SET,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (2, 0) => part(
                layer::L7C,
                Op::ModPt,
                1,
                1,
                Filter {
                    self_only: false,
                    types_any: CREATURE,
                    ctl: Rel::You,
                    other: true,
                    attached: false,
                },
            ),
            (10, 0) => part(layer::L7C, Op::ModPt, 2, 1, Filter::ATTACHED),
            (11, 0) => part(layer::L7C, Op::ModPt, 1, 3, Filter::ATTACHED),
            (12, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, Filter::ATTACHED)
            },
            (13, 0) => part(layer::L6, Op::RemoveAll, 0, 0, Filter::ATTACHED),
            (14, 0) => part(layer::L7B, Op::SetPt, 4, 4, Filter::ATTACHED),
            (15, 0) => part(layer::L7B, Op::SetPt, 1, 3, Filter::ATTACHED),
            (100, 0) => Part {
                from_regs: true,
                ..part(layer::L7C, Op::ModPt, 0, 0, Filter::SELF)
            },
            _ => return None,
        })
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

macro_rules! attach_oracle {
    ($m:ident, $name:ident) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m::{Derived as Dv, N, S, Store as St};

            struct Env {
                g: Box<St>,
                d: Box<Dv>,
                full: Box<Dv>,
                w: Box<Scratch>,
            }

            impl Env {
                fn new() -> Self {
                    Self {
                        g: Box::new(St::EMPTY),
                        d: Box::new(Dv::ZERO),
                        full: Box::new(Dv::ZERO),
                        w: Box::new(Scratch::ZERO),
                    }
                }

                fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) -> u8 {
                    let mut views = 0u8;
                    for v in TOP {
                        match derive::pull(g, d, &Prog, w, v).expect("pull") {
                            Pull::Fresh => {}
                            Pull::Refreshed { views: m, .. } => views |= m,
                        }
                    }
                    views
                }

                fn diff(a: &Dv, b: &Dv) -> &'static str {
                    let (va, vb) = (a.view(), b.view());
                    let chars_ok = (0..S).all(|s| {
                        let mut x = chars::get(&va, s).unwrap_or(ChEntry::ZERO);
                        let mut y = chars::get(&vb, s).unwrap_or(ChEntry::ZERO);
                        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
                        x == y
                    });
                    let act = gx_view::act_sets::bytes(N, S);
                    match () {
                        () if !chars_ok => "chars",
                        () if a.ce_entries != b.ce_entries => "ce_entries",
                        () if a.ce_orders != b.ce_orders => "ce_orders",
                        () if a.trig_index != b.trig_index => "trig_index",
                        () if a.repl_index != b.repl_index => "repl_index",
                        () if a.sba_cand != b.sba_cand => "sba_cand",
                        () if a.mana_potential[..act] != b.mana_potential[..act] => "act_sets",
                        () => "",
                    }
                }

                fn check(&mut self, label: &str) {
                    let r = gx_state::event::EmitDerived::regions(&mut *self.d);
                    assert!(
                        (0..S).all(|si| {
                            r.dirty_slot(si) & gx_state::event::emit::ANY_READ == 0
                                || r.summary_word(si / 64) & (1 << (si % 64)) != 0
                        }),
                        "{label}: dirty summary before pull"
                    );
                    Self::pull_all(&self.g, &mut self.d, &mut self.w);
                    assert_eq!(
                        Self::pull_all(&self.g, &mut self.d, &mut self.w),
                        0,
                        "{label}: repeat pull must be Fresh"
                    );
                    *self.full = Dv::ZERO;
                    Self::pull_all(&self.g, &mut self.full, &mut self.w);
                    let why = Self::diff(&self.d, &self.full);
                    assert_eq!(why, "", "{label}: incremental view differs from rebuild");
                }

                fn emit_step(&mut self, ev: Event, payload: &[u16], label: &str) -> ObjRef {
                    let obj = emit::<NoJournal, (), St>(
                        &mut *self.g,
                        &mut *self.d,
                        &mut (),
                        &ev,
                        payload,
                    )
                    .expect(label);
                    self.check(label);
                    obj
                }

                fn emit_chars_only(&mut self, ev: Event, label: &str) -> ObjRef {
                    let obj =
                        emit::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, &[])
                            .expect(label);
                    derive::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w, ViewId::Chars)
                        .expect("chars pull");
                    obj
                }

                fn create(
                    &mut self,
                    slot: u32,
                    z: u8,
                    card: u32,
                    seat: u32,
                    label: &str,
                ) -> ObjRef {
                    let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                        .with_b(card | seat << 24);
                    self.emit_step(ev, &[], label)
                }

                fn move_to(&mut self, obj: ObjRef, z: u8, cause: Cause, label: &str) -> ObjRef {
                    let ev = Event::zone_move(0, obj.to_u32(), pack_dest(z, Pos::Top), cause);
                    self.emit_step(ev, &[], label)
                }

                fn attach(&mut self, a: ObjRef, h: ObjRef, label: &str) {
                    let ev = Event::new(K::Attach, 0)
                        .with_a(a.to_u32())
                        .with_b(h.to_u32());
                    self.emit_step(ev, &[], label);
                }

                fn unattach(&mut self, a: ObjRef, label: &str) {
                    let ev = Event::new(K::Unattach, 0).with_a(a.to_u32());
                    self.emit_step(ev, &[], label);
                }

                fn pt(&self, slot: usize) -> (i16, i16) {
                    let e = chars::get(&self.d.view(), slot).expect("entry");
                    (e.power, e.toughness)
                }

                fn ctl(&self, slot: usize) -> u8 {
                    chars::get(&self.d.view(), slot)
                        .expect("entry")
                        .controller()
                }
            }

            #[test]
            fn $name() {
                let mut e = Env::new();
                let bf = zone::battlefield(N);
                let h0 = zone::hand(0);
                let h1 = zone::hand(1);
                let gy0 = zone::graveyard(0);
                let gy1 = zone::graveyard(1);

                let armed = gx_alloc::check::arm();

                // Hosts on the battlefield: plain, lord (static), trigger source, replacement source.
                let plain = e.create(0, bf, 1, 0, "create plain");
                let lord = e.create(1, bf, 2, 0, "create lord");
                let trig = e.create(
                    2,
                    bf,
                    u32::from(trig_index::stub::DEATH_WATCH),
                    0,
                    "create trig",
                );
                let repl = e.create(
                    3,
                    bf,
                    u32::from(repl_index::stub::DRAW_TWO),
                    0,
                    "create repl",
                );

                // Attachments start in hand.
                let mut eq = e.create(4, h0, 10, 0, "create eq in hand");
                let mut aura = e.create(5, h0, 11, 0, "create aura in hand");
                let mut ctl_aura = e.create(6, h1, 12, 1, "create ctl_aura in hand");
                let mut strip_aura = e.create(7, h0, 13, 0, "create strip_aura in hand");
                let mut set_eq = e.create(8, h0, 14, 0, "create set_eq in hand");
                let mut set_aura = e.create(9, h0, 15, 0, "create set_aura in hand");

                // Hand -> battlefield for Equipment and Aura.
                eq = e.move_to(eq, bf, Cause::Effect, "eq hand -> bf");
                aura = e.move_to(aura, bf, Cause::Effect, "aura hand -> bf");
                assert_eq!(e.pt(1), (2, 2));
                assert_eq!(e.pt(2), (3, 3)); // lord gives +1/+1

                // Attach, move between hosts, unattach.
                e.attach(eq, lord, "attach eq -> lord");
                assert_eq!(e.pt(1), (4, 3));
                e.attach(aura, trig, "attach aura -> trig");
                assert_eq!(e.pt(2), (4, 6));

                e.attach(eq, trig, "move eq lord -> trig");
                assert_eq!(e.pt(1), (2, 2));
                assert_eq!(e.pt(2), (6, 7));

                e.attach(aura, repl, "move aura trig -> repl");
                assert_eq!(e.pt(2), (5, 4));
                assert_eq!(e.pt(3), (4, 6));

                e.unattach(eq, "unattach eq");
                assert_eq!(e.pt(2), (3, 3));
                e.unattach(aura, "unattach aura");
                assert_eq!(e.pt(3), (3, 3));

                // Reattach, then move attached Equipment and Aura from battlefield -> graveyard.
                e.attach(eq, repl, "reattach eq -> repl");
                e.attach(aura, lord, "reattach aura -> lord");
                assert_eq!(e.pt(3), (5, 4));
                assert_eq!(e.pt(1), (3, 5));

                eq = e.move_to(eq, gy0, Cause::Destroy, "attached eq bf -> gy");
                assert_eq!(e.pt(3), (3, 3));
                aura = e.move_to(aura, gy0, Cause::Destroy, "attached aura bf -> gy");
                assert_eq!(e.pt(1), (2, 2));

                // Return from graveyard -> hand -> battlefield and attach again.
                eq = e.move_to(eq, h0, Cause::Effect, "eq gy -> hand");
                aura = e.move_to(aura, h0, Cause::Effect, "aura gy -> hand");
                eq = e.move_to(eq, bf, Cause::Effect, "eq hand -> bf (2)");
                aura = e.move_to(aura, bf, Cause::Effect, "aura hand -> bf (2)");
                e.attach(eq, trig, "attach eq -> trig (2)");
                e.attach(aura, repl, "attach aura -> repl (2)");

                // Ability-removing Aura (613.1f): strips trig/repl sources and restores them on move/unattach/gy.
                strip_aura = e.move_to(strip_aura, bf, Cause::Effect, "strip_aura hand -> bf");
                e.attach(strip_aura, trig, "attach strip_aura -> trig");
                e.attach(strip_aura, repl, "move strip_aura trig -> repl");
                e.unattach(strip_aura, "unattach strip_aura");
                e.attach(strip_aura, trig, "reattach strip_aura -> trig");
                let _ = e.move_to(
                    strip_aura,
                    gy0,
                    Cause::Destroy,
                    "attached strip_aura bf -> gy",
                );

                // Control Aura (613.1b): seat 1 takes plain, moves to lord, unattaches, moves to gy.
                ctl_aura = e.move_to(ctl_aura, bf, Cause::Effect, "ctl_aura hand -> bf");
                e.attach(ctl_aura, plain, "attach ctl_aura -> plain");
                assert_eq!(e.ctl(0), 1);
                e.attach(ctl_aura, lord, "move ctl_aura plain -> lord");
                assert_eq!(e.ctl(0), 0);
                assert_eq!(e.ctl(1), 1);
                e.unattach(ctl_aura, "unattach ctl_aura");
                assert_eq!(e.ctl(1), 0);
                e.attach(ctl_aura, plain, "reattach ctl_aura -> plain");
                let _ = e.move_to(ctl_aura, gy1, Cause::Destroy, "attached ctl_aura bf -> gy");
                assert_eq!(e.ctl(0), 0);

                // CR 613.7e timestamps: two L7b attachments racing on the same host.
                set_eq = e.move_to(set_eq, bf, Cause::Effect, "set_eq hand -> bf");
                set_aura = e.move_to(set_aura, bf, Cause::Effect, "set_aura hand -> bf");
                e.attach(set_eq, plain, "attach set_eq -> plain");
                assert_eq!(e.pt(0), (5, 5)); // 4/4 + 1/1 lord
                e.attach(set_aura, plain, "attach set_aura -> plain (newer ts)");
                assert_eq!(e.pt(0), (2, 4)); // 1/3 + 1/1 lord
                e.attach(set_eq, lord, "move set_eq -> lord");
                e.attach(set_eq, plain, "reattach set_eq -> plain (newest ts)");
                assert_eq!(e.pt(0), (5, 5)); // 4/4 + 1/1 lord
                let _ = e.move_to(set_eq, gy0, Cause::Destroy, "attached set_eq bf -> gy");
                assert_eq!(e.pt(0), (2, 4));
                let _ = e.move_to(set_aura, gy0, Cause::Destroy, "attached set_aura bf -> gy");
                assert_eq!(e.pt(0), (3, 3));

                // Active locked CeRecord on battlefield while attached objects attach/unattach/leave.
                let mut payload = [0u16; 192];
                let rec = CeRecord {
                    src: plain.to_u32(),
                    scope: ce_scope::SET,
                    routine: 100,
                    regs: [1, 0, 0],
                    ..CeRecord::ZERO
                };
                assert!(record_to_words(&rec, &mut payload));
                for &si in e.g.zone_slots(bf) {
                    let w = RECORD_WORDS + 2 * (si as usize / 32);
                    let half = (si as usize % 32) / 16;
                    payload[w + half] |= 1 << (si % 16);
                }
                let plen = RECORD_WORDS + 2 * (S / 32);
                e.emit_step(
                    Event::new(K::CeAdd, 0).with_c(0),
                    &payload[..plen],
                    "add locked ce",
                );
                e.attach(eq, plain, "attach eq -> plain under locked ce");
                e.unattach(eq, "unattach eq under locked ce");
                e.attach(eq, lord, "attach eq -> lord under locked ce");
                eq = e.move_to(
                    eq,
                    gy0,
                    Cause::Destroy,
                    "attached eq bf -> gy under locked ce",
                );
                e.emit_step(Event::new(K::CeEnd, 0).with_c(0), &[], "end locked ce");

                // Deferred owed-set pull: pull chars alone across attach/move/gy, then pull all.
                eq = e.move_to(eq, bf, Cause::Effect, "eq gy -> bf for deferred");
                e.emit_chars_only(
                    Event::new(K::Attach, 0)
                        .with_a(eq.to_u32())
                        .with_b(trig.to_u32()),
                    "deferred attach eq -> trig",
                );
                e.emit_chars_only(
                    Event::new(K::Attach, 0)
                        .with_a(eq.to_u32())
                        .with_b(repl.to_u32()),
                    "deferred move eq -> repl",
                );
                e.emit_chars_only(
                    Event::zone_move(0, eq.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy),
                    "deferred eq bf -> gy",
                );
                e.check("after deferred pulls");

                // Host departure (704.5m/n) and host cease-to-exist while attached.
                let _ = e.move_to(
                    repl,
                    gy0,
                    Cause::Destroy,
                    "host repl bf -> gy while aura attached",
                );
                let eq2 = e.create(10, bf, 10, 0, "create eq2");
                let aura2 = e.create(11, bf, 11, 0, "create aura2");
                e.attach(eq2, trig, "attach eq2 -> trig");
                e.attach(aura2, trig, "attach aura2 -> trig");
                let _ = e.move_to(
                    trig,
                    zone::NONE,
                    Cause::Cease,
                    "host trig ceases while attached",
                );

                assert_eq!(armed.disarm(), 0);
            }
        }
    };
}

attach_oracle!(n4, incremental_attach_views_equal_rebuild_at_four_seats);
attach_oracle!(n8, incremental_attach_views_equal_rebuild_at_eight_seats);

/// CR 613.7e, 704.5m: forward `emit` marks hosts of an `Attach`, `Unattach`, or
/// attached-object `ZoneMove` dirty with `facet::ATTACH` only (matching
/// rollback in `marks.rs` and the cease walk), not the event's full write-set.
#[test]
fn host_dirty_mask_is_attach_only() {
    use gx_state::event::{EmitDerived, facet};
    use gx_state::scratch::n4::Scratch;
    use gx_state::store::n4::{Derived as Dv, N, Store as St};

    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bf = zone::battlefield(N);
    let gy0 = zone::graveyard(0);

    let em = |g: &mut St, d: &mut Dv, ev: Event| {
        emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("emit")
    };
    let pull = |g: &St, d: &mut Dv, w: &mut Scratch| {
        for v in TOP {
            derive::pull(g, d, &Prog, w, v).expect("pull");
        }
    };

    let h0 = em(
        &mut g,
        &mut d,
        Event::zone_move(0, 0, pack_dest(bf, Pos::Bottom), Cause::Create).with_b(2),
    );
    let h1 = em(
        &mut g,
        &mut d,
        Event::zone_move(0, 1, pack_dest(bf, Pos::Bottom), Cause::Create)
            .with_b(u32::from(trig_index::stub::DEATH_WATCH)),
    );
    let eq = em(
        &mut g,
        &mut d,
        Event::zone_move(0, 2, pack_dest(bf, Pos::Bottom), Cause::Create).with_b(10),
    );
    let aura = em(
        &mut g,
        &mut d,
        Event::zone_move(0, 3, pack_dest(bf, Pos::Bottom), Cause::Create).with_b(11),
    );
    pull(&g, &mut d, &mut w);

    // Attach: attachment gets ATTACH | TIMESTAMP; host gets ATTACH only.
    let read = gx_state::event::emit::ANY_READ;
    em(
        &mut g,
        &mut d,
        Event::new(K::Attach, 0)
            .with_a(eq.to_u32())
            .with_b(h0.to_u32()),
    );
    {
        let r = EmitDerived::regions(&mut *d);
        assert_eq!(r.dirty_slot(0) & read, facet::ATTACH);
        assert_eq!(r.dirty_slot(2) & read, facet::ATTACH | facet::TIMESTAMP);
    }
    pull(&g, &mut d, &mut w);

    // Move attachment between hosts: both old and new hosts get ATTACH only.
    em(
        &mut g,
        &mut d,
        Event::new(K::Attach, 0)
            .with_a(eq.to_u32())
            .with_b(h1.to_u32()),
    );
    {
        let r = EmitDerived::regions(&mut *d);
        assert_eq!(r.dirty_slot(0) & read, facet::ATTACH);
        assert_eq!(r.dirty_slot(1) & read, facet::ATTACH);
    }
    pull(&g, &mut d, &mut w);

    // ZoneMove of attached Equipment bf -> gy: host gets ATTACH only (not ZONE/CHARS_BASE/CE).
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, eq.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy),
    );
    {
        let r = EmitDerived::regions(&mut *d);
        assert_eq!(r.dirty_slot(1) & read, facet::ATTACH);
        assert_ne!(r.dirty_slot(2) & facet::ZONE, 0);
    }
    pull(&g, &mut d, &mut w);

    // Attach + ZoneMove of Aura bf -> gy: host gets ATTACH only.
    em(
        &mut g,
        &mut d,
        Event::new(K::Attach, 0)
            .with_a(aura.to_u32())
            .with_b(h0.to_u32()),
    );
    pull(&g, &mut d, &mut w);
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, aura.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy),
    );
    {
        let r = EmitDerived::regions(&mut *d);
        assert_eq!(r.dirty_slot(0) & read, facet::ATTACH);
        assert_ne!(r.dirty_slot(3) & facet::ZONE, 0);
    }
}
