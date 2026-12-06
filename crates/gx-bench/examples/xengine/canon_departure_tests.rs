//! `#1920` (CR 800.4a, 104.2a; D-TC2-468): a departure that ends the game is
//! `GameOver` alone and the final store keeps the leavers' objects, by design.
//! The canonical projection follows the rule anyway: every object a left seat
//! owns has left the game, so the game-over projection lists none of them and
//! reports a left seat's hand and library counts as 0. Outside game over the
//! projection is unchanged.
//!
//! A permanent a leaver controls but does not own cannot be resolved from the
//! store (which control effect ends is not readable there), so the capture
//! counts such permanents and `TraceOut::sync_from` writes an
//! `X unencodable game-over leaver control` row the comparer excludes the game
//! on, rather than guessing the controller.

use core::mem::offset_of;

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::{Ctx, Env, GAME_OVER_FLAG, Outcome, step};
use gx_oracle::canon::{MAX_SEATS, SeatProjection, StartGame};
use gx_oracle::trace::{ExceptionClass, Record, parse_line};
use gx_prog::format::FormatId;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::Program;

use super::mana::ManaPlan;
use super::{
    CanonKind, CanonRunCfg, CanonSession, FollowLog, LsLog, PayLog, PayScript, Script, SeatPolicy,
    start_engine,
};
use crate::canon_state::{CountingRng, ProjBuffers, RefTable, SeatDeck, TraceOut, snapshot_deal};
use crate::canon_view::FactsTable;
use crate::self_check::{StandInBook, standin_decks};

/// Four seats, and the stand-in deck's plain 2/2 as the board's invented card.
const SEATS: u16 = 4;
const CARD_PLAIN: u16 = 2;
/// The seat header's `left` mask and `flags` byte (13-seat-header.toml).
const LEFT: usize = offset_of!(SeatHeader, left);
const FLAGS: usize = offset_of!(SeatHeader, flags);
/// Decisions the driver answers before a drive gives up.
const MAX_DRIVE: usize = 4000;

#[allow(clippy::too_many_arguments)] // a test helper that wires one session by hand
fn test_session<'a, P: Program>(
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    book: &'a P,
    policy: CanonKind,
    record_trace: bool,
    facts: Option<&'a FactsTable>,
    start: StartGame,
    refs: RefTable,
) -> CanonSession<'a, P> {
    let pols = (0..4)
        .map(|s| SeatPolicy::new(policy, 42, s as u8))
        .collect();
    CanonSession {
        g,
        d,
        x,
        book,
        rng: CountingRng::new(42),
        policy,
        seats: 4,
        seed: 42,
        pols,
        refs,
        start,
        facts,
        mulligans: [0; MAX_SEATS],
        views: crate::canon_view::ViewBuffers::default(),
        sync_proj: ProjBuffers::default(),
        cands: Vec::new(),
        atk_rows: Vec::new(),
        atk_chosen: Vec::new(),
        blk_rows: Vec::new(),
        asked: Vec::new(),
        divide_plan: Vec::new(),
        combat_plans: Vec::new(),
        src_occ: Vec::new(),
        kick: Default::default(),
        commanders: [1, 1, 1, 1, 0, 0, 0, 0],
        k: 0,
        canon: 0,
        native: 0,
        elided: 0,
        lands: 0,
        casts: 0,
        attackers: 0,
        stopped: false,
        stalled: false,
        chance_noted: false,
        rng_after_deal: [0; 32],
        used_mana: Vec::new(),
        mana_plan: ManaPlan::empty(),
        pay: PayLog::new(false),
        last_answer: None,
        fallback_answer: None,
        follow: FollowLog::new(false, PayScript::default()),
        ls: LsLog::new(false, Script::default()),
        opts: Vec::new(),
        out: TraceOut::new(0, record_trace, false),
        kinds: None,
    }
}

/// A four-seat `canon-fixed` session at its first decision, on the stand-in
/// book and decks, with the session's own trace armed.
fn with_session<R>(
    book: &StandInBook,
    f: impl FnOnce(&mut CanonSession<'_, StandInBook>, Outcome) -> R,
) -> R {
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&file_name| SeatDeck {
            file_name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy: CanonKind::Fixed,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        max_turns: 2,
        max_decisions: 2000,
        seats: &seats,
        facts: None,
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(&mut g, &mut d, &mut x, book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        book,
        CanonKind::Fixed,
        true,
        None,
        sg,
        refs,
    );
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    f(&mut sess, o)
}

/// Puts `card` on the battlefield under `owner`, not summoning sick, stamped
/// `at`, and returns its slot.
fn create_permanent<P: Program>(
    sess: &mut CanonSession<'_, P>,
    card: u16,
    owner: u8,
    at: u32,
) -> u16 {
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
    let b = cx.batch().expect("batch");
    let to = pack_dest(zone::battlefield(usize::from(SEATS)), Pos::Bottom);
    let ev =
        Event::zone_move(b, at, to, Cause::Create).with_b(u32::from(card) | u32::from(owner) << 24);
    let created = cx.emit_with(&ev, &[]).expect("create permanent");
    let sl = &mut EmitStore::regions(sess.g).slots[usize::from(created.slot)];
    sl.set_controller(owner);
    sl.status &= !status::SICK;
    created.slot
}

/// Destroys the permanent in `slot` into seat `seat`'s graveyard (CR 701.7a).
fn destroy_to_graveyard<P: Program>(sess: &mut CanonSession<'_, P>, slot: u16, seat: u8) {
    let inc = EmitStore::regions(sess.g).slots[usize::from(slot)].incarnation;
    let obj = ObjRef {
        slot,
        incarnation: inc,
    };
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
    let b = cx.batch().expect("batch");
    let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
    let ev = Event::zone_move(b, obj.to_u32(), to, Cause::Destroy);
    cx.emit_with(&ev, &[]).expect("destroy");
}

/// Takes the driver's next outcome from the store, as the game's step entry
/// does: the decision the frames pose now, not the one held before the board
/// changed.
fn next_outcome<P: Program>(sess: &mut CanonSession<'_, P>) -> Outcome {
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    step::<NoJournal, (), St, CountingRng>(sess.g, sess.d, &mut (), &mut env).expect("step")
}

fn left_mask<P: Program>(sess: &mut CanonSession<'_, P>) -> u8 {
    EmitStore::regions(sess.g).header.seat_fields[LEFT]
}

fn header_flags<P: Program>(sess: &mut CanonSession<'_, P>) -> u8 {
    EmitStore::regions(sess.g).header.seat_fields[FLAGS]
}

/// Seat `seat` loses the game at 0 life (CR 704.5a), the engine-idiomatic
/// way: a `LoseLife` row, so the store's life and the derived facets agree.
fn lose_the_game<P: Program>(sess: &mut CanonSession<'_, P>, seat: u8) {
    let ev = Event::lose_life(0, seat, 40, 0);
    emit::<NoJournal, (), St>(sess.g, sess.d, &mut (), &ev, &[]).expect("lose life");
}

/// Answers the driver's own handler for every decision until seat `seat`'s
/// left flag is set, and returns the outcome at that point.
fn drive_to_left<P: Program>(sess: &mut CanonSession<'_, P>, mut o: Outcome, seat: u8) -> Outcome {
    let bit = 1u8 << seat;
    for _ in 0..MAX_DRIVE {
        if left_mask(sess) & bit != 0 {
            return o;
        }
        let Outcome::Decision(d) = o else {
            panic!("the game ended before seat {seat} left: {o:?}");
        };
        o = sess.handle_decision(d).expect("handle decision");
        assert!(
            !sess.stopped,
            "session stopped: {:?}",
            sess.out.trace.lines().last()
        );
    }
    panic!("seat {seat} did not leave within {MAX_DRIVE} decisions");
}

/// Answers decisions until the game ends.
fn drive_to_over<P: Program>(sess: &mut CanonSession<'_, P>, mut o: Outcome) -> Outcome {
    for _ in 0..MAX_DRIVE {
        let Outcome::Decision(d) = o else {
            return o;
        };
        o = sess.handle_decision(d).expect("handle decision");
        assert!(
            !sess.stopped,
            "session stopped: {:?}",
            sess.out.trace.lines().last()
        );
    }
    panic!("the game did not end within {MAX_DRIVE} decisions");
}

/// The owner seat of every canonical ref a live slot carries: the dealt cards
/// by the ref table's dealt ref, the created objects by the slot's owner.
fn owners_by_ref(refs: &mut RefTable, g: &mut St) -> std::collections::BTreeMap<u16, u8> {
    let mut out = std::collections::BTreeMap::new();
    let n = EmitStore::regions(g).slots.len();
    for i in 0..n {
        let (card, st, owner) = {
            let Some(sl) = EmitStore::regions(g).slots.get(i) else {
                continue;
            };
            (sl.card, sl.status, sl.owner())
        };
        if card == 0 && st & status::TOKEN == 0 {
            continue;
        }
        if let Some(r) = refs.ref_of(g, i as u16) {
            out.insert(r, owner);
        }
    }
    out
}

/// Asserts the projection lists no object a seat of `left` owns, and that
/// every left seat's hand and library counts are 0.
fn assert_no_left_owned(pb: &ProjBuffers, refs: &mut RefTable, g: &mut St, left: u8) {
    let mut listed: Vec<(&str, Vec<u16>)> = vec![
        (
            "battlefield",
            pb.battlefield.iter().map(|e| e.obj_ref).collect(),
        ),
        ("graveyard", pb.graveyard.clone()),
        ("exile", pb.exile.clone()),
        ("command", pb.command.clone()),
        ("stack", pb.stack.clone()),
    ];
    let owners = owners_by_ref(refs, g);
    for (zone_name, obj_refs) in listed.drain(..) {
        for r in obj_refs {
            let owner = owners
                .get(&r)
                .copied()
                .unwrap_or_else(|| panic!("{zone_name} ref {r} names no live object"));
            assert!(
                left & (1 << owner) == 0,
                "{zone_name} ref {r} is owned by left seat {owner} (left mask {left:04b})"
            );
        }
    }
    let empty = SeatProjection {
        life: 0,
        lost: 0,
        poison: 0,
        hand_count: 0,
        library_count: 0,
        commander_tax: 0,
        commander_damage: &[],
    };
    let mut seats = [empty; MAX_SEATS];
    let n = pb.seat_projs(&mut seats);
    for (s, sp) in seats[..n].iter().enumerate() {
        if left & (1 << s) == 0 {
            continue;
        }
        assert_eq!(sp.lost, 1, "seat {s} is in the header's left mask as lost");
        assert_eq!(sp.hand_count, 0, "left seat {s} hand_count");
        assert_eq!(sp.library_count, 0, "left seat {s} library_count");
    }
}

/// `#1920` (CR 800.4a, 104.2a): seats 2 and 3 lose with the game still on,
/// so their 800.4a steps cease their objects; seat 1 loses last, which ends
/// the game, and the store keeps its objects (`GameOver` alone, D-TC2-468).
/// The final projection must list no object a left seat owns anyway.
#[test]
fn a_game_over_projection_lists_no_object_a_left_seat_owns() {
    let book = StandInBook::new();
    with_session(&book, |sess, _o| {
        // The board: seat 0 keeps a permanent the winner's row must show;
        // seat 1 keeps one and loses another to its graveyard; seats 2 and 3
        // keep one each that their own non-final departures must cease.
        let keep0 = create_permanent(sess, CARD_PLAIN, 0, 300);
        let keep1 = create_permanent(sess, CARD_PLAIN, 1, 301);
        let grave1 = create_permanent(sess, CARD_PLAIN, 1, 302);
        destroy_to_graveyard(sess, grave1, 1);
        create_permanent(sess, CARD_PLAIN, 2, 303);
        create_permanent(sess, CARD_PLAIN, 3, 304);
        sess.refs.sync_created(sess.g);
        let keep0_ref = sess.refs.ref_of(sess.g, keep0).expect("seat 0 ref");
        let keep1_ref = sess.refs.ref_of(sess.g, keep1).expect("seat 1 ref");
        let grave1_ref = sess
            .refs
            .ref_of(sess.g, grave1)
            .expect("seat 1 graveyard ref");

        // CR 704.5a: seats 2 and 3 reach 0 life while the game is still on.
        for seat in [2u8, 3] {
            lose_the_game(sess, seat);
            let o = next_outcome(sess);
            drive_to_left(sess, o, seat);
        }

        // No game-over flag yet, so nothing is filtered: every live seat's
        // object is still in the projection the sync point carries.
        let mut mid = ProjBuffers::default();
        mid.capture(sess.g, &mut sess.refs, 4, None);
        assert!(
            mid.battlefield.iter().any(|e| e.obj_ref == keep1_ref),
            "a mid-game projection keeps a live seat's permanent"
        );
        assert!(
            mid.graveyard.contains(&grave1_ref),
            "a mid-game projection keeps a live seat's graveyard card"
        );
        assert_eq!(
            mid.leaver_control, 0,
            "no leaver controls a permanent it does not own here"
        );

        // CR 104.2a: seat 1 loses last, which ends the game.
        lose_the_game(sess, 1);
        let o = next_outcome(sess);
        let o = drive_to_over(sess, o);
        assert!(matches!(o, Outcome::Over), "the game must end: {o:?}");
        assert_eq!(left_mask(sess), 0b1110, "seats 1, 2 and 3 left");
        assert_ne!(
            header_flags(sess) & GAME_OVER_FLAG,
            0,
            "the store carries the game-over flag"
        );

        let mut pb = ProjBuffers::default();
        pb.capture(sess.g, &mut sess.refs, 4, None);
        assert_no_left_owned(&pb, &mut sess.refs, sess.g, 0b1110);
        assert!(
            pb.battlefield.iter().any(|e| e.obj_ref == keep0_ref),
            "the winner's permanent stays on the battlefield"
        );
    });
}

/// `#1920` (CR 800.4a): a permanent a leaver controls but does not own cannot
/// be resolved from the store -- which control effect ends is not readable
/// there -- so the game-over capture counts it and `TraceOut::sync_from`
/// writes an `X unencodable game-over leaver control` row, on which the
/// comparer excludes the game, instead of guessing the controller.
#[test]
fn a_permanent_a_leaver_controls_is_counted_and_the_game_excluded() {
    let book = StandInBook::new();
    with_session(&book, |sess, _o| {
        // Seat 0 owns a permanent that seat 1 controls at the end.
        let controlled = create_permanent(sess, CARD_PLAIN, 0, 300);
        EmitStore::regions(sess.g).slots[usize::from(controlled)].set_controller(1);
        sess.refs.sync_created(sess.g);
        let controlled_ref = sess
            .refs
            .ref_of(sess.g, controlled)
            .expect("the controlled permanent's ref");

        for seat in [2u8, 3] {
            lose_the_game(sess, seat);
            let o = next_outcome(sess);
            drive_to_left(sess, o, seat);
        }
        lose_the_game(sess, 1);
        let o = next_outcome(sess);
        let o = drive_to_over(sess, o);
        assert!(matches!(o, Outcome::Over), "the game must end: {o:?}");
        assert_eq!(left_mask(sess), 0b1110, "seats 1, 2 and 3 left");

        let mut pb = ProjBuffers::default();
        pb.capture(sess.g, &mut sess.refs, 4, None);
        assert_eq!(
            pb.leaver_control, 1,
            "one permanent a left seat controls but does not own"
        );
        assert!(
            pb.battlefield.iter().any(|e| e.obj_ref == controlled_ref),
            "the seat-0 owner keeps the permanent; the projection does not guess"
        );
        assert_no_left_owned(&pb, &mut sess.refs, sess.g, 0b1110);

        let mut out = TraceOut::new(0, true, false);
        out.sync_from(0, &pb);
        let row = out.trace.lines().find_map(|line| match parse_line(line) {
            Ok(Record::Exception(e))
                if e.class == ExceptionClass::Unencodable
                    && e.detail == "game-over leaver control" =>
            {
                Some(e)
            }
            _ => None,
        });
        assert!(
            row.is_some(),
            "the exclusion row must be written, trace:\n{}",
            out.trace
        );
    });
}
