//! A token that is gone and that something waiting to act names is a choice of a source of damage
//! (CR 609.7a, 111.7), and a saved game keeps what is remembered of it (`gx-core::act::gone_token`):
//! two rows of the links pool. A save without them loads and plays, and offers the token no more
//! than the build that wrote it did. A full pool leaves the token out and loses no other record. An
//! undo and a fork in the middle of the choice keep what each option means.

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind as DK, Env, Outcome, StoreRng, apply, cast, priority, step,
};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::legal::{class, code, operand::OBJECT_BASE};
use gx_core::marks::link::{GONE_CARD, GONE_LOOKS, RIOT};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{SHIELD_ONCE_SOURCE_ANY, assemble};
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal as J;
use gx_state::rng::{Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord as Link;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::PullCx;

type St = n4::Store;
const FILL: u16 = 1;
const WARD: u16 = 2;
const BEAR: u16 = 3;
const RT_WARD: u16 = 19;
/// "The next time a source of your choice would deal damage this turn, prevent that damage."
const TEXT: &str = "LOAD r1, #513; MUL r1, r1, #256; ADD r1, r1, #1; MUL r1, r1, #256; \
    ADD r1, r1, ctx.controller; CHOOSE_OBJS r0, #0, r1; BATCH_OPEN; FOR_EACH_IN r2, s0, #10; \
    SHIELD #0, r2, #130; NEXT #7; BATCH_CLOSE; RET";

/// A program with that card; `picks` is what it says of itself (`Program::has_source_pick`).
struct Cards {
    ops: Vec<Op>,
    any: Vec<u32>,
    picks: bool,
}

impl Cards {
    fn new(picks: bool) -> Self {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(&TEXT.replace(';', "\n"), &mut ops).expect("the text");
        let mut any = vec![0; 16];
        let words = gx_prog::filter::Filter::ANY.encode(&mut any);
        any.truncate(words);
        Self {
            ops: ops[..n].to_vec(),
            any,
            picks,
        }
    }
    fn row(&self) -> Spell<'_> {
        Spell {
            timing: Timing::Instant,
            ops: &self.ops,
            consts: &self.any,
            regs: 0x13,
            routine: RT_WARD,
            ..Spell::EMPTY
        }
    }
}

impl Program for Cards {
    fn face(&self, c: u16, _: u8) -> Face {
        Face {
            types: if c == WARD { 1 << 6 } else { 1 << 3 },
            power: 2,
            toughness: 2,
            name: u32::from(c),
            ..Default::default()
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        (c == WARD).then(|| self.row())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == RT_WARD).then(|| self.row())
    }
    fn has_source_pick(&self) -> bool {
        self.picks
    }
}

struct Table {
    g: Box<St>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    prog: Cards,
    /// The card cast last ([`Table::ask`]), itself a source on the stack.
    ward: ObjRef,
}

impl Table {
    /// Two players in the first main phase.
    fn new(picks: bool) -> Self {
        let mut t = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            prog: Cards::new(picks),
            ward: ObjRef::NONE,
        };
        t.g.header.seat_fields[0] = 2;
        t.g.set_rng(&Xoshiro256::from_seed(7));
        let setup = Setup {
            decks: &[&[FILL; 16], &[FILL; 16]],
            life: 20,
            format: 0,
        };
        t.with(|cx| game::start(cx, &setup).expect("start"));
        let mut out = t.drive(None);
        while let Outcome::Decision(dec) = out {
            let mine = dec.kind == DK::Priority && dec.seat == 0 && t.g.turn_plan.active == 0;
            if mine && t.g.turn_plan.cursor == gx_core::control::step::id::MAIN1 {
                break;
            }
            let pass = dec.kind == DK::Priority;
            let act = if pass {
                code(class::PASS, 0)
            } else {
                t.x.legal[0]
            };
            out = t.pick(&dec, act);
        }
        t
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        ))
    }
    fn drive(&mut self, act: Option<(u32, u16)>) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        let (g, d) = (&mut *self.g, &mut *self.d);
        match act {
            None => step::<J, (), St, StoreRng>(g, d, &mut (), &mut env),
            Some((tag, i)) => apply::<J, (), St, StoreRng>(g, d, &mut (), &mut env, tag, i),
        }
        .expect("a step")
    }
    fn pick(&mut self, dec: &Decision, want: u32) -> Outcome {
        let i = self.offered(dec).iter().position(|&c| c == want);
        self.drive(Some((dec.tag, i.expect("offered") as u16)))
    }
    fn offered(&self, dec: &Decision) -> Vec<u32> {
        self.x.legal[..dec.count as usize].to_vec()
    }
    /// The open decision, with its options listed anew.
    fn posed(&mut self) -> Decision {
        self.with(|cx| {
            let dec = cx.decision().expect("reads").expect("a decision");
            let at = cx.frame(dec.frame).expect("its frame");
            gx_core::legal::fill(cx, at, dec.kind);
            dec
        })
    }
    /// The sources offered besides the card that asks.
    fn sources(&self, dec: &Decision) -> Vec<u32> {
        let mut all = self.offered(dec);
        all.retain(|&c| c != code(class::CHOOSE, OBJECT_BASE + u32::from(self.ward.slot)));
        all
    }
    fn spawn(&mut self, card: u16, dst: u32, own: u8) -> ObjRef {
        let s = u32::from(self.g.header.slot_high);
        let ev = Event::zone_move(0, s, dst, Cause::Create)
            .with_b(u32::from(card) | u32::from(own) << 24);
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("a card")
    }
    /// A token that a waiting shield names.
    fn named_token(&mut self) -> ObjRef {
        let token = self.spawn(BEAR, pack_dest(zone::battlefield(n4::N), Pos::Bottom), 1);
        self.g.slots[usize::from(token.slot)].status |= status::TOKEN;
        let (mut ops, mut st, mut pl) = ([Op::ZERO; 4], [Event::ZERO; 16], [0u16; 64]);
        let n = assemble(
            &format!("SHIELD #0, r1, #{SHIELD_ONCE_SOURCE_ANY}\nRET"),
            &mut ops,
        );
        let rt = Routine {
            ops: &ops[..n.expect("ops")],
            consts: &[],
        };
        let derive = PullCx::new(&self.prog, &mut *self.x);
        let work = Work {
            staged: &mut st,
            payload: &mut pl,
            derive,
        };
        let mut ex = Exec::new(Context::seats(1, 0), work);
        ex.regs.r[1] = token.to_u32();
        let mut rng = Rng::new(Xoshiro256::from_seed(1));
        let (g, d) = (&mut *self.g, &mut *self.d);
        ex.run::<J, (), St, Rng>(g, d, &mut (), &mut rng, &rt, 100)
            .expect("a shield");
        token
    }
    /// `o` dies and, a token, ceases to exist.
    fn die(&mut self, o: ObjRef) {
        for (from, to, cause) in [
            (o.to_u32(), zone::graveyard(1), Cause::Destroy),
            (0, zone::NONE, Cause::Cease),
        ] {
            let from = if from == 0 {
                self.g.obj(o.slot).expect("in the graveyard").to_u32()
            } else {
                from
            };
            let mv = Event::zone_move(0, from, pack_dest(to, Pos::Top), cause);
            let mut pcx = PullCx::new(&self.prog, &mut *self.x);
            act::act::<J, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, &[mv], &[], &[])
                .expect("a move");
            if self.g.slots[usize::from(o.slot)].zone == zone::NONE {
                break;
            }
        }
    }
    /// Player 0 casts the card, and it resolves up to its choice.
    fn ask(&mut self) -> Decision {
        self.ward = self.spawn(WARD, pack_dest(zone::hand(0), Pos::Top), 0);
        self.with(|cx| priority::after_injected(cx).expect("priority"));
        let Outcome::Decision(dec) = self.drive(None) else {
            panic!("no priority")
        };
        let mut out = self.pick(&dec, code(class::CAST, cast::operand(self.ward.slot, 0, 0)));
        loop {
            match out {
                Outcome::Decision(d) if d.kind == DK::Priority => {
                    out = self.pick(&d, code(class::PASS, 0));
                }
                Outcome::Decision(d) if d.kind == DK::Choose => return d,
                other => panic!("unexpected: {other:?}"),
            }
        }
    }
    fn links(&self) -> impl Iterator<Item = (usize, &Link)> {
        let free = |i: usize| self.g.links_free[i / 32] >> (i % 32) & 1 != 0;
        self.g
            .links
            .iter()
            .enumerate()
            .filter(move |&(i, _)| !free(i))
    }
    fn remembered(&self, o: ObjRef) -> usize {
        let of = |l: &Link| l.owner == o.to_u32() && [GONE_CARD, GONE_LOOKS].contains(&l.link);
        self.links().filter(|(_, l)| of(l)).count()
    }
    /// The game saved and loaded into a new process: nothing derived is kept.
    fn reload(&mut self) {
        let mut blob = vec![0; St::MAX_BYTES];
        let n = self.g.encode(&mut blob).expect("saves");
        let mut g = Box::new(St::EMPTY);
        g.decode(&blob[..n]).expect("loads");
        (self.g, self.d, self.x) = (g, Box::new(n4::Derived::ZERO), Box::new(Scratch::ZERO));
    }
}

/// The sources the shields in use name.
fn shields(t: &Table) -> Vec<u32> {
    let free = |i: usize| t.g.shields_free[i / 32] >> (i % 32) & 1 != 0;
    let used = t.g.shields.iter().enumerate().filter(|&(i, _)| !free(i));
    used.map(|(_, s)| s.source).collect()
}

/// CR 609.7a: saved and loaded as the choice is open, and before it, the token is still offered,
/// and the shield made of the pick names it.
#[test]
fn a_save_keeps_a_token_that_is_gone() {
    for reloads in [[false, false], [true, false], [false, true], [true, true]] {
        let mut t = Table::new(true);
        let token = t.named_token();
        t.die(token);
        assert_eq!(t.remembered(token), 2, "{reloads:?}");
        if reloads[0] {
            t.reload();
        }
        let mut dec = t.ask();
        let before = t.sources(&dec);
        if reloads[1] {
            t.reload();
            dec = t.posed();
            assert_eq!(t.sources(&dec), before);
        }
        let [only] = before[..] else {
            panic!("the token alone: {before:?}")
        };
        t.pick(&dec, only);
        assert_eq!(shields(&t), [token.to_u32(); 2], "{reloads:?}");
    }
}

/// CR 609.7a: each of three tokens that are gone is an option of its own, and means the same token in the
/// game that is played on, in one saved and loaded with the choice open, in a copy of it, and once a pick
/// is taken back.
#[test]
fn an_option_means_the_same_token_after_an_undo_a_fork_and_a_save() {
    use gx_state::event::{open_mark, rollback};
    use gx_state::journal::Undo;
    let mut t = Table::new(true);
    let tokens = [(); 3].map(|()| t.named_token());
    tokens.iter().for_each(|&o| t.die(o));
    let dec = t.ask();
    let options = t.sources(&dec);
    assert_eq!(options.len(), 3);
    let posed = t.g.clone();
    let made = |t: &Table| shields(t).last().copied();
    let mut named = vec![];
    for &want in &options {
        // Taken back: the store is the one that asked, bit for bit.
        let dec = t.posed();
        let i = t
            .offered(&dec)
            .iter()
            .position(|&c| c == want)
            .expect("offered") as u16;
        let mark = open_mark::<Undo, (), St>(&mut t.g, &()).expect("a mark");
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &t.prog, &mut *t.x);
            let (g, d) = (&mut *t.g, &mut *t.d);
            apply::<Undo, (), St, StoreRng>(g, d, &mut (), &mut env, dec.tag, i).expect("a step");
        }
        let undone = made(&t).expect("a shield");
        rollback::<Undo, (), St>(&mut t.g, &mut t.d, &mut (), mark, &mut [], &[]).expect("undone");
        assert!(*t.g == *posed, "undo of {want}");
        let again = t.posed();
        assert_eq!(t.sources(&again), options);
        // Forked, and forked by way of a save.
        for reload in [false, true] {
            if reload {
                t.reload();
            }
            let dec = t.posed();
            t.pick(&dec, want);
            assert_eq!(made(&t), Some(undone), "{want}, saved {reload}");
            (t.g, t.d) = (posed.clone(), Box::new(n4::Derived::ZERO));
        }
        named.push(undone);
    }
    named.sort_unstable();
    let mut all = tokens.map(ObjRef::to_u32);
    all.sort_unstable();
    assert_eq!(named, all, "each option is one of the tokens");
}

/// A save written before the two rows were kept: it loads, and the choice is what it was, without
/// the token. Nothing asks for the rows.
#[test]
fn a_save_from_before_plays_as_it_did() {
    let mut t = Table::new(true);
    let bear = t.spawn(BEAR, pack_dest(zone::battlefield(n4::N), Pos::Bottom), 1);
    let token = t.named_token();
    // What the older build did: it moved the token and wrote nothing.
    t.prog.picks = false;
    t.die(token);
    assert_eq!(t.remembered(token), 0);
    t.prog.picks = true;
    t.reload();
    let dec = t.ask();
    let want = code(class::CHOOSE, OBJECT_BASE + u32::from(bear.slot));
    assert_eq!(t.sources(&dec), [want]);
    t.pick(&dec, want);
    assert_eq!(shields(&t), [token.to_u32(), bear.to_u32()]);
}

/// A program in which nobody chooses a source writes nothing, and neither does a token that
/// nothing names.
#[test]
fn nothing_is_kept_where_nothing_asks() {
    let mut t = Table::new(false);
    let token = t.named_token();
    t.die(token);
    assert_eq!(t.links().count(), 0);
    let mut t = Table::new(true);
    let token = t.spawn(BEAR, pack_dest(zone::battlefield(n4::N), Pos::Bottom), 1);
    t.g.slots[usize::from(token.slot)].status |= status::TOKEN;
    t.die(token);
    assert_eq!(t.links().count(), 0);
}

/// The pool is as large as it was. With fewer than two free rows the token is left out and no
/// other record is lost; and a record that finds the pool full takes the rows of a token.
#[test]
fn a_full_pool_loses_the_token_and_no_other_record() {
    let bear = |t: &mut Table| t.spawn(BEAR, pack_dest(zone::battlefield(n4::N), Pos::Bottom), 1);
    let fill = |t: &mut Table, on: ObjRef, left: usize| {
        let mut value = 0;
        while t.links().count() + left < t.g.links.len() {
            let ev = Event::new(K::LinkSet, 0)
                .with_a(on.to_u32())
                .with_b(u32::from(RIOT) | value << 16)
                .with_cause(gx_state::event::emit::LINK_BY_VALUE);
            emit::<J, (), St>(&mut t.g, &mut t.d, &mut (), &ev, &[]).expect("a row");
            value += 1;
        }
    };
    let riot = |t: &Table| t.links().filter(|(_, l)| l.link == RIOT).count();
    for left in [0, 1] {
        let mut t = Table::new(true);
        let (live, token) = (bear(&mut t), t.named_token());
        fill(&mut t, live, left);
        let rows = riot(&t);
        t.die(token);
        assert_eq!((t.remembered(token), riot(&t)), (0, rows));
        let dec = t.ask();
        let want = code(class::CHOOSE, OBJECT_BASE + u32::from(live.slot));
        assert_eq!(t.sources(&dec), [want]);
    }
    let mut t = Table::new(true);
    let (live, token) = (bear(&mut t), t.named_token());
    t.die(token);
    assert_eq!(t.remembered(token), 2);
    fill(&mut t, live, 0);
    let more = Event::new(K::LinkSet, 0)
        .with_a(live.to_u32())
        .with_b(u32::from(RIOT) | 0xFFFF << 16)
        .with_cause(gx_state::event::emit::LINK_BY_VALUE);
    let rows = riot(&t);
    emit::<J, (), St>(&mut t.g, &mut t.d, &mut (), &more, &[]).expect("a row of the token's");
    assert_eq!((t.remembered(token), riot(&t)), (1, rows + 1));
    let dec = t.ask();
    let want = code(class::CHOOSE, OBJECT_BASE + u32::from(live.slot));
    assert_eq!(t.sources(&dec), [want]);
}

/// CR 400.7, 609.7a: a payment names the token it took by a tag, which a later token of the same slot can
/// have too. A token that leaves with no room to be remembered takes that row along, and with room it does not.
#[test]
fn a_token_that_leaves_with_no_room_takes_the_row_of_its_payment_along() {
    use gx_core::marks::link::{PAID_OBJECT, tag};
    let set = |t: &mut Table, on: ObjRef, link: u16, value: u16| {
        let ev = Event::new(K::LinkSet, 0)
            .with_a(on.to_u32())
            .with_b(u32::from(link) | u32::from(value) << 16)
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        emit::<J, (), St>(&mut t.g, &mut t.d, &mut (), &ev, &[]).expect("a row");
    };
    for (left, paid, known) in [(0usize, 1usize, 0usize), (1, 1, 0), (2, 2, 2)] {
        let mut t = Table::new(true);
        let live = t.spawn(BEAR, pack_dest(zone::battlefield(n4::N), Pos::Bottom), 1);
        let token = t.spawn(BEAR, pack_dest(zone::battlefield(n4::N), Pos::Bottom), 1);
        t.g.slots[usize::from(token.slot)].status |= status::TOKEN;
        let spell = t.spawn(BEAR, pack_dest(zone::stack(n4::N), Pos::Top), 0);
        set(&mut t, spell, PAID_OBJECT, tag(token.to_u32()));
        set(&mut t, spell, PAID_OBJECT, tag(live.to_u32()));
        let mut value = 0;
        while t.links().count() + left < t.g.links.len() {
            set(&mut t, live, RIOT, value);
            value += 1;
        }
        t.die(token);
        let rows = |id: u16| t.links().filter(|(_, l)| l.link == id).count();
        assert_eq!(
            (rows(PAID_OBJECT), t.remembered(token)),
            (paid, known),
            "{left} rows free"
        );
        assert_eq!(rows(RIOT), usize::from(value), "no other record gives way");
        let live = t
            .links()
            .any(|(_, l)| l.link == PAID_OBJECT && l.value == tag(live.to_u32()));
        assert!(live, "the row of what is still there stays");
    }
}
