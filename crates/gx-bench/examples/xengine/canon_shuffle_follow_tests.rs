//! The partner's order of a post-deal library shuffle, applied at gaussian's
//! chance check in place of its own draw (`--shuffles`, CR 701.24a;
//! `crate::canon_shuffle_follow`).

use gx_bench::transition::n4::St;
use gx_core::control::{DecisionKind, Outcome, StepError};
use gx_core::legal::operand::{Action, decode};
use gx_state::event::emit::{CREATE_TOKEN, set_decision};
use gx_state::event::{EmitStore, Event, EventKind, Purpose, SourceFlag, emit};
use gx_state::journal::Full;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, status};

use super::CanonKind;
use super::arrange_tests::{library, with_session};
use crate::canon_chance::{BottomRec, ChanceLog};
use crate::canon_shuffle_follow::{ShuffleScript, armed, install};

/// Seat 1's library by card, top first, before and after gaussian shuffles it
/// (an `Rng` row the fold draws itself) under a script that, with `follow`,
/// holds the partner's order for that shuffle (the library reversed); and the
/// session's trace.
fn shuffled(follow: bool) -> (Vec<u16>, Vec<u16>, String) {
    with_session(CanonKind::Fixed, 7, |sess, _o| {
        let seat = 1u8;
        let lib = library(sess, seat);
        let cards = |g: &mut St| -> Vec<u16> {
            let r = EmitStore::regions(g);
            lib.iter().map(|&s| r.slots[usize::from(s)].card).collect()
        };
        let before = cards(sess.g);
        let n = lib.len();
        let perm: Vec<String> = (0..n).rev().map(|i| i.to_string()).collect();
        let line = format!("R\t0\t{}\t{seat}\t{n}\t{}", sess.k, perm.join(","));
        install(follow.then(|| ShuffleScript::parse(&line).expect("script")));
        sess.out.chance.clear();
        sess.out.chance.follow = armed(0);
        let libs = sess.library_slots();
        sess.out.chance.set_baseline(libs);
        let ev = Event::shuffle(0, seat, 0, SourceFlag::Rng);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &ev, &[])
            .expect("shuffle");
        sess.check_chance();
        install(None);
        (before, cards(sess.g), sess.out.trace.clone())
    })
}

#[test]
fn a_supplied_order_replaces_the_own_draw_at_the_chance_point() {
    let (before, own, _) = shuffled(false);
    let (again, after, trace) = shuffled(true);
    assert_eq!(before, again, "the same deal");
    assert!(
        before.len() > 2 && own != before,
        "gaussian's own draw moved the cards"
    );
    let reversed: Vec<u16> = before.iter().rev().copied().collect();
    assert_eq!(
        after, reversed,
        "the partner's order, applied to the library as the shuffle found it"
    );
    // gaussian's own `R` record now gives the order the library ended in.
    let r = trace
        .lines()
        .find(|l| l.starts_with("R\t"))
        .expect("an R record");
    let n = before.len();
    let perm: Vec<String> = (0..n).rev().map(|i| i.to_string()).collect();
    assert!(
        r.starts_with(&format!("R\t0\t0\t1\t{n}\t{}", perm.join(","))),
        "{r}"
    );
    assert!(!trace.lines().any(|l| l.starts_with("X\t")), "{trace}");
}

/// CR 701.19a, 701.24a: when a library shuffles and then moves a card onto the
/// top before `check_chance()` runs (same library length, different slot
/// order), `follow_shuffle` must not apply a `Tape` shuffle over the moved
/// slots and overwrite the top card; instead it excludes with `Chance` (`X\t`)
/// and leaves the moved top card intact.
#[test]
fn a_post_shuffle_move_to_top_excludes_instead_of_overwriting_top_card() {
    with_session(CanonKind::Fixed, 7, |sess, _o| {
        let seat = 1u8;
        let lib = library(sess, seat);
        let n = lib.len();
        assert!(n > 2);
        let perm: Vec<String> = (0..n).rev().map(|i| i.to_string()).collect();
        let line = format!("R\t0\t{}\t{seat}\t{n}\t{}", sess.k, perm.join(","));
        install(Some(ShuffleScript::parse(&line).expect("script")));
        sess.out.chance.clear();
        sess.out.chance.follow = armed(0);
        let libs = sess.library_slots();
        sess.out.chance.set_baseline(libs);

        // 1. Shuffle the library using gaussian's own RNG.
        let ev = Event::shuffle(0, seat, 0, SourceFlag::Rng);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &ev, &[])
            .expect("shuffle");

        // 2. Move a non-top library slot to the top (same length, different slot
        //    order), as a search-shuffle-put-on-top effect does before
        //    `check_chance()` runs.
        let moved_slot = lib[n - 1];
        let inc = EmitStore::regions(sess.g).slots[usize::from(moved_slot)].incarnation;
        let obj = ObjRef {
            slot: moved_slot,
            incarnation: inc,
        };
        let mv = Event::zone_move(
            0,
            obj.to_u32(),
            zone::pack_dest(zone::library(usize::from(seat)), Pos::Top),
            Cause::Effect,
        );
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &mv, &[])
            .expect("zone_move to top");

        let post_move_slots = library(sess, seat);
        assert_eq!(post_move_slots.len(), n, "same library length");
        assert_eq!(post_move_slots[0], moved_slot, "moved slot is now on top");
        let cards_before_check: Vec<u16> = {
            let r = EmitStore::regions(sess.g);
            post_move_slots
                .iter()
                .map(|&s| r.slots[usize::from(s)].card)
                .collect()
        };

        // 3. Run `check_chance()`: must reject the stale follow and exclude with
        //    `Chance`, leaving the post-move library (and its top card) intact.
        sess.check_chance();
        install(None);

        let after_slots = library(sess, seat);
        let cards_after_check: Vec<u16> = {
            let r = EmitStore::regions(sess.g);
            after_slots
                .iter()
                .map(|&s| r.slots[usize::from(s)].card)
                .collect()
        };
        let trace = &sess.out.trace;
        assert!(
            trace
                .lines()
                .any(|l| l.starts_with("X\t") && l.contains("\tchance\t")),
            "expected Chance exclusion line in trace:\n{trace}"
        );
        assert_eq!(
            cards_after_check, cards_before_check,
            "post-move library cards (including top card) must not be overwritten"
        );
    });
}

/// CR 701.23a, 701.24a: a card found by a search is put on top after the
/// shuffle. The partner's record ends with the same card on top, so gaussian
/// takes the rest of its order, and the positions take the partner's refs.
#[test]
fn a_found_card_on_top_keeps_its_place_under_the_partner_order() {
    with_session(CanonKind::Fixed, 7, |sess, _o| {
        let seat = 1u8;
        let lib = library(sess, seat);
        let n = lib.len() as u16;
        let card = |g: &mut St, s: u16| EmitStore::regions(g).slots[usize::from(s)].card;
        let dealt: Vec<u16> = lib.iter().map(|&s| card(sess.g, s)).collect();
        let names: Vec<u16> = lib
            .iter()
            .map(|&s| sess.refs.ref_of(sess.g, s).expect("a dealt card"))
            .collect();

        // The partner ends with the old card 3 on top and the rest reversed.
        let perm: Vec<u16> = std::iter::once(3)
            .chain((0..n).rev().filter(|&p| p != 3))
            .collect();
        let list = |v: &[u16]| v.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
        let line = format!(
            "R\t0\t{}\t{seat}\t{n}\t{}\t{}",
            sess.k,
            list(&perm),
            list(&names)
        );
        install(Some(ShuffleScript::parse(&line).expect("script")));
        sess.out.chance.clear();
        sess.out.chance.follow = armed(0);
        let libs = sess.library_slots();
        sess.out.chance.set_baseline(libs);

        // gaussian's own shuffle moves each card up one place; then the card
        // that was fourth goes from the third place to the top.
        let own: Vec<u16> = (0..n).map(|j| (j + 1) % n).collect();
        let ev = Event::shuffle(0, seat, 0, SourceFlag::Tape);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &ev, &own)
            .expect("shuffle");
        let slot = lib[2];
        let incarnation = EmitStore::regions(sess.g).slots[usize::from(slot)].incarnation;
        let obj = ObjRef { slot, incarnation };
        let top = zone::pack_dest(zone::library(usize::from(seat)), Pos::Top);
        let mv = Event::zone_move(0, obj.to_u32(), top, Cause::Effect);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &mv, &[])
            .expect("to the top");

        sess.check_chance();
        install(None);

        let now = library(sess, seat);
        let held: Vec<u16> = now.iter().map(|&s| card(sess.g, s)).collect();
        let want: Vec<u16> = perm.iter().map(|&p| dealt[usize::from(p)]).collect();
        assert_eq!(held, want, "the partner's library, card for card");
        let named: Vec<Option<u16>> = now.iter().map(|&s| sess.refs.ref_of(sess.g, s)).collect();
        assert_eq!(named, names.iter().map(|&r| Some(r)).collect::<Vec<_>>());
        let trace = &sess.out.trace;
        assert!(!trace.lines().any(|l| l.starts_with("X\t")), "{trace}");
    });
}

/// CR 601.3b: a decision's list is filled as it is posed. Where the cards it
/// reads have moved since, as they do when a library takes the partner's order,
/// it is posed again from what is there now; an unchanged list stays.
#[test]
fn a_list_that_no_longer_holds_is_posed_again() {
    with_session(CanonKind::Fixed, 7, |sess, o| {
        let mut o = sess.keep_all_mulligans(o).expect("mulligans");
        let mut buf = [0u32; 1024];
        let (d, card) = loop {
            let Outcome::Decision(d) = o else {
                panic!("nothing to play: {o:?}");
            };
            let n = sess.list_codes(&d, &mut buf);
            let of = |&c: &u32| match decode(c) {
                Action::PlayLand { slot, .. } | Action::Cast { slot, .. } => Some(slot),
                _ => None,
            };
            if d.kind == DecisionKind::Priority
                && let Some(card) = buf[..n].iter().find_map(of)
            {
                break (d, card);
            }
            o = sess.apply_native(&d, 0).expect("advance");
        };
        assert_eq!(sess.pose_again(d), d, "nothing moved");
        let slot = card;
        let incarnation = EmitStore::regions(sess.g).slots[usize::from(slot)].incarnation;
        let obj = ObjRef { slot, incarnation };
        let to = zone::pack_dest(zone::library(usize::from(d.seat)), Pos::Bottom);
        let mv = Event::zone_move(0, obj.to_u32(), to, Cause::Effect);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &mv, &[])
            .expect("to the bottom");
        let now = sess.pose_again(d);
        assert!(now.count < d.count && now.tag != d.tag, "{d:?} {now:?}");
        let n = sess.list_codes(&now, &mut buf);
        assert_eq!(n, usize::from(now.count));
        let gone = |&c: &u32| !matches!(decode(c), Action::PlayLand { slot: s, .. } | Action::Cast { slot: s, .. } if s == slot);
        assert!(buf[..n].iter().all(gone));
        sess.apply_native(&now, 0).expect("the new list answers");
    });
}

/// CR 701.24a: a shuffle's row can make the decision posed after it stale and
/// leave its list as it was; it is posed again all the same, or its answer is
/// refused.
#[test]
fn a_decision_gone_stale_with_the_same_list_is_posed_again() {
    with_session(CanonKind::Fixed, 7, |sess, o| {
        let Outcome::Decision(d) = o else {
            panic!("no decision: {o:?}");
        };
        let (a, b) = set_decision(d.seat, d.answerer, d.kind as u8, 0, d.frame, d.count);
        let ev = Event::new(EventKind::SetDecision, 0).with_a(a).with_b(b);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &ev, &[])
            .expect("a control row");
        assert_eq!(sess.apply_native(&d, 0), Err(StepError::Stale));
        let now = sess.pose_again(d);
        assert_eq!((now.kind, now.count), (d.kind, d.count));
        sess.apply_native(&now, 0).expect("the new tag answers");
    });
}

/// CR 401.4: all three cards left in a library went to its bottom at random.
/// They take the order of the partner's record; without one the partner saw no
/// change, so they lie as before; with no partner gaussian's draw stands.
#[test]
fn a_whole_library_put_on_the_bottom_takes_the_partner_order() {
    with_session(CanonKind::Fixed, 7, |sess, _o| {
        let lib = library(sess, 1);
        for &slot in &lib[3..] {
            let incarnation = EmitStore::regions(sess.g).slots[usize::from(slot)].incarnation;
            let obj = ObjRef { slot, incarnation }.to_u32();
            let to = zone::pack_dest(zone::exile(4), Pos::Bottom);
            let mv = Event::zone_move(0, obj, to, Cause::Effect);
            emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &mv, &[])
                .expect("exile");
        }
        let s = &lib[..3];
        let refs = |sess: &mut super::CanonSession<'_, _>| -> Vec<u16> {
            let now = library(sess, 1);
            let of = |&x: &u16| sess.refs.ref_of(sess.g, x).expect("ref");
            now.iter().map(of).collect()
        };
        let rec = BottomRec {
            seat: 1,
            order: s.to_vec(),
            before: vec![s[2], s[0], s[1]],
        };
        let own = refs(sess);
        sess.out.chance.follow = None;
        assert!(sess.follow_bottom(&rec).is_none());
        assert_eq!(refs(sess), own);
        let mut named = own.clone();
        named.sort_unstable();
        let list = |v: &[u16]| v.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
        let line = format!("R\t0\t{}\t1\t3\t1,2,0\t{}\tb", sess.k, list(&named));
        install(Some(ShuffleScript::parse(&line).expect("script")));
        sess.out.chance.follow = armed(0);
        assert!(sess.follow_bottom(&rec).is_some());
        assert_eq!(refs(sess), [named[1], named[2], named[0]]);
        install(Some(ShuffleScript::default()));
        sess.out.chance.follow = armed(0);
        let was = refs(sess);
        assert!(sess.follow_bottom(&rec).is_some());
        assert_eq!(refs(sess), [was[2], was[0], was[1]], "as it lay before");
        install(None);
    });
}

/// A pick among one card moves the generator and excludes nothing; a later move
/// with no row of its own still does.
#[test]
fn a_move_with_no_row_is_seen_after_a_pick_among_one() {
    with_session(CanonKind::Fixed, 7, |sess, _o| {
        sess.out.chance.clear();
        sess.out.chance.share = true;
        sess.rng_seen = EmitStore::regions(sess.g).header.rng;
        let one = Event::chance(0, Purpose::Pick, 1, 0, SourceFlag::Rng);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &one, &[]).expect("pick");
        sess.check_chance();
        assert!(!sess.chance_noted, "{}", sess.out.trace);
        sess.check_chance();
        assert!(!sess.chance_noted, "{}", sess.out.trace);
        // The session's log does not see this one.
        let ev = Event::shuffle(0, 1, 0, SourceFlag::Rng);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut ChanceLog::default(), &ev, &[])
            .expect("shuffle");
        sess.check_chance();
        assert!(sess.chance_noted);
        assert!(
            sess.out.trace.contains("random state moved"),
            "{}",
            sess.out.trace
        );
    });
}

/// A step that drew from the library it shuffled took the partner's result
/// itself (`canon_chance_step.rs`): the check after it writes that result's line
/// and does not hold the partner's shorter library against this one.
#[test]
fn a_shuffle_the_step_settled_is_not_followed_again() {
    with_session(CanonKind::Fixed, 7, |sess, _o| {
        sess.out.chance.clear();
        sess.out.chance.share = true;
        let libs = sess.library_slots();
        sess.out.chance.set_baseline(libs);
        let line = format!("R\t0\t{}\t1\t2\t1,0\t16,17", sess.k);
        install(Some(ShuffleScript::parse(&line).expect("script")));
        sess.out.chance.follow = armed(0);
        let ev = Event::shuffle(0, 1, 0, SourceFlag::Rng);
        emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &ev, &[])
            .expect("shuffle");
        let settled = "R\tsettled in the step".to_string();
        sess.out.chance.settled.push((1, settled.clone()));
        let before = library(sess, 1);
        sess.check_chance();
        install(None);
        assert!(!sess.chance_noted, "{}", sess.out.trace);
        assert_eq!(library(sess, 1), before);
        assert!(sess.out.chance.settled.is_empty());
        assert!(sess.out.trace.lines().any(|l| l == settled));
    });
}

/// A token shuffled into its owner's library (CR 111.8, 701.24a) ceases to exist
/// before the next decision (CR 111.7, 704.5d), and the partner's record is of
/// the cards alone. gaussian's shuffle moved the token to a card's slot and a
/// card to the token's, so the cards are found by the slots they were dealt to,
/// and the library takes the partner's order and names.
#[test]
fn a_shuffle_with_a_token_in_the_library_follows_the_partner() {
    with_session(CanonKind::Fixed, 7, |sess, _o| {
        let seat = 1u8;
        let lib = library(sess, seat);
        let name = |sess: &mut super::CanonSession<'_, _>, s: u16| sess.refs.ref_of(sess.g, s);
        let names: Vec<u16> = lib.iter().map(|&s| name(sess, s).unwrap()).collect();
        let card = |g: &mut St, s: u16| EmitStore::regions(g).slots[usize::from(s)].card;
        let cards: Vec<u16> = lib.iter().map(|&s| card(sess.g, s)).collect();
        sess.out.chance.clear();
        let (n, k) = (lib.len(), sess.k);
        let csv = |v: &mut dyn Iterator<Item = u16>| v.map(|i| i.to_string()).collect::<Vec<_>>();
        let perm = csv(&mut (0..n as u16).rev()).join(",");
        let refs = csv(&mut names.iter().copied()).join(",");
        let line = format!("R\t0\t{k}\t{seat}\t{n}\t{perm}\t{refs}");
        install(Some(ShuffleScript::parse(&line).expect("script")));
        sess.out.chance.follow = armed(0);

        // The token, made and shuffled in.
        let r = EmitStore::regions(sess.g);
        let free = r.slots.iter().skip(1).position(|s| s.card == 0);
        let slot = free.expect("a free slot") as u16 + 1;
        let bf = zone::pack_dest(zone::battlefield(r.n), Pos::Top);
        let made = Event::zone_move(0, u32::from(slot), bf, Cause::Create)
            .with_b(u32::from(cards[0]) | u32::from(seat) << 24)
            .with_flags(CREATE_TOKEN);
        let run = |sess: &mut super::CanonSession<'_, _>, ev: Event| {
            emit::<Full, ChanceLog, St>(sess.g, sess.d, &mut sess.out.chance, &ev, &[])
                .expect("row");
        };
        run(sess, made);
        let libs = sess.library_slots();
        sess.out.chance.set_baseline(libs);
        let at = |g: &mut St, slot: u16| {
            let incarnation = EmitStore::regions(g).slots[usize::from(slot)].incarnation;
            ObjRef { slot, incarnation }.to_u32()
        };
        let to = zone::pack_dest(zone::library(usize::from(seat)), Pos::Top);
        let token = at(sess.g, slot);
        run(sess, Event::zone_move(0, token, to, Cause::Effect));
        run(sess, Event::shuffle(0, seat, 0, SourceFlag::Rng));
        let is_token = |g: &mut St, s: u16| {
            EmitStore::regions(g).slots[usize::from(s)].status & status::TOKEN != 0
        };
        let with_token = library(sess, seat);
        assert_eq!(with_token.len(), n + 1);
        let ended = with_token
            .into_iter()
            .find(|&s| is_token(sess.g, s))
            .unwrap();
        assert_ne!(ended, slot, "the shuffle put a card where the token stood");
        let gone = zone::pack_dest(zone::NONE, Pos::Top);
        let token = at(sess.g, ended);
        run(sess, Event::zone_move(0, token, gone, Cause::Cease));

        sess.check_chance();
        install(None);
        assert!(!sess.chance_noted, "{}", sess.out.trace);
        let after = library(sess, seat);
        let now: Vec<u16> = after.iter().map(|&s| card(sess.g, s)).collect();
        assert_eq!(now, cards.iter().rev().copied().collect::<Vec<_>>());
        let called: Vec<u16> = after.iter().map(|&s| name(sess, s).unwrap()).collect();
        assert_eq!(called, names, "a library is named by position");
    });
}

/// Stand-in book plus 0-mana sorceries for chance-following tests:
/// card 5 flips once (CR 705.1); card 6 chains two flips; card 7 draws a card
/// and discards a card at random in the same step (CR 701.9b).
struct FlipBook {
    base: crate::self_check::StandInBook,
    one: Vec<gx_prog::op::d02_ir_program_filters::Op>,
    two: Vec<gx_prog::op::d02_ir_program_filters::Op>,
    draw_discard: Vec<gx_prog::op::d02_ir_program_filters::Op>,
    consts: Vec<u32>,
}

impl FlipBook {
    fn new() -> Self {
        let asm = |text: &str| {
            let mut ops = vec![gx_prog::op::d02_ir_program_filters::Op::ZERO; 16];
            let n = gx_prog::op::assemble(text, &mut ops).expect("assemble flip");
            ops.truncate(n);
            ops
        };
        Self {
            base: crate::self_check::StandInBook::new(),
            one: asm("FLIP r0, ctx.controller\n\
                 EQ r1, r0, #0\n\
                 JUMP_IF_NOT r1, #4\n\
                 GAIN_LIFE ctx.controller, #3\n\
                 LOSE_LIFE ctx.controller, #25\n\
                 RET"),
            two: asm("FLIP r0, ctx.controller\n\
                 EQ r1, r0, #0\n\
                 JUMP_IF_NOT r1, #8\n\
                 GAIN_LIFE ctx.controller, #3\n\
                 FLIP r0, ctx.controller\n\
                 EQ r1, r0, #0\n\
                 JUMP_IF_NOT r1, #8\n\
                 GAIN_LIFE ctx.controller, #5\n\
                 LOSE_LIFE ctx.controller, #30\n\
                 RET"),
            draw_discard: asm("DRAW ctx.controller, #1\n\
                 CHOOSE_RANDOM r0, #0, ctx.controller\n\
                 SET_OP s0, s0, #0\n\
                 SET_ADD s0, r0, #0\n\
                 MOVE_SET s0, #3, #4\n\
                 LOSE_LIFE ctx.controller, #25\n\
                 RET"),
            consts: vec![0],
        }
    }
}

impl gx_view::ce::part::Program for FlipBook {
    fn face(&self, card: u16, face: u8) -> gx_view::ce::part::Face {
        if matches!(card, 5..=7) {
            gx_view::ce::part::Face {
                types: gx_compile::layout::types::SORCERY,
                colours: 1,
                name: u32::from(card),
                ..gx_view::ce::part::Face::default()
            }
        } else {
            self.base.face(card, face)
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<gx_prog::spell::Spell<'_>> {
        let (ops, regs) = match card {
            5 => (&self.one, 2),
            6 => (&self.two, 2),
            7 => (&self.draw_discard, 1 | 1 << 4),
            _ => return self.base.spell(card, face),
        };
        Some(gx_prog::spell::Spell {
            cost: [0; 8],
            timing: gx_prog::spell::Timing::Sorcery,
            ops,
            consts: &self.consts,
            regs,
            routine: card,
            ..gx_prog::spell::Spell::EMPTY
        })
    }

    fn spell_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
        self.spell(routine, 0)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        self.base.ability(card, face, i)
    }

    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        self.base.ability_by_routine(routine)
    }

    fn identity(&self, card: u16) -> u8 {
        self.base.identity(card)
    }
}

fn run_flip_game(card: u16, script: Option<&str>) -> super::CanonGameOut {
    let book = FlipBook::new();
    let mut d0 = vec![2u16; 20];
    d0[0] = card;
    let d1 = vec![2u16; 20];
    let seats = [
        crate::canon_state::SeatDeck {
            file_name: "a.txt",
            main: &d0,
            commanders: &[],
            expanded: &d0,
        },
        crate::canon_state::SeatDeck {
            file_name: "b.txt",
            main: &d1,
            commanders: &[],
            expanded: &d1,
        },
    ];
    let cfg = super::CanonRunCfg {
        game_idx: 0,
        seed: 7,
        policy: CanonKind::Random,
        life: 20,
        format: gx_prog::format::FormatId::Legacy as u8,
        record_trace: true,
        verbose: false,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        max_turns: 20,
        max_decisions: crate::MAX_DECISIONS,
        seats: &seats,
        facts: None,
    };
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(gx_bench::transition::n4::Dv::ZERO),
        Box::new(gx_state::scratch::n4::Scratch::ZERO),
    );
    install(script.map(|s| ShuffleScript::parse(s).expect("flip script")));
    let out = super::play_canon_with(
        &mut g,
        &mut d,
        &mut x,
        &book,
        &cfg,
        crate::deal::DealMode::Ordered,
        None,
    )
    .expect("flip game");
    install(None);
    out
}

/// CR 705.1, 705.2: a coin flip after the deal follows the partner's `R … f`
/// record (`0` heads/won, `1` tails/lost) end to end without excluding the
/// game; a missing or wrong-seat record leaves `X chance`.
#[test]
fn coin_flips_follow_partner_f_records_end_to_end() {
    let bare = run_flip_game(5, None);
    let x_line = bare
        .trace_lines
        .lines()
        .find(|l| l.starts_with("X\t") && l.contains("\tchance\t"))
        .unwrap_or_else(|| panic!("unfollowed flip excludes as chance:\n{}", bare.trace_lines));
    let k: u32 = x_line.split('\t').nth(2).unwrap().parse().unwrap();

    let won = run_flip_game(5, Some(&format!("R\t0\t{k}\t0\t1\t0\tf\n")));
    assert!(
        !won.trace_lines.contains("\tchance\t"),
        "{}",
        won.trace_lines
    );
    assert_eq!(won.life[0], -2, "0 (won) gained 3 before losing 25");

    let lost = run_flip_game(5, Some(&format!("R\t0\t{k}\t0\t1\t1\tf\n")));
    assert!(
        !lost.trace_lines.contains("\tchance\t"),
        "{}",
        lost.trace_lines
    );
    assert_eq!(lost.life[0], -5, "1 (lost) skipped the 3 life gain");

    // Wrong seat or wrong decision stays excluded as chance.
    let wrong_seat = run_flip_game(5, Some(&format!("R\t0\t{k}\t1\t1\t0\tf\n")));
    assert!(
        wrong_seat.trace_lines.contains("\tchance\t"),
        "{}",
        wrong_seat.trace_lines
    );
    let wrong_k = run_flip_game(5, Some(&format!("R\t0\t{}\t0\t1\t0\tf\n", k + 1)));
    assert!(
        wrong_k.trace_lines.contains("\tchance\t"),
        "{}",
        wrong_k.trace_lines
    );
}

/// CR 705.1, 705.2: chained flips read bits in order (whether one multi-bit
/// record or separate `f` records) and leave `X chance` when a flip has no bit.
#[test]
fn chained_coin_flips_follow_in_order_and_reject_short_records() {
    let bare = run_flip_game(6, None);
    let x_line = bare
        .trace_lines
        .lines()
        .find(|l| l.starts_with("X\t") && l.contains("\tchance\t"))
        .expect("unfollowed chained flip excludes as chance");
    let k: u32 = x_line.split('\t').nth(2).unwrap().parse().unwrap();

    // Two separate records: win then win -> +3 +5 -30 = -2.
    let two_lines = format!("R\t0\t{k}\t0\t1\t0\tf\nR\t0\t{k}\t0\t1\t0\tf\n");
    let ww = run_flip_game(6, Some(&two_lines));
    assert!(!ww.trace_lines.contains("\tchance\t"), "{}", ww.trace_lines);
    assert_eq!(ww.life[0], -2);

    // One multi-bit record: win then lose -> +3 -30 = -7.
    let wl = run_flip_game(6, Some(&format!("R\t0\t{k}\t0\t2\t0,1\tf\n")));
    assert!(!wl.trace_lines.contains("\tchance\t"), "{}", wl.trace_lines);
    assert_eq!(wl.life[0], -7);

    // Lose on first flip -> only one flip needed -> -10.
    let l = run_flip_game(6, Some(&format!("R\t0\t{k}\t0\t1\t1\tf\n")));
    assert!(!l.trace_lines.contains("\tchance\t"), "{}", l.trace_lines);
    assert_eq!(l.life[0], -10);

    // Win on first flip with no second bit -> stays X chance.
    let short = run_flip_game(6, Some(&format!("R\t0\t{k}\t0\t1\t0\tf\n")));
    assert!(
        short.trace_lines.contains("\tchance\t"),
        "{}",
        short.trace_lines
    );
}

/// CR 701.9b: when a step adds a card to a player's hand and then discards a
/// card at random in the same step, following the partner's `R ... c` record
/// tracks the hand through the step and discards the exact named card (even
/// when it is the card just added to hand) without excluding as `chance`.
#[test]
fn random_discard_after_draw_in_same_step_follows_partner_c_record() {
    let bare = run_flip_game(7, None);
    let x_line = bare
        .trace_lines
        .lines()
        .find(|l| l.starts_with("X\t") && l.contains("\tchance\t"))
        .expect("unfollowed random discard excludes as chance");
    let k: u32 = x_line.split('\t').nth(2).unwrap().parse().unwrap();
    // Seat 0's top library card at deal is pos 7 -> dealt ref 16 + 7 = 23.
    let followed = run_flip_game(7, Some(&format!("R\t0\t{k}\t0\t1\t0\t23\tc\n")));
    assert!(
        !followed.trace_lines.contains("\tchance\t"),
        "expected random discard of newly drawn card to follow cleanly:\n{}",
        followed.trace_lines
    );
}
