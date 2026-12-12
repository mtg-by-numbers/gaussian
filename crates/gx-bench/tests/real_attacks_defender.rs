//! The two real cards whose text is the attack trigger of M1L-13 (CR 508.3a):
//! the 005 enchantment ("whenever a creature attacks you or a planeswalker you
//! control, investigate") and the 001 enchantment ("... its controller loses 1
//! life", which also makes its controller the monarch as it enters). Both
//! lower and compile to one `On::Attacks` row carrying `seat::DEFENDER |
//! seat::WALKERS`, and the life loss reads the attacking creature's controller
//! at resolution time via the event group (CR 508.3a, 608.2h). Skips, saying
//! so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_front::lower::Lowered;
use gx_front::ogram;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::On;
use gx_prog::spell::seat;
use gx_view::ce::part::Program;

/// The pinned 005 enchantment: investigate on an attack on you or your
/// planeswalker.
const INVESTIGATE: &str = "0232418d-1c52-4573-b488-c62345ca1c8d";
/// The pinned 001 enchantment: enter as the monarch, and the attacker's
/// controller loses 1 life.
const DECREE: &str = "e4ab5ee4-4683-4219-9e15-31975e69efbb";
/// The pinned vanilla creature: no attack trigger.
const VANILLA: &str = "0056e07b-416b-487e-9e6c-3697db402dd4";

/// The two rules ids the cards prove.
const DEFENDER: u8 = seat::DEFENDER | seat::WALKERS;

/// The lowered pool, or None (release absent).
fn pool(ids: &[&str]) -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("real_attacks_defender: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(pinned_cards::lower_ids(&rel, ids))
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// The opcodes of a triggered ability's routine.
fn ops(t: &gx_prog::spell::Trigger<'_>) -> Vec<Opcode> {
    t.effect
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok())
        .map(|i| i.op)
        .collect()
}

/// CR 508.3a: the investigate card is one attack row that names the defender
/// and their planeswalkers, and its body investigates.
#[test]
fn the_investigate_card_compiles_to_a_defender_row() {
    let Some(pool) = pool(&[INVESTIGATE]) else {
        return;
    };
    let b = RealBook::of(&[by_id(&pool, INVESTIGATE)]).expect("compiles");
    let t = b.trigger(1, 0, 0).expect("one triggered ability");
    assert_eq!(t.on, On::Attacks);
    assert_eq!(t.seat, DEFENDER);
    assert!(!t.filter.is_any(), "the creature filter survives");
    let ops = ops(&t);
    assert!(
        ops.contains(&Opcode::CreateToken),
        "the body investigates: {ops:?}"
    );
}

/// CR 508.3a, 608.2h: the life-loss card's second ability is the same row, and
/// "its controller" reads the attacking creature's controller from its
/// one-member event group at resolution time (or LKI if departed).
#[test]
fn the_life_loss_card_reads_the_attacking_creatures_controller() {
    let Some(pool) = pool(&[DECREE]) else {
        return;
    };
    let b = RealBook::of(&[by_id(&pool, DECREE)]).expect("compiles");
    // Row 1 is the attack trigger; row 0 makes its controller the monarch.
    let t = b.trigger(1, 0, 1).expect("a second triggered ability");
    assert_eq!(t.on, On::Attacks);
    assert_eq!(t.seat, DEFENDER);
    assert_ne!(
        t.this & gx_prog::spell::this::GROUP,
        0,
        "event group carried for resolution-time controller read"
    );
    let mut text = String::new();
    let _ = gx_prog::op::disassemble(t.effect.ops, &mut text);
    assert!(
        text.contains("FOR_EACH_OBJ") && text.contains("GET") && text.contains("LOSE_LIFE"),
        "the attacker's controller at resolution loses the life: {text}"
    );
}

/// A card with no attack trigger serves none.
#[test]
fn a_card_without_an_attack_trigger_serves_none() {
    let Some(pool) = pool(&[VANILLA]) else {
        return;
    };
    let b = RealBook::of(&[by_id(&pool, VANILLA)]).expect("compiles");
    assert!(b.trigger(1, 0, 0).is_none());
}
