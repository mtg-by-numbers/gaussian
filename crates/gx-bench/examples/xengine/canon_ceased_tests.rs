//! `#1568` (review item 19, CR 704.5d; canon grain rule 10): a trigger whose
//! source has left the game still carries its owner seat. A token that dies
//! with a dies trigger is ceased by state-based action 704.5d before the
//! pending triggers are ordered, so its slot is free (or reused) by then: the
//! owner flag must come from the ref table's cached owner, not the live slot.

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome};
use gx_oracle::canon::{act, flag_owner, kind, owner_flag, pack, unpack};
use gx_oracle::trace::{Record, parse_line};
use gx_prog::filter::Filter;
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{On, Spell, Target, Trigger, seat as trig_seat, this};
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};

use super::super::super::super::{CanonKind, CanonRunCfg, start_engine};
use super::super::test_session;
use super::{CARD_PLAIN, SEATS, advance_to, create_permanent};
use crate::canon_adapter::CanonSession;
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};
use crate::self_check::{StandInBook, standin_decks};

/// Invented card id of a 0/0 creature (it dies to 704.5f) whose dies trigger
/// targets a creature.
const CARD_DYER: u16 = 40;
const RT_DYER: u16 = 0x5C00;
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, types::CREATURE, false)];

/// The stand-in book plus [`CARD_DYER`].
struct DiesBook {
    base: StandInBook,
    ret_ops: Vec<Op>,
}

impl DiesBook {
    fn new() -> Self {
        Self {
            base: StandInBook::new(),
            ret_ops: asm("RET"),
        }
    }
}

fn asm(src: &str) -> Vec<Op> {
    let mut ops = vec![Op::ZERO; 8];
    let n = gx_prog::op::assemble(src, &mut ops).expect("assemble");
    ops.truncate(n);
    ops
}

impl Program for DiesBook {
    fn face(&self, card: u16, face: u8) -> Face {
        if card == CARD_DYER {
            // 704.5f: a creature with toughness 0 dies to a state-based
            // action, which is how the board below empties in one batch.
            Face {
                types: types::CREATURE,
                power: 0,
                toughness: 0,
                mana_value: 9,
                name: u32::from(card),
                ..Face::default()
            }
        } else {
            self.base.face(card, face)
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.base.spell(card, face)
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.base.spell_by_routine(routine)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        self.base.ability(card, face, i)
    }

    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        self.base.ability_by_routine(routine)
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        (card == CARD_DYER && i == 0).then_some(Trigger {
            on: On::Die,
            seat: trig_seat::ANY,
            this: this::SOURCE,
            filter: Filter::ANY,
            effect: Spell {
                targets: &ONE_CREATURE,
                ops: &self.ret_ops,
                regs: 1,
                routine: RT_DYER,
                ..Spell::EMPTY
            },
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == RT_DYER)
            .then(|| self.trigger(CARD_DYER, 0, 0))
            .flatten()
    }

    fn identity(&self, card: u16) -> u8 {
        self.base.identity(card)
    }
}

/// Puts `card` on the battlefield under `owner` as a **token** (CR 111.1),
/// not summoning sick, stamped `at`, and returns its slot.
fn create_token<P: Program>(sess: &mut CanonSession<'_, P>, card: u16, owner: u8, at: u32) -> u16 {
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
    let b = cx.batch().expect("batch");
    let to = pack_dest(zone::battlefield(usize::from(SEATS)), Pos::Bottom);
    let ev = Event::zone_move(b, at, to, Cause::Create)
        .with_b(u32::from(card) | u32::from(owner) << 24)
        .with_flags(CREATE_TOKEN);
    let created = cx.emit_with(&ev, &[]).expect("create token");
    let sl = &mut EmitStore::regions(sess.g).slots[usize::from(created.slot)];
    sl.set_controller(owner);
    sl.status &= !status::SICK;
    assert_ne!(sl.status & status::TOKEN, 0, "created object is a token");
    created.slot
}

/// The posed decisions of kind `dec_kind` with their purpose, in trace order.
fn posed(trace: &str, dec_kind: u8) -> Vec<gx_oracle::trace::DecisionRec> {
    let mut out = Vec::new();
    for line in trace.lines() {
        if let Ok(Record::Decision(r)) = parse_line(line)
            && r.kind == dec_kind
        {
            out.push(r);
        }
    }
    out
}

/// The options of decision `k`, from its `O` record.
fn opts_of(trace: &str, k: u32) -> Vec<u64> {
    let mut buf = [0u64; 64];
    for line in trace.lines() {
        if let Ok(Record::OptionsRaw { k: rk, raw, .. }) = parse_line(line)
            && rk == k
        {
            let n = gx_oracle::trace::parse_options_into(raw, &mut buf).expect("options");
            return buf[..n].to_vec();
        }
    }
    Vec::new()
}

fn with_session<R>(
    book: &DiesBook,
    f: impl FnOnce(&mut CanonSession<'_, DiesBook>, Outcome) -> R,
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
        verbose: true,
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
    sess.out.verbose = true;
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    f(&mut sess, o)
}

/// The board: seat 2 owns a [`CARD_DYER`] **token** (created first, so the
/// lowest ref, and so placed first and first to resolve) and a non-token
/// [`CARD_DYER`]; two 2/2s give each dies trigger two legal targets. The next
/// state-based check kills both 0/0s, the token ceases (704.5d), and the two
/// dies triggers then order.
fn ceased_token_board(sess: &mut CanonSession<'_, DiesBook>) -> (u16, u16) {
    let owner = 2u8;
    let token = create_token(sess, CARD_DYER, owner, 300);
    let plain = create_permanent(sess, CARD_DYER, owner, 301);
    // Two 2/2s survive to be the dies trigger's legal targets.
    create_permanent(sess, CARD_PLAIN, 0, 302);
    create_permanent(sess, CARD_PLAIN, 1, 303);
    sess.refs.sync_created(sess.g);
    let plain_ref = sess.refs.ref_of(sess.g, plain).expect("plain ref");
    let token_ref = sess.refs.ref_of(sess.g, token).expect("token ref");
    assert!(
        token_ref < plain_ref,
        "the token's trigger is placed first, so it is the first to resolve"
    );
    (plain_ref, token_ref)
}

/// `#1568` (CR 704.5d, canon grain rule 10): the ORDER option of a trigger
/// whose token source has been ceased still carries the token's owner seat, and
/// so does the target choice its trigger poses.
#[test]
fn a_ceased_token_source_keeps_its_owner_flag() {
    let book = DiesBook::new();
    with_session(&book, |sess, o| {
        let (_plain_ref, token_ref) = ceased_token_board(sess);
        let dec: Decision = advance_to(sess, o, |_, d| d.kind == DecisionKind::TriggerOrder);
        let o = sess.handle_trigger_order(dec).expect("trigger order");
        let orders = posed(&sess.out.trace, kind::ORDER);
        let first = orders.first().expect("an ORDER decision is posed");
        let opts = opts_of(&sess.out.trace, first.k);
        let tok_opt = opts
            .iter()
            .copied()
            .find(|&c| unpack(c).act == act::ORDER && unpack(c).a == token_ref)
            .expect("the ceased token's trigger is an ORDER option");
        assert_eq!(
            flag_owner(unpack(tok_opt).flags),
            Some(2),
            "ORDER option for the ceased token must name its owner seat 2, opts={opts:016x?}"
        );

        // The token's trigger is the only one left, so it is placed on top
        // (elided) and its target choice comes next: encode it, which poses
        // and records that `CHOOSE` with its purpose.
        let target_dec = advance_to(sess, o, |_, d| {
            d.kind == DecisionKind::Choose && d.topic == gx_core::control::Topic::Target
        });
        sess.handle_choose(target_dec).expect("target choice");
        let targets = posed(&sess.out.trace, kind::CHOOSE);
        let last = targets.last().expect("a target choice is posed");
        assert_eq!(
            last.purpose,
            pack(act::ORDER, token_ref, 0, 0, owner_flag(Some(2))),
            "the token trigger's target purpose must carry owner seat 2, decision {last:?}"
        );
        assert!(
            !sess.stopped,
            "the driver must not stop: {}",
            sess.out.trace
        );
    });
}

/// `Part of #3180` (CR 726.2, 727.2, 113.8): an inherent trigger of a
/// designation (the monarch's, the initiative's) has no source object, and it
/// orders beside the permanents' triggers. Its ORDER option names `REF_NONE`
/// as its source with no owner flag (the other engine's option for it has no
/// object), and two of them number their occurrences from 0, so the walk is
/// not an unencodable stop.
#[test]
fn a_sourceless_trigger_orders_as_ref_none() {
    use gx_oracle::canon::REF_NONE;
    let book = DiesBook::new();
    with_session(&book, |sess, o| {
        ceased_token_board(sess);
        let dec: Decision = advance_to(sess, o, |_, d| d.kind == DecisionKind::TriggerOrder);
        {
            let r = EmitStore::regions(sess.g);
            for p in r.pending.iter_mut().filter(|p| p.source != 0) {
                p.source = 0;
            }
        }
        // The rows were rewritten by hand, so the engine refuses the answer
        // the walk then applies; the posed ORDER decision is what this checks.
        let _ = sess.handle_trigger_order(dec);
        assert!(!sess.stopped, "no stop: {}", sess.out.trace);
        let orders = posed(&sess.out.trace, kind::ORDER);
        let first = orders.first().expect("an ORDER decision is posed");
        let mut opts: Vec<_> = opts_of(&sess.out.trace, first.k)
            .into_iter()
            .map(unpack)
            .collect();
        opts.sort_by_key(|u| u.x);
        let got: Vec<_> = opts
            .iter()
            .map(|u| (u.a, u.x, flag_owner(u.flags)))
            .collect();
        assert_eq!(
            got,
            [(REF_NONE, 0, None), (REF_NONE, 1, None)],
            "two sourceless triggers: {opts:?}"
        );
    });
}

/// `#3720` (CR 111.1, 113): an ability waiting on the stack has a slot but no
/// ref in the contract, so it must not use up a created ref. The first token
/// made after it is the first created object, `0x4000`.
#[test]
fn a_stack_ability_takes_no_created_ref() {
    let book = DiesBook::new();
    with_session(&book, |sess, _o| {
        // An ability object: a slot with no card, not a token or a copy.
        let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
        let b = cx.batch().expect("batch");
        let to = pack_dest(zone::stack(usize::from(SEATS)), Pos::Bottom);
        let ev = Event::zone_move(b, 299, to, Cause::Create).with_b(2 << 24);
        let ab = cx.emit_with(&ev, &[]).expect("ability slot").slot;
        {
            let sl = &EmitStore::regions(sess.g).slots[usize::from(ab)];
            assert_eq!(sl.card, 0, "an ability has no card");
            assert_eq!(sl.status & (status::TOKEN | status::COPY), 0);
        }
        let token = create_token(sess, CARD_DYER, 2, 300);
        sess.refs.sync_created(sess.g);
        assert_eq!(sess.refs.ref_of(sess.g, ab), None, "an ability has no ref");
        assert_eq!(
            sess.refs.ref_of(sess.g, token),
            Some(0x4000),
            "the first token is the first created object"
        );
    });
}

/// `#6675` (CR 114.1, 114.2): an emblem's trigger names no object either, but the emblem has an
/// owner, and its option says so.
#[test]
fn an_emblems_trigger_orders_as_ref_none_with_its_owner() {
    use gx_oracle::canon::REF_NONE;
    let book = DiesBook::new();
    with_session(&book, |sess, o| {
        ceased_token_board(sess);
        let dec: Decision = advance_to(sess, o, |_, d| d.kind == DecisionKind::TriggerOrder);
        let emblem = {
            let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
            let b = cx.batch().expect("batch");
            let to = pack_dest(zone::command(usize::from(SEATS)), Pos::Bottom);
            let ev =
                Event::zone_move(b, 310, to, Cause::Create).with_b(u32::from(CARD_PLAIN) | 2 << 24);
            cx.emit_with(&ev, &[]).expect("create emblem")
        };
        {
            let r = EmitStore::regions(sess.g);
            for p in r.pending.iter_mut().filter(|p| p.source != 0) {
                p.source = emblem.to_u32();
            }
        }
        // As above, the engine refuses the answer to rows written by hand.
        let _ = sess.handle_trigger_order(dec);
        assert!(!sess.stopped, "no stop: {}", sess.out.trace);
        let orders = posed(&sess.out.trace, kind::ORDER);
        let first = orders.first().expect("an ORDER decision is posed");
        let mut got: Vec<_> = opts_of(&sess.out.trace, first.k)
            .into_iter()
            .map(unpack)
            .map(|u| (u.a, u.x, flag_owner(u.flags)))
            .collect();
        got.sort_unstable();
        assert_eq!(got, [(REF_NONE, 0, Some(2)), (REF_NONE, 1, Some(2))]);
    });
}

/// `#6675` (CR 111.7): a token that left before any decision has a ref only when a trigger names it,
/// and those named together are numbered in the order they were made.
#[test]
fn a_token_that_is_gone_is_numbered_only_when_it_is_named() {
    use crate::canon_created::Births;
    let book = DiesBook::new();
    with_session(&book, |sess, _| {
        let gone = |slot| ObjRef {
            slot,
            incarnation: 6,
        };
        let mut births = Births::default();
        let to = pack_dest(zone::battlefield(usize::from(SEATS)), Pos::Top);
        let left = pack_dest(zone::graveyard(1), Pos::Top);
        for (slot, at) in [(330, 0), (331, 1), (332, 2)] {
            let made = Event::zone_move(4, u32::from(slot), to, Cause::Create).with_b(1 << 24);
            births.zone_move(&made, at);
            let dies = Event::zone_move(5, gone(slot).to_u32(), left, Cause::Sba);
            births.zone_move(&dies, at + 3);
        }
        sess.refs.note_made(births.drain());
        sess.refs.sync_created(sess.g);
        let next = |sess: &mut CanonSession<'_, DiesBook>, slot| {
            sess.refs.ref_and_owner_of_objref(sess.g, gone(slot))
        };
        assert_eq!(next(sess, 331), None);
        sess.refs.name_gone(sess.g, &[gone(332), gone(330)]);
        let (first, owner) = next(sess, 330).expect("named");
        assert_eq!(owner, Some(1));
        assert_eq!(next(sess, 332), Some((first + 1, Some(1))));
        assert_eq!(next(sess, 331), None);
    });
}
