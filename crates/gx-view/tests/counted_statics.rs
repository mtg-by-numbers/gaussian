//! Counted P/T parts that read graveyards (`Op::ModPtCount` in layer 7c,
//! `Op::SetPtCount` in 7a; CR 613.4c, 613.4a, 107.1a): a count of the
//! opponents' graveyards counts the cards there and not its controller's, a
//! card a departed seat owned counts nothing (CR 800.4a), and a two-zone count
//! reads the battlefield and the graveyards at once. Nothing allocates on the
//! armed walk.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    COUNT_PLUS_YARD, COUNT_YARD, Face, Filter, Op, Part, Program, Rel, Static, layer, zone_bit,
};
use gx_view::chars;
use gx_view::derive::Buffer;

type St = lay::Store;
type Dv = lay::Derived;
const N: usize = lay::N;

const S_COUNT_YARD: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: 0,
}];
const S_COUNT_BOTH: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: zone_bit::ALL,
}];
const S_COUNT_ANY_OF: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];
const S_LAND_LORD: [Static; 1] = [Static {
    routine: 4,
    parts: 1,
    zones: 0,
}];
const S_HOST_YARD_SCALED: [Static; 1] = [Static {
    routine: 5,
    parts: 1,
    zones: 0,
}];

fn simple(layer: u8, op: Op, arg: u64, cda: bool) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p: 1,
        t: 1,
        from_regs: false,
        cda,
        filter: Filter::SELF,
    }
}

/// Hand-built program:
/// - card 1: 1/1 creature with a layer-7c pump of +1/+1 per creature card in
///   its opponents' graveyards (`COUNT_YARD`);
/// - card 2: 0/0 creature whose size is the number of creatures on the
///   battlefield plus the number of creature cards in all graveyards
///   (`COUNT_PLUS_YARD`, a CDA in every zone, CR 604.3);
/// - card 3: 2/2 creature, a body;
/// - card 4: 1/1 creature with a layer-7c pump of +1/+1 per artifact and/or
///   enchantment its controller controls (CR 205.2a);
/// - card 5: enchantment, a body for the any-of count;
/// - card 6: 1/1 creature whose creatures you control get +1/+1 for each land
///   you control (a layer-7c counted pump, CR 604.3, 613.4c);
/// - card 7: a land, a count input and no member of that pump's scope.
struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            1 => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                ..Face::default()
            },
            2 => Face {
                types: CREATURE,
                power: 0,
                toughness: 0,
                ..Face::default()
            },
            3 => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            4 => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                ..Face::default()
            },
            5 => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            6 => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                ..Face::default()
            },
            7 => Face {
                types: LAND,
                ..Face::default()
            },
            8 => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face {
                types: ARTIFACT,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            1 => &S_COUNT_YARD,
            2 => &S_COUNT_BOTH,
            4 => &S_COUNT_ANY_OF,
            6 => &S_LAND_LORD,
            8 => &S_HOST_YARD_SCALED,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            1 => simple(
                layer::L7C,
                Op::ModPtCount,
                u64::from(CREATURE) | (2 << 16) | COUNT_YARD,
                false,
            ),
            2 => simple(
                layer::L7A,
                Op::SetPtCount,
                u64::from(CREATURE) | COUNT_PLUS_YARD,
                true,
            ),
            3 => simple(
                layer::L7C,
                Op::ModPtCount,
                u64::from(ARTIFACT) | u64::from(ENCHANTMENT) | (1 << 16),
                false,
            ),
            4 => Part {
                filter: Filter {
                    types_any: CREATURE,
                    ctl: Rel::You,
                    ..Filter::default()
                },
                ..simple(
                    layer::L7C,
                    Op::ModPtCount,
                    u64::from(LAND) | (1 << 16),
                    false,
                )
            },
            5 => Part {
                ext: gx_prog::count::pack_scale(-2, -1),
                filter: Filter::ATTACHED,
                ..simple(
                    layer::L7C,
                    Op::ModPtCount,
                    u64::from(CREATURE) | gx_prog::count::REL_HOST | COUNT_YARD,
                    false,
                )
            },
            _ => return None,
        })
    }
}

fn create_in(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: u32, dest: u8) {
    let to = pack_dest(dest, Pos::Bottom);
    let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(card | (owner << 24));
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("create");
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: u32) {
    create_in(g, d, slot, card, owner, zone::battlefield(N));
}

/// Moves object `o` to `dest`'s top (the card leaves the zone it was in).
fn move_to(g: &mut St, d: &mut Dv, o: u32, dest: u8) {
    let ev = Event::zone_move(0, o, pack_dest(dest, Pos::Top), Cause::Effect);
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("move");
}

/// Makes `seat` leave the game (CR 800.4a's first row, `SeatLeaves`): its
/// cards are outside the game from then on.
fn seat_leaves(g: &mut St, d: &mut Dv, seat: u8) {
    let ev = Event::new(EventKind::SeatLeaves, 0).with_b(1 << seat);
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("seat leaves");
}

fn obj(g: &St, slot: usize) -> u32 {
    ObjRef {
        slot: slot as u16,
        incarnation: g.slots[slot].incarnation,
    }
    .to_u32()
}

fn game() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    )
}

fn pull_chars(g: &St, d: &mut Dv, x: &mut Scratch) {
    chars::pull(g, d, &Prog, x).expect("chars");
}

/// Every slot's `chars` entry, its buffer history aside (06 "Data").
fn chars_same(a: &Dv, b: &Dv) -> bool {
    (0..lay::S).all(|si| {
        let mut x = chars::get(&a.view(), si).unwrap_or(ChEntry::ZERO);
        let mut y = chars::get(&b.view(), si).unwrap_or(ChEntry::ZERO);
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    })
}

/// The incremental `chars` region equals a rebuild from zero, so the walked
/// count is the whole store's.
fn assert_oracle(g: &St, d: &mut Dv, x: &mut Scratch, what: &str) {
    let mut full = Dv::ZERO;
    chars::pull(g, &mut full, &Prog, x).expect("rebuild");
    assert!(chars_same(d, &full), "{what}: incremental chars differs");
}

/// CR 613.4c, 800.4a: the Wight counts three opponents' graveyard cards and
/// not its own controller's; when seat 1 leaves, the two cards it still owns
/// in its graveyard count nothing even though the store holds them until the
/// departure's tail batch.
#[test]
fn a_pump_counts_opponents_graveyards_and_no_departed_seats() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 1, 0);
    create_in(&mut g, &mut d, 1, 3, 1, zone::graveyard(1));
    create_in(&mut g, &mut d, 2, 3, 1, zone::graveyard(1));
    create_in(&mut g, &mut d, 3, 3, 2, zone::graveyard(2));
    // Its own controller's graveyard is not an opponent's.
    create_in(&mut g, &mut d, 4, 3, 0, zone::graveyard(0));

    let _arm = gx_alloc::check::arm();
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(
        chars::power(&v, 0),
        Some(4),
        "1/1 and three opponents' cards"
    );
    assert_eq!(chars::toughness(&v, 0), Some(4));
    assert_oracle(&g, &mut d, &mut x, "first pull");

    seat_leaves(&mut g, &mut d, 1);
    assert_eq!(
        g.zone_slots(zone::graveyard(1)).len(),
        2,
        "the store still holds seat 1's two graveyard cards"
    );
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(
        chars::power(&v, 0),
        Some(2),
        "CR 800.4a: a departed seat's cards left the game, so only seat 2's card counts"
    );
    assert_eq!(chars::toughness(&v, 0), Some(2));
    assert_oracle(&g, &mut d, &mut x, "departure");
}

/// CR 613.4a, 107.1a: the Avatar's size is the battlefield's creatures plus
/// the graveyards' creature cards, so a card leaving either zone moves it.
#[test]
fn a_two_zone_size_reads_the_battlefield_and_the_graveyards() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 2, 0);
    create(&mut g, &mut d, 1, 3, 1);
    create(&mut g, &mut d, 2, 3, 1);
    create_in(&mut g, &mut d, 3, 3, 2, zone::graveyard(2));
    create_in(&mut g, &mut d, 4, 3, 0, zone::graveyard(0));

    let _arm = gx_alloc::check::arm();
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(5), "three creatures, two cards");
    assert_eq!(chars::toughness(&v, 0), Some(5));
    assert_oracle(&g, &mut d, &mut x, "first pull");

    let card = obj(&g, 3);
    move_to(&mut g, &mut d, card, zone::exile(N));
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(4), "a graveyard card left");
    assert_eq!(chars::toughness(&v, 0), Some(4));

    let creature = obj(&g, 1);
    move_to(&mut g, &mut d, creature, zone::exile(N));
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(3), "a battlefield creature left");
    assert_eq!(chars::toughness(&v, 0), Some(3));
    assert_oracle(&g, &mut d, &mut x, "two moves");
}

/// CR 205.2a: "artifact and/or enchantment you control" matches an object
/// with either type, and only the ones its controller controls on the
/// battlefield.
#[test]
fn an_any_of_type_mask_counts_either_type() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 4, 0);
    create(&mut g, &mut d, 1, 9, 0); // an artifact
    create(&mut g, &mut d, 2, 5, 0); // an enchantment
    create(&mut g, &mut d, 3, 9, 1); // an opponent's artifact
    create_in(&mut g, &mut d, 4, 5, 0, zone::graveyard(0)); // not on the battlefield

    let _arm = gx_alloc::check::arm();
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(3));
    assert_eq!(chars::toughness(&v, 0), Some(3));
    assert_oracle(&g, &mut d, &mut x, "any-of");
}

/// Pulls `chars`: the slots and seats it re-tested (0 when fresh).
fn retested(g: &St, d: &mut Dv, x: &mut Scratch) -> u32 {
    match chars::pull(g, d, &Prog, x).expect("chars") {
        gx_view::derive::Pull::Fresh => 0,
        gx_view::derive::Pull::Refreshed { entries, .. } => entries,
    }
}

/// CR 604.3, 613.4c, 800.4a: a tap or an untap moves nothing a counted size
/// reads, so on a counted board it is a one-slot status patch, not a walk of
/// the battlefield, and the count stands; a seat leaving still moves the
/// count. Each step equals a rebuild from zero.
#[test]
fn a_tap_on_a_counted_board_is_a_patch_and_the_count_stands() {
    let (mut g, mut d, mut x) = game();
    // The Wight and four bodies on seat 0's battlefield; two creature cards
    // in seat 1's graveyard and one in seat 2's.
    create(&mut g, &mut d, 0, 1, 0);
    for slot in 1..5 {
        create(&mut g, &mut d, slot, 3, 0);
    }
    create_in(&mut g, &mut d, 5, 3, 1, zone::graveyard(1));
    create_in(&mut g, &mut d, 6, 3, 1, zone::graveyard(1));
    create_in(&mut g, &mut d, 7, 3, 2, zone::graveyard(2));

    let _arm = gx_alloc::check::arm();
    pull_chars(&g, &mut d, &mut x);
    assert_eq!(chars::power(&d.view(), 0), Some(4), "1/1 and three cards");

    let body = obj(&g, 2);
    let tap = Event::tap(0, body);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &tap, &[]).expect("tap");
    assert_eq!(
        retested(&g, &mut d, &mut x),
        1,
        "a tap is one status patch, not a battlefield walk"
    );
    assert_eq!(chars::power(&d.view(), 0), Some(4), "the count stands");
    assert_oracle(&g, &mut d, &mut x, "tap");

    let untap = Event::untap(0, body);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &untap, &[]).expect("untap");
    assert_eq!(retested(&g, &mut d, &mut x), 1, "an untap is one patch");
    assert_eq!(chars::power(&d.view(), 0), Some(4));
    assert_oracle(&g, &mut d, &mut x, "untap");

    // The Wight itself taps: still a patch.
    let wight = obj(&g, 0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &Event::tap(0, wight), &[]).expect("tap");
    assert_eq!(retested(&g, &mut d, &mut x), 1);
    assert_eq!(chars::power(&d.view(), 0), Some(4));
    assert_oracle(&g, &mut d, &mut x, "the counting creature taps");

    // CR 800.4a: no slot moves, but seat 1's cards leave the game: a count
    // input moved, so the counting source is re-walked, not the battlefield.
    seat_leaves(&mut g, &mut d, 1);
    assert!(
        retested(&g, &mut d, &mut x) >= 1,
        "a departure re-walks the source"
    );
    assert_eq!(
        chars::power(&d.view(), 0),
        Some(2),
        "only seat 2's card counts"
    );
    assert_oracle(&g, &mut d, &mut x, "departure");
}

/// The board the counted-size tests use: slot 0 is `source`, two more
/// creatures you control and 20 lands you control (the pump's count), pulled
/// once. Under card 6 each creature is 21/21 (a 1/1 and 20 lands).
fn board(source: u32) -> (Box<St>, Box<Dv>, Box<Scratch>) {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, source, 0);
    create(&mut g, &mut d, 1, 3, 0);
    create(&mut g, &mut d, 2, 3, 0);
    for slot in 3..23 {
        create(&mut g, &mut d, slot, 7, 0);
    }
    pull_chars(&g, &mut d, &mut x);
    (g, d, x)
}

/// CR 604.3, 613.4c: with a counted size live, a refresh that moved a count
/// input walks the slots the count's scope reaches (the three creatures you
/// control) and the slots the count reads get their committed entry, so it
/// does not walk the twenty non-member lands. Every step equals a rebuild.
#[test]
fn a_count_input_move_walks_the_members_not_the_battlefield() {
    // The entries a refresh re-tests with no counted size on the board: the
    // ordinary creature as slot 0, the same land entering.
    let (mut g0, mut d0, mut x0) = board(3);
    create(&mut g0, &mut d0, 23, 7, 0);
    let seats = retested(&g0, &mut d0, &mut x0);

    let (mut g, mut d, mut x) = board(6);
    let _arm = gx_alloc::check::arm();
    assert_eq!(chars::power(&d.view(), 0), Some(21), "1/1 and 20 lands");
    create(&mut g, &mut d, 23, 7, 0);
    let entries = retested(&g, &mut d, &mut x);
    assert_eq!(chars::power(&d.view(), 0), Some(22), "21 lands");
    assert!(
        entries <= 3 + 1 + 1 + seats,
        "one land moves the count: three members, the land, the source and the {seats} \
         slots a refresh always re-tests, not the battlefield (24): {entries} re-tested"
    );
    assert_oracle(&g, &mut d, &mut x, "a land enters under a counted size");
}

/// CR 604.3, 613.4c: a tap moves no count input, so on a counted board it is
/// a status patch even in the same batch as a count input's move: the tapped
/// land is no member of the pump's scope, so it is not walked.
#[test]
fn a_tap_beside_a_count_input_move_is_a_patch() {
    let (mut g0, mut d0, mut x0) = board(3);
    let land0 = obj(&g0, 5);
    emit::<NoJournal, (), St>(&mut g0, &mut d0, &mut (), &Event::tap(0, land0), &[]).expect("tap");
    create(&mut g0, &mut d0, 23, 7, 0);
    let seats = retested(&g0, &mut d0, &mut x0);

    let (mut g, mut d, mut x) = board(6);
    assert_eq!(chars::power(&d.view(), 0), Some(21));
    let land = obj(&g, 5);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &Event::tap(0, land), &[]).expect("tap");
    create(&mut g, &mut d, 23, 7, 0);
    let entries = retested(&g, &mut d, &mut x);
    assert_eq!(chars::power(&d.view(), 0), Some(22), "21 lands");
    assert_eq!(
        chars::types(&chars::get(&d.view(), 5).expect("land")),
        LAND,
        "the tapped slot is a land, no member of the pump's scope"
    );
    assert!(
        entries <= 3 + 1 + 1 + 1 + seats,
        "three members, the entering land, the source, one patch and the {seats} slots a \
         refresh always re-tests: {entries} re-tested"
    );
    assert_oracle(&g, &mut d, &mut x, "a tap beside a land entering");
}

/// CR 604.3, 613.4c: a member leaving moves no count input, so the count
/// stands and the other members keep their pump.
#[test]
fn a_member_leaving_keeps_the_count_and_the_other_members_pumped() {
    let (mut g, mut d, mut x) = board(6);
    let body = obj(&g, 1);
    move_to(&mut g, &mut d, body, zone::graveyard(0));
    let _arm = gx_alloc::check::arm();
    pull_chars(&g, &mut d, &mut x);
    assert_eq!(
        chars::power(&d.view(), 0),
        Some(21),
        "the land count did not move"
    );
    assert_eq!(chars::power(&d.view(), 2), Some(22), "the other member");
    assert_oracle(&g, &mut d, &mut x, "a member leaves");
}

/// CR 613.4a: a graveyard count reads a card that left the battlefield in an
/// earlier batch and was not touched since (the walk holds its committed
/// entry).
#[test]
fn a_graveyard_count_reads_an_untouched_graveyard_card() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 1, 0); // the Wight: +1/+1 per opponent's graveyard creature
    create(&mut g, &mut d, 1, 3, 1); // an opponent's creature
    pull_chars(&g, &mut d, &mut x);
    let body = obj(&g, 1);
    move_to(&mut g, &mut d, body, zone::graveyard(1));
    pull_chars(&g, &mut d, &mut x);
    assert_eq!(chars::power(&d.view(), 0), Some(2), "one card in the yard");

    let _arm = gx_alloc::check::arm();
    create(&mut g, &mut d, 2, 7, 0); // an unrelated land enters
    pull_chars(&g, &mut d, &mut x);
    assert_eq!(
        chars::power(&d.view(), 0),
        Some(2),
        "the untouched graveyard card still counts"
    );
    assert_oracle(&g, &mut d, &mut x, "a batch that does not touch the yard");
}

/// CR 303.4m, 613.4c: an Aura with `REL_HOST` and signed multipliers in `ext`
/// scales its host's P/T by the host controller's graveyard count, not the
/// Aura controller's.
#[test]
fn scaled_host_yard_aura_counts_hosts_controller_graveyard() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 3, 1); // host: 2/2 creature controlled by seat 1
    create(&mut g, &mut d, 1, 8, 0); // Aura controlled by seat 0 (-2/-1 per host's yard creature)
    let ev = Event::new(EventKind::Attach, 0)
        .with_a(obj(&g, 1))
        .with_b(obj(&g, 0));
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("attach");
    create_in(&mut g, &mut d, 2, 3, 1, zone::graveyard(1));
    create_in(&mut g, &mut d, 3, 3, 1, zone::graveyard(1));
    create_in(&mut g, &mut d, 4, 3, 0, zone::graveyard(0)); // Aura controller's yard: ignored

    let _arm = gx_alloc::check::arm();
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(-2), "2 + (-2 * 2)");
    assert_eq!(chars::toughness(&v, 0), Some(0), "2 + (-1 * 2)");
    assert_oracle(&g, &mut d, &mut x, "scaled host yard aura");
}
