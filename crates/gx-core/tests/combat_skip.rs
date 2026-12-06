//! combat-skip: the combat check after an `act` batch (10 "Combat check",
//! CR 506.4) is skipped for a batch of moves outside play whose cards have
//! no static ability that functions outside the battlefield, and runs for
//! every other batch (#394, D-P3). The probe of "ran" is a combatant whose
//! controller was changed outside `emit` just before the batch: a check
//! that runs takes it out of combat (506.4), a skipped one leaves it. The
//! equivalence: after every batch the check would remove nothing more.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act;
use gx_core::control::combat;
use gx_state::event::emit::combat_at;
use gx_state::event::{EmitDerived, Event, EventKind as K, emit, facet};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, layout, zone_bit};
use gx_view::derive::{Buffer, PullCx, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

const BEAST: u16 = 1;
/// A card with no static ability.
const PLAIN: u16 = 2;
/// A card whose static functions in the graveyard: creatures its
/// controller controls get +1/+1 (CR 604.5, 613.4c).
const GRAVE_ANTHEM: u16 = 3;
/// A card whose static functions in the graveyard: creatures its
/// controller controls stop being creatures (CR 604.5, 613.1d), which
/// takes them out of combat (506.4).
const GRAVE_BLIGHT: u16 = 4;
/// A card whose static functions in the hand: creatures its controller
/// controls stop being creatures (CR 604.5, 113.6), which takes them out of
/// combat (506.4).
const HAND_BLIGHT: u16 = 5;
/// A two-faced card: face 1 has no statics, face 0 the graveyard blight
/// (CR 400.7 resets an uncarried object to its main face on a move).
const TWO_FACE: u16 = 6;
/// A Prototype card: face 1 uses face 0's abilities (CR 719.3b).
const PROTO: u16 = 7;
const ANTHEM_R: u16 = 31;
const BLIGHT_R: u16 = 32;
const HAND_BLIGHT_R: u16 = 33;

const ANTHEM: [Static; 1] = [Static {
    routine: ANTHEM_R,
    parts: 1,
    zones: zone_bit::GRAVEYARD,
}];
const BLIGHT: [Static; 1] = [Static {
    routine: BLIGHT_R,
    parts: 1,
    zones: zone_bit::GRAVEYARD,
}];
const HAND_BLIGHT_STATIC: [Static; 1] = [Static {
    routine: HAND_BLIGHT_R,
    parts: 1,
    zones: zone_bit::HAND,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if card == BEAST { CREATURE } else { 0 },
            power: 2,
            toughness: 2,
            name: card as u32,
            ..Face::default()
        }
    }
    fn layout(&self, card: u16) -> u8 {
        if card == PROTO {
            layout::PROTOTYPE
        } else {
            layout::NORMAL
        }
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        match card {
            GRAVE_ANTHEM => &ANTHEM,
            GRAVE_BLIGHT => &BLIGHT,
            HAND_BLIGHT => &HAND_BLIGHT_STATIC,
            TWO_FACE | PROTO if face == 0 => &BLIGHT,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let yours = Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: Rel::You,
            other: false,
            attached: false,
        };
        let (layer, op, arg, p, t) = match (routine, i) {
            (ANTHEM_R, 0) => (layer::L7C, Op::ModPt, 0, 1, 1),
            (BLIGHT_R, 0) | (HAND_BLIGHT_R, 0) => {
                (layer::L4, Op::RemoveTypes, u64::from(CREATURE), 0, 0)
            }
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer,
            op,
            arg,
            p,
            t,
            from_regs: false,
            cda: false,
            filter: yours,
        })
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next: u16,
    attackers: Vec<ObjRef>,
}

impl W {
    /// Four seats; three attackers of seat 0, each blocked by a creature of
    /// seats 1 to 3: six combatants.
    fn new() -> W {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next: 0,
            attackers: Vec::new(),
        };
        let bf = zone::battlefield(n4::N);
        for i in 0..3u8 {
            let a = w.put(BEAST, 0, bf);
            let b = w.put(BEAST, 1 + i, bf);
            let atk = Event::new(K::DeclareAttacker, 1)
                .with_a(a.to_u32())
                .with_b(u32::from(1 + i));
            w.emit(atk);
            let blk = Event::new(K::DeclareBlocker, 1)
                .with_a(b.to_u32())
                .with_b(a.to_u32());
            w.emit(blk);
            w.attackers.push(a);
        }
        assert_eq!(w.rows(), 6);
        w
    }

    fn emit(&mut self, ev: Event) -> ObjRef {
        emit::<Full, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap()
    }

    /// Card `card` of `owner`, controlled by it, in zone `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.emit(ev);
        self.g.slots[usize::from(slot)].set_controller(owner);
        r
    }

    fn rows(&self) -> u16 {
        let c = &self.g.combat;
        u16::from_le_bytes([c[combat_at::N_COMBATANTS], c[combat_at::N_COMBATANTS + 1]])
    }

    /// Live combatants.
    fn live(&self) -> usize {
        let n = usize::from(self.rows());
        self.g.combatants[..n].iter().filter(|c| c.obj != 0).count()
    }

    /// Pulls `chars`, so a check that runs leaves it fresh.
    fn refresh(&mut self) {
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        pcx.pull(&*self.g, &mut *self.d, ViewId::Chars).unwrap();
    }

    /// Runs `rows` through `act`; whether the combat check ran. The probe:
    /// the last attacker's controller changes outside `emit` first, so a
    /// check that runs removes it (CR 506.4) and a skipped one leaves it.
    fn act(&mut self, rows: &[Event]) -> bool {
        let a = *self.attackers.last().unwrap();
        let si = usize::from(a.slot);
        let before = self.g.slots[si].controller();
        self.g.slots[si].set_controller(3);
        EmitDerived::regions(&mut *self.d).set_dirty_slot(si, facet::CONTROLLER);
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        act::act::<Full, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, rows, &[], &[])
            .unwrap();
        let ran = !self.in_combat(a);
        if !ran {
            self.g.slots[si].set_controller(before);
            EmitDerived::regions(&mut *self.d).set_dirty_slot(si, facet::CONTROLLER);
        }
        ran
    }

    /// Runs `rows` through `act` with no probe.
    fn act_plain(&mut self, rows: &[Event]) {
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        act::act::<Full, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, rows, &[], &[])
            .unwrap();
    }

    /// Whether `o` has a live combatant row.
    fn in_combat(&self, o: ObjRef) -> bool {
        let n = usize::from(self.rows());
        self.g.combatants[..n].iter().any(|c| c.obj == o.to_u32())
    }

    /// A move of `o` to zone `z`.
    fn mv(o: ObjRef, z: u8) -> Event {
        Event::zone_move(0, o.to_u32(), pack_dest(z, Pos::Top), Cause::Discard)
    }

    /// The `RemoveFromCombat` rows the check would emit now.
    fn would_remove(&mut self) -> usize {
        self.refresh();
        let mut out = [Event::ZERO; 16];
        combat::removals(&mut *self.g, &self.d.view(), &mut out)
    }
}

/// CR 506.4 (#394): a draw and a hand-to-graveyard move skip the check:
/// every combatant stays, the probe's too.
#[test]
fn moves_outside_play_skip_the_check() {
    let mut w = W::new();
    let lib = zone::library(0);
    let top = w.put(PLAIN, 0, lib);
    let draw = Event::new(K::Draw, 0).with_seat(0).with_a(top.to_u32());
    assert!(!w.act(&[draw]), "a draw skips the check");
    let card = w.g.obj(top.slot).unwrap();
    assert_eq!(w.g.slots[usize::from(card.slot)].zone, zone::hand(0));
    assert!(
        !w.act(&[W::mv(card, zone::graveyard(0))]),
        "hand to graveyard"
    );
    assert_eq!(w.live(), 6);
}

/// CR 506.4: an attacker that dies leaves combat; that batch is checked.
#[test]
fn a_creature_leaving_the_battlefield_is_checked() {
    let mut w = W::new();
    let a = w.attackers[0];
    assert!(w.act(&[W::mv(a, zone::graveyard(0))]), "the check ran");
    assert_eq!(
        w.live(),
        4,
        "the dead attacker's row and the probe's are gone"
    );
}

/// A move from the graveyard to the battlefield is checked.
#[test]
fn a_card_entering_the_battlefield_is_checked() {
    let mut w = W::new();
    let c = w.put(BEAST, 0, zone::graveyard(0));
    assert!(w.act(&[W::mv(c, zone::battlefield(n4::N))]));
    assert_eq!(w.live(), 5);
}

/// CR 604.5, 613.4c: a card whose static functions in the graveyard,
/// moved there, is checked: its effect may reach a combatant.
#[test]
fn a_static_that_functions_in_the_graveyard_is_checked() {
    let mut w = W::new();
    let c = w.put(GRAVE_ANTHEM, 0, zone::hand(0));
    assert!(w.act(&[W::mv(c, zone::graveyard(0))]));
    assert_eq!(w.live(), 5);
}

/// The equivalence (CR 506.4, 604.5, 613.1d): every pair of moves among a
/// ten-card set in hand, library, graveyard and exile, with and without a
/// graveyard static that takes creatures out of combat. After each batch
/// the skipped check would remove nothing; a checked batch leaves nothing
/// for a later check either (the graveyard static's arrival removes seat
/// 0's attackers at once).
#[test]
fn a_skipped_check_never_misses_a_removal() {
    let zones = [
        zone::hand(0),
        zone::library(0),
        zone::graveyard(0),
        zone::exile(n4::N),
    ];
    for blight in [false, true] {
        for (i, &z1) in zones.iter().enumerate() {
            for &z2 in &zones {
                let mut w = W::new();
                let mut cards = Vec::new();
                for k in 0..10u16 {
                    let card = if blight && k == 3 {
                        GRAVE_BLIGHT
                    } else {
                        PLAIN
                    };
                    cards.push(w.put(card, 0, zones[usize::from(k) % 4]));
                }
                let a = cards[(i * 3) % 10];
                let a = w.g.obj(a.slot).unwrap();
                let first = W::mv(a, z1);
                w.act_plain(&[first]);
                assert_eq!(w.would_remove(), 0, "{blight} {z1} {z2}");
                let b = w.g.obj(cards[3].slot).unwrap();
                w.act_plain(&[W::mv(b, z2)]);
                assert_eq!(w.would_remove(), 0, "{blight} {z1} {z2}");
                let blighted = blight && w.g.slots[usize::from(b.slot)].zone == zone::graveyard(0);
                assert_eq!(w.live(), if blighted { 3 } else { 6 }, "{blight} {z1} {z2}");
            }
        }
    }
}

/// CR 113.6, 121.2, 506.4 (#1374 item 10): a doubled draw moves two cards,
/// so the second card's hand static is checked too. On `origin/main`
/// `move_of` read `ev.a` for both rows and checked the first card twice.
#[test]
fn a_doubled_draw_checks_the_second_card() {
    let mut w = W::new();
    let lib = zone::library(0);
    // The library's top is the last card put in: the plain card is drawn
    // first, the hand static's card second.
    let second = w.put(HAND_BLIGHT, 0, lib);
    let first = w.put(PLAIN, 0, lib);
    let draw = Event::new(K::Draw, 0).with_seat(0).with_a(first.to_u32());
    assert!(
        w.act(&[draw, draw]),
        "the second card's hand static is checked"
    );
    assert!(!w.in_combat(*w.attackers.last().unwrap()));
    assert_eq!(w.g.slots[usize::from(second.slot)].zone, zone::hand(0));
}

/// CR 121.2, 506.4 (#1374 item 10): a batch that first moves the library's
/// top card away and then draws cannot name the drawn card from the library
/// order at the batch's start, so it is checked. On `origin/main` the draw
/// resolved the moved card, which was still in the library, and skipped.
#[test]
fn a_move_that_makes_the_library_dirty_checks_the_draw() {
    let mut w = W::new();
    let lib = zone::library(0);
    let second = w.put(HAND_BLIGHT, 0, lib);
    let first = w.put(PLAIN, 0, lib);
    let rows = [
        W::mv(first, zone::graveyard(0)),
        Event::new(K::Draw, 0).with_seat(0).with_a(first.to_u32()),
    ];
    assert!(w.act(&rows), "a library move before the draw is checked");
    assert_eq!(w.g.slots[usize::from(second.slot)].zone, zone::hand(0));
}

/// CR 121.2, 506.4 (#1374 item 10): a draw staged with `a == 0` (the
/// standard engine's form, `quiet.rs`) names its seat's top card, so a plain
/// top card still skips the check. On `origin/main` the draw resolved no
/// object and the batch was checked.
#[test]
fn a_draw_staged_with_a_zero_names_the_top_card() {
    let mut w = W::new();
    let top = w.put(PLAIN, 0, zone::library(0));
    let draw = Event::new(K::Draw, 0).with_seat(0);
    assert!(!w.act(&[draw]), "a plain top card draws without a check");
    assert!(w.in_combat(*w.attackers.last().unwrap()));
    assert_eq!(w.g.slots[usize::from(top.slot)].zone, zone::hand(0));
}

/// CR 400.7, 506.4 (#1374 item 11): an uncarried card leaving play for the
/// graveyard takes its main face back, so a face-0 static that functions
/// there is checked even though the card left play showing face 1. On
/// `origin/main` only the card's current face's statics were checked.
#[test]
fn a_move_that_resets_the_face_checks_the_main_face() {
    let mut w = W::new();
    let c = w.put(TWO_FACE, 0, zone::exile(n4::N));
    w.g.slots[usize::from(c.slot)].face = 1;
    assert!(
        w.act(&[W::mv(c, zone::graveyard(0))]),
        "the main face's graveyard static is checked"
    );
}

/// CR 719.3b, 506.4 (#1374 item 11): a Prototype card showing face 1 uses
/// face 0's abilities, so its printed face's static that functions outside
/// the battlefield is checked. On `origin/main` face 1's (empty) statics
/// were checked and the batch skipped.
#[test]
fn a_prototype_card_checks_its_printed_face() {
    let mut w = W::new();
    let c = w.put(PROTO, 0, zone::hand(0));
    w.g.slots[usize::from(c.slot)].face = 1;
    assert!(
        w.act(&[W::mv(c, zone::graveyard(0))]),
        "the printed face's graveyard static is checked"
    );
}
