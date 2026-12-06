//! `w11_mana_edge`'s cost-only frames: Ward, `PAY_COST` and the turn-face-up
//! special action pay a cost an instruction makes, which is no activated
//! ability, so ability-only restricted mana cannot pay them (CR 106.6,
//! 116.2b, 118.12, 702.21a, 708.7; #1459 item 33).

use super::*;
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::store::ObjRef;

/// The gate's activated ability: `{0}` and the `PAY_COST` ask (CR 118.12).
pub(crate) fn gate(toll: &[Op; 8]) -> Ability<'_> {
    Ability {
        any_player: false,
        cost: [0; 8],
        tap: false,
        mana: false,
        effect: Spell {
            ops: toll,
            regs: 1,
            routine: ROUTINES + TOLL_GATE * 8,
            timing: Timing::Instant,
            ..Spell::EMPTY
        },
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

/// The `PAY_COST` entry: `{1}` and nothing else.
pub(crate) fn toll_cost(ret: &[Op; 1]) -> Ability<'_> {
    Ability {
        any_player: false,
        cost: pips(|p| p[GENERIC] = 1),
        tap: false,
        mana: false,
        effect: Spell {
            ops: ret,
            regs: 1,
            routine: ROUTINES + TOLL_GATE * 8,
            timing: Timing::Instant,
            ..Spell::EMPTY
        },
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

/// A permanent turned face down on the battlefield (CR 708.2, 708.7).
fn put_face_down(w: &mut World, seat: u8, card: u16) -> u16 {
    let slot = w.put_battlefield(seat, card);
    w.with(|cx| {
        let inc =
            cx.g.regions()
                .slots
                .get(usize::from(slot))
                .map(|s| s.incarnation);
        let src = ObjRef {
            slot,
            incarnation: inc.unwrap_or(0),
        };
        let b = cx.batch().unwrap();
        let ev = Event::new(K::TurnFaceDown, b).with_a(src.to_u32());
        cx.emit_with(&ev, &[]).unwrap();
    });
    slot
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected a decision, got {other:?}"),
    }
}

/// Whether the legal list `d` poses `want`.
fn offers(w: &mut World, d: &Decision, want: u32) -> bool {
    (0..d.count).any(|i| w.code(d, i) == want)
}

/// Passes priority until the stack empties, and reports whether a yes-or-no
/// payment question (`Topic::YesNo`, CR 118.12) was posed on the way.
fn pass_out(w: &mut World, mut d: Decision) -> bool {
    let mut asked = false;
    for _ in 0..32 {
        if d.kind == DecisionKind::Choose {
            asked |= d.topic == Topic::YesNo;
            if asked {
                return true;
            }
        }
        if w.stack_len() == 0 {
            return false;
        }
        let pass = w.index(&d, code(class::PASS, 0)).expect("pass is listed");
        d = decision(w.apply(&d, pass));
    }
    panic!("priority never settled");
}

/// The turn-face-up special action's code for the permanent in `slot`.
const fn turn_up(slot: u16) -> u32 {
    code(
        class::SPECIAL,
        land::operand(slot, land::action::TURN_FACE_UP as u8),
    )
}

/// CR 106.6, 116.2b, 708.7 (#1459 item 33): turning a face-down creature face
/// up is a special action, not an activated ability, so mana restricted to
/// "spend only to activate abilities" cannot pay its cost: a seat holding
/// only such mana is not offered the action.
#[test]
fn ability_only_mana_cannot_turn_face_down_creature_face_up() {
    let mut w = World::new(false);
    let mut pooled = [0u16; 4];
    let mut spare = [0u16; 4];
    let mut down = [0u16; 4];
    for s in 0..4u8 {
        pooled[usize::from(s)] = w.put_battlefield(s, ABIL_WELL);
        spare[usize::from(s)] = w.put_battlefield(s, ABIL_WELL);
        down[usize::from(s)] = put_face_down(&mut w, s, FACE_UP_ONE);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let pick = w
        .index(&d, tap(pooled[usize::from(seat)], 0))
        .expect("the restricted well taps for one {{W}}");
    let d = decision(w.apply(&d, pick));
    assert_eq!(
        w.pool_units(seat),
        1,
        "the pool holds one ability-only {{W}}"
    );
    assert!(
        !offers(&mut w, &d, turn_up(down[usize::from(seat)])),
        "CR 106.6: ability-only restricted mana cannot pay a turn-face-up"
    );
    assert!(
        !w.tapped(spare[usize::from(seat)]),
        "the spare restricted source stays untapped"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 106.6, 118.12, 702.21a (#1459 item 33): ward is a triggered ability and
/// `PAY_COST` is a resolving instruction's cost, so ability-only restricted
/// mana cannot pay either: the ward payment is never asked and the ward
/// counters the spell, and the `PAY_COST` question is never asked.
#[test]
fn ability_only_mana_cannot_pay_ward_or_pay_cost() {
    // (1) Ward {1}: the caster holds one ability-only {W} and nothing else.
    let mut w = World::new(false);
    let mut wardens = [0u16; 4];
    let mut wells = [0u16; 4];
    let mut spells = [0u16; 4];
    for s in 0..4u8 {
        wardens[usize::from(s)] = w.put_battlefield(s, WARD_ONE);
        wells[usize::from(s)] = w.put_battlefield(s, ABIL_WELL);
        spells[usize::from(s)] = w.put_hand(s, TARGET_BEAST);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let opp = (seat + 1) % 4;
    let pick = w
        .index(&d, tap(wells[usize::from(seat)], 0))
        .expect("the restricted well taps for one {{W}}");
    let d = decision(w.apply(&d, pick));
    assert_eq!(w.pool_units(seat), 1);
    let cast = w.cast_at(&d);
    let d = decision(w.apply(&d, cast));
    assert_eq!(
        (d.kind, d.topic),
        (DecisionKind::Choose, Topic::Target),
        "the spell asks for its target"
    );
    let target = code(
        class::CHOOSE,
        legal::operand::OBJECT_BASE + u32::from(wardens[usize::from(opp)]),
    );
    let pick = w
        .index(&d, target)
        .expect("the opponent's warden is a target");
    let d = decision(w.apply(&d, pick));
    assert!(
        !pass_out(&mut w, d),
        "CR 702.21a: ability-only restricted mana cannot pay ward (question asked)"
    );
    assert_eq!(w.pool_units(seat), 1, "the ability-only unit is unspent");
    assert!(
        w.in_zone(
            spells[usize::from(seat)],
            zone::graveyard(usize::from(seat))
        ),
        "CR 702.21a: the unpaid ward counters the spell"
    );
    assert!(
        w.in_zone(wardens[usize::from(opp)], zone::battlefield(4)),
        "the warded permanent lives"
    );
    assert_eq!(armed.disarm(), 0);

    // (2) `PAY_COST {1}`: an activated ability whose resolution asks to pay.
    let mut w = World::new(false);
    let mut gates = [0u16; 4];
    let mut wells = [0u16; 4];
    for s in 0..4u8 {
        gates[usize::from(s)] = w.put_battlefield(s, TOLL_GATE);
        wells[usize::from(s)] = w.put_battlefield(s, ABIL_WELL);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let pick = w
        .index(&d, tap(wells[usize::from(seat)], 0))
        .expect("the restricted well taps for one {{W}}");
    let d = decision(w.apply(&d, pick));
    assert_eq!(w.pool_units(seat), 1);
    let act = code(class::ACTIVATE, operand(gates[usize::from(seat)], 0));
    let pick = w.index(&d, act).expect("the gate's ability is listed");
    let d = decision(w.apply(&d, pick));
    assert!(
        !pass_out(&mut w, d),
        "CR 118.12: ability-only restricted mana cannot pay a PAY_COST (question asked)"
    );
    assert_eq!(w.pool_units(seat), 1, "the ability-only unit is unspent");
    assert_eq!(armed.disarm(), 0);
}
