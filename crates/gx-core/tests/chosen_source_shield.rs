//! Single-event (`ONCE`) chosen-source damage prevention shields
//! (CR 120.7, 400.7, 514.2, 608.2d, 609.7a, 615.1, 615.6, 615.7, 615.8).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::leave::{Ends, shield_ends};
use gx_core::control::{Ctx, Decision, DecisionKind as DK, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::legal::{class, code, operand::OBJECT_BASE};
use gx_core::replace::result;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Colour, Filter, PlayerRef, PlayerSet};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{SHIELD_ONCE_SOURCE, SHIELD_ONCE_SOURCE_ANY, assemble};
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K, emit, emit::shield_flag, push_ability};
use gx_state::journal::NoJournal as J;
use gx_state::rng::{Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
const FILL: u16 = 1;
const WARD: u16 = 2;
const RED_BEAR: u16 = 3;
const BLUE_BEAR: u16 = 4;
const RED_DART: u16 = 5;
const RT_WARD: u16 = 19;

#[derive(Default)]
struct Cards(Vec<Op>, Vec<u32>, u8);

impl Cards {
    fn ward(sources: Filter, to: Option<Recipient>) -> Self {
        let ab = Ability::Spell(Body {
            effects: vec![Effect::PreventNextFromChosenSource { sources, to }],
            ..Default::default()
        });
        let card = Card {
            types: vec![CardType::Instant],
            cost: Some(ManaCost::default()),
            abilities: vec![ab],
            ..Card::default()
        };
        let r = layout::compile(&card, &Subtypes::default()).unwrap();
        Self(r.ops, r.words, r.regs)
    }
    fn row(&self) -> Spell<'_> {
        Spell {
            timing: Timing::Instant,
            ops: &self.0,
            consts: &self.1,
            regs: self.2,
            routine: RT_WARD,
            ..Spell::EMPTY
        }
    }
}

impl Program for Cards {
    fn face(&self, c: u16, _: u8) -> Face {
        let (t, col) = match c {
            WARD => (types::INSTANT, 0),
            RED_BEAR => (types::CREATURE, 1 << 3),
            BLUE_BEAR => (types::CREATURE, 1 << 1),
            RED_DART => (types::INSTANT, 1 << 3),
            _ => (types::CREATURE, 0),
        };
        Face {
            types: t,
            colours: col,
            power: 2,
            toughness: 2,
            name: u32::from(c),
            ..Default::default()
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        (c == WARD && !self.0.is_empty()).then(|| self.row())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == RT_WARD && !self.0.is_empty()).then(|| self.row())
    }
}

struct Fix {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    prog: Cards,
}

impl Fix {
    fn new(prog: Cards) -> Self {
        let mut f = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            prog,
        };
        f.g.header.seat_fields[0] = 2;
        (f.g.seats[0].life, f.g.seats[1].life) = (20, 20);
        f
    }
    fn spawn(&mut self, card: u16, dst: u32, own: u8) -> ObjRef {
        let s = self.g.header.slot_high;
        let ev = Event::zone_move(0, u32::from(s), dst, Cause::Create)
            .with_b(u32::from(card) | (u32::from(own) << 24));
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap()
    }
    /// An activated ability of `src` on the stack.
    fn ability(&mut self, src: ObjRef) -> ObjRef {
        let slot = self.g.header.slot_high;
        let ev = Event::new(K::PushAbility, 1)
            .with_seat(1)
            .with_a(u32::from(slot))
            .with_b(src.to_u32())
            .with_c(1)
            .with_flags(push_ability::ACTIVATED_FLAG);
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.obj(slot).unwrap()
    }
    /// `o` is destroyed.
    fn leave(&mut self, o: ObjRef) {
        let to = pack_dest(zone::graveyard(1), Pos::Top);
        let mv = Event::zone_move(0, o.to_u32(), to, Cause::Destroy);
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        act::act::<J, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, &[mv], &[], &[])
            .unwrap();
    }
    fn run(&mut self, ctl: u8, r0: u32, r1: u32, asm: &str) {
        let (mut ops, mut st, mut pl) = ([Op::ZERO; 16], [Event::ZERO; 16], [0u16; 64]);
        let n = assemble(asm, &mut ops).unwrap();
        let rt = Routine {
            ops: &ops[..n],
            consts: &[],
        };
        let d = PullCx::new(&self.prog, &mut *self.x);
        let mut ex = Exec::new(
            Context::seats(ctl, 0),
            Work {
                staged: &mut st,
                payload: &mut pl,
                derive: d,
            },
        );
        (ex.regs.r[0], ex.regs.r[1]) = (r0, r1);
        let mut rng = Rng::new(Xoshiro256::from_seed(1));
        ex.run::<J, (), St, Rng>(&mut self.g, &mut self.d, &mut (), &mut rng, &rt, 100)
            .unwrap();
    }
    fn deal(&mut self, src: ObjRef, dst: u32, amt: u32) -> bool {
        let hit = Event::new(K::DamageDealt, 0)
            .with_a(src.to_u32())
            .with_b(dst)
            .with_c(amt);
        let (g, d, mut pcx) = (
            &mut *self.g,
            &mut *self.d,
            PullCx::new(&self.prog, &mut *self.x),
        );
        let out = act::act::<J, (), St>(g, d, &mut (), &mut pcx, &[hit], &[], &[]).unwrap();
        matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0)
    }
    fn drive(&mut self, act: Option<(u32, u16)>) -> Outcome {
        let (g, d, mut src) = (&mut *self.g, &mut *self.d, StoreRng);
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        match act {
            None => step::<J, (), St, StoreRng>(g, d, &mut (), &mut env),
            Some((tag, i)) => apply::<J, (), St, StoreRng>(g, d, &mut (), &mut env, tag, i),
        }
        .unwrap()
    }
    fn pick(&mut self, dec: &Decision, want: u32) -> Outcome {
        let i = self.x.legal[..dec.count as usize]
            .iter()
            .position(|&c| c == want)
            .unwrap() as u16;
        self.drive(Some((dec.tag, i)))
    }
    fn end_count(&mut self, ends: Ends, apply_ev: bool) -> usize {
        let (mut last, mut n) = (Event::ZERO, 0usize);
        shield_ends(&*self.g, ends, |ev| {
            last = ev;
            n += 1;
            Ok(())
        })
        .unwrap();
        if apply_ev && n > 0 {
            emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &last, &[]).unwrap();
        }
        n
    }
    fn cast_ward(&mut self, ward: ObjRef) -> Outcome {
        let (g, d, mut src, mut log) = (&mut *self.g, &mut *self.d, StoreRng, ());
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(g, d, &mut log, &mut env);
        gx_core::control::priority::after_injected(&mut cx).unwrap();
        let Outcome::Decision(dec) = self.drive(None) else {
            panic!("priority")
        };
        let op = gx_core::control::cast::operand(ward.slot, 0, 0);
        self.pick(&dec, code(class::CAST, op))
    }
}

/// CR 400.7, 514.2, 608.2b, 615.1, 615.6–615.8, 800.4a: `ONCE` chosen-source
/// shields for seat, object, and any recipients prevent once, skip stale refs,
/// spare seat 0's departure on any-recipient rows, and expire at cleanup.
#[test]
fn once_chosen_source_shields_consume_once_and_expire_at_cleanup() {
    let mut f = Fix::new(Cards::default());
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let (a, b, host) = (
        f.spawn(RED_BEAR, bf, 0),
        f.spawn(BLUE_BEAR, bf, 0),
        f.spawn(FILL, bf, 0),
    );
    let fixed = format!("SHIELD r0, r1, #{SHIELD_ONCE_SOURCE}\nRET");
    let any = format!("SHIELD #0, r1, #{SHIELD_ONCE_SOURCE_ANY}\nRET");
    let armed = gx_alloc::check::arm();

    // Seat recipient: spares unchosen source & other seat, prevents once, then frees.
    f.run(1, 1, a.to_u32(), &fixed);
    let sh = f.g.shields[0];
    assert_eq!(f.g.shields_free[0] & 1, 0);
    assert_eq!(
        (sh.recipient, sh.source, sh.remaining, sh.flags),
        (1, a.to_u32(), 0xFFFF, shield_flag::ONCE)
    );
    assert!(!f.deal(b, 1, 3) && !f.deal(a, 0, 2));
    assert_eq!((f.g.seats[0].life, f.g.seats[1].life), (18, 17));
    assert_eq!(f.g.shields_free[0] & 1, 0);
    assert!(f.deal(a, 1, 4) && f.g.shields_free[0] & 1 != 0);
    assert!(!f.deal(a, 1, 4) && f.g.seats[1].life == 13);

    // Object recipient: prevents once, then marks damage; stale refs skip.
    let h = host.to_u32();
    f.run(0, h, a.to_u32(), &fixed);
    assert!(!f.deal(b, h, 1) && f.deal(a, h, 2) && f.g.shields_free[0] & 1 != 0);
    assert!(!f.deal(a, h, 2) && f.g.slots[host.slot as usize].damage == 3);
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    let mv = Event::zone_move(0, h, gy, Cause::Destroy);
    emit::<J, (), St>(&mut f.g, &mut f.d, &mut (), &mv, &[]).unwrap();
    f.run(0, h, a.to_u32(), &fixed);
    f.run(0, 1, h, &fixed);
    assert_ne!(f.g.shields_free[0] & 1, 0);

    // Any-recipient: spares seat 0 departure, prevents once, unused expires at cleanup.
    f.run(1, 0, a.to_u32(), &any);
    assert_eq!(f.end_count(Ends::Leavers(1 << 0), false), 0);
    assert!(f.deal(a, 1, 5) && !f.deal(a, 0, 3) && f.g.seats[0].life == 15);
    f.run(1, 0, a.to_u32(), &any);
    assert_eq!(f.end_count(Ends::Cleanup, true), 1);
    assert!(f.g.shields_free[0] & 1 != 0 && !f.deal(a, 1, 3) && f.g.seats[1].life == 10);
    assert_eq!(armed.disarm(), 0);
}

/// CR 120.7, 608.2d, 609.7a, 615.6, 615.8: compiled
/// `Effect::PreventNextFromChosenSource` offers matching sources across
/// battlefield, stack, and command zone, stages a `ONCE` shield on pick, and
/// skips cleanly when no candidate matches.
#[test]
fn compiled_prevent_next_from_chosen_source_offers_all_source_zones() {
    let you = Some(Recipient::Players(PlayerSet::One(PlayerRef::You)));
    let mut f = Fix::new(Cards::ward(Filter::Colour(Colour::R), you));
    f.g.set_rng(&Xoshiro256::from_seed(7));
    let setup = Setup {
        decks: &[&[FILL; 16], &[FILL; 16]],
        life: 20,
        format: 0,
    };
    {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &f.prog, &mut *f.x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *f.g, &mut *f.d, &mut log, &mut env);
        game::start(&mut cx, &setup).unwrap();
    }
    let m1 = gx_core::control::step::id::MAIN1;
    let mut out = f.drive(None);
    while let Outcome::Decision(dec) = out {
        let ready = dec.kind == DK::Priority && dec.seat == 0 && f.g.turn_plan.active == 0;
        if ready && f.g.turn_plan.cursor == m1 {
            break;
        }
        let act = if dec.kind == DK::Priority {
            code(class::PASS, 0)
        } else {
            f.x.legal[0]
        };
        out = f.pick(&dec, act);
    }

    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let stack = pack_dest(zone::stack(n4::N), Pos::Top);
    let cmd = pack_dest(zone::command(n4::N), Pos::Top);
    let hand = pack_dest(zone::hand(0), Pos::Top);
    let gy = pack_dest(zone::graveyard(1), Pos::Top);
    let red_bf = f.spawn(RED_BEAR, bf, 1);
    let blue_bf = f.spawn(BLUE_BEAR, bf, 1);
    let phased = f.spawn(RED_BEAR, bf, 1);
    f.g.slots[phased.slot as usize].status |= status::PHASED_OUT;
    let red_stack = f.spawn(RED_DART, stack, 1);
    let red_ab = f.spawn(RED_BEAR, stack, 1);
    f.g.slots[red_ab.slot as usize].stack_source = red_bf.to_u32();
    let red_cmd = f.spawn(RED_BEAR, cmd, 1);
    let red_hand = f.spawn(RED_BEAR, hand, 0);
    let red_gy = f.spawn(RED_BEAR, gy, 1);
    // CR 609.7a, 111.7, 608.2h: a token that is gone is one source, however many abilities
    // on the stack name it, and is asked for the colour it had.
    let [gone_red, gone_blue] = [RED_BEAR, BLUE_BEAR].map(|c| {
        let token = f.spawn(c, bf, 1);
        f.g.slots[token.slot as usize].status |= status::TOKEN;
        let of_it = [(); 2].map(|()| f.ability(token));
        f.leave(token);
        of_it
    });
    let under = f.g.zones[usize::from(zone::stack(n4::N))].len;
    let ward = f.spawn(WARD, hand, 0);

    let mut out = f.cast_ward(ward);
    let choose = loop {
        match out {
            Outcome::Decision(d) if d.kind == DK::Priority => {
                out = f.pick(&d, code(class::PASS, 0))
            }
            Outcome::Decision(d) if d.kind == DK::Choose && d.seat == 0 => break d,
            other => panic!("unexpected: {other:?}"),
        }
    };
    let offered = &f.x.legal[..choose.count as usize];
    let ch = |o: ObjRef| code(class::CHOOSE, OBJECT_BASE + u32::from(o.slot));
    assert!(
        [red_bf, red_stack, red_cmd]
            .iter()
            .all(|&o| offered.contains(&ch(o)))
    );
    assert!(
        [blue_bf, phased, red_ab, red_hand, red_gy]
            .iter()
            .all(|&o| !offered.contains(&ch(o)))
    );
    let count = |of: [ObjRef; 2]| of.iter().filter(|&&o| offered.contains(&ch(o))).count();
    assert_eq!([count(gone_red), count(gone_blue)], [1, 0]);

    assert!(matches!(
        f.pick(&choose, ch(red_stack)),
        Outcome::Decision(Decision {
            kind: DK::Priority,
            ..
        })
    ));
    let sh = f.g.shields[0];
    assert_eq!(
        (f.g.shields_free[0] & 1, sh.recipient, sh.source, sh.flags),
        (0, 0, red_stack.to_u32(), shield_flag::ONCE)
    );

    let life0 = f.g.seats[0].life;
    assert!(f.deal(red_stack, 0, 3) && f.g.shields_free[0] & 1 != 0);
    assert!(!f.deal(red_stack, 0, 3) && f.g.seats[0].life == life0 - 3);

    // Zero matching candidates resolves cleanly without posing a choice.
    f.prog = Cards::ward(Filter::Type(CardType::Artifact), None);
    let ward2 = f.spawn(WARD, hand, 0);
    let mut out2 = f.cast_ward(ward2);
    while let Outcome::Decision(dec) = out2 {
        assert_eq!(dec.kind, DK::Priority);
        if f.g.zones[usize::from(zone::stack(n4::N))].len == under {
            break;
        }
        out2 = f.pick(&dec, code(class::PASS, 0));
    }
    assert_ne!(f.g.shields_free[0] & 1, 0);
}

/// CR 400.7b, 609.7a, 615.8: a chosen-source `ONCE` shield naming a permanent
/// spell on the stack (in `source` or `recipient`) carries to the resolved
/// permanent on the battlefield, invalidates cached `repl_index`, prevents the
/// first damage event, and consumes itself so the second lands.
#[test]
fn once_chosen_source_shield_carries_across_permanent_spell_resolution() {
    let mut f = Fix::new(Cards::default());
    let stack = pack_dest(zone::stack(n4::N), Pos::Top);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let spell = f.spawn(RED_BEAR, stack, 0);
    let other = f.spawn(BLUE_BEAR, bf, 0);
    let fixed = format!("SHIELD r0, r1, #{SHIELD_ONCE_SOURCE}\nRET");

    // Shield 0: chosen source is the permanent spell on the stack, recipient is seat 1.
    f.run(1, 1, spell.to_u32(), &fixed);
    // Shield 1: recipient is the permanent spell on the stack, chosen source is `other`.
    f.run(0, spell.to_u32(), other.to_u32(), &fixed);
    // Prime `repl_index` before resolution so stale-view invalidation is exercised.
    gx_view::repl_index::pull(&*f.g, &mut *f.d, &f.prog, &mut *f.x).unwrap();

    let armed = gx_alloc::check::arm();
    let mv = Event::zone_move(1, spell.to_u32(), bf, Cause::Resolve);
    let perm = emit::<J, (), St>(&mut f.g, &mut f.d, &mut (), &mv, &[]).unwrap();
    assert_ne!(perm, spell);

    assert!(f.deal(perm, 1, 3), "first hit from resolved permanent is prevented");
    assert_ne!(f.g.shields_free[0] & 1, 0, "ONCE shield consumed");
    assert_eq!(f.g.seats[1].life, 20);
    assert!(!f.deal(perm, 1, 3), "second hit lands after ONCE shield spent");
    assert_eq!(f.g.seats[1].life, 17);

    assert!(
        f.deal(other, perm.to_u32(), 2),
        "carried recipient shield prevents damage to resolved permanent"
    );
    assert_ne!(f.g.shields_free[0] & 2, 0, "recipient ONCE shield consumed");
    assert_eq!(f.g.slots[perm.slot as usize].damage, 0);
    assert!(!f.deal(other, perm.to_u32(), 2), "second hit marks damage");
    assert_eq!(f.g.slots[perm.slot as usize].damage, 2);
    assert_eq!(armed.disarm(), 0);
}
