//! Protection's prevention and a prevention shield on one creature (CR 702.16e,
//! 615.1, 615.7, 616.1): both prevent the same damage, so the affected
//! object's controller orders them, and the shield is used up only when it is
//! applied. Invented cards only.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::replace::{self, Chosen, DECLINE, Phase1, Rows, result};
use gx_state::event::{EmitDerived, Event, EventKind as K, emit, facet};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::{PROTECTION_EVERYTHING, kw};
use gx_view::derive::PullCx;
use gx_view::repl_index;

type St = n4::Store;
type Dv = n4::Derived;

/// Protected from everything (CR 702.16j).
const WARDED: u16 = 1;
const SOURCE: u16 = 2;
/// Static redirect of damage to this creature onto its controller (CR 614.9).
const WARDED_REDIRECT_YOU: u16 = 3;
/// Static redirect of damage to a creature onto this non-creature artifact (CR 614.9).
const DEAD_REDIRECT_ARTIFACT: u16 = 4;

const REDIRECT_YOU_DEFS: [repl_index::ReplDef; 1] = [repl_index::ReplDef {
    kind: K::DamageDealt,
    zq: 0,
    qualifier: repl_index::qual::ANY,
    class: repl_index::class::OTHER,
    flags: 0,
    routine: repl_index::permanent::damage_to(repl_index::permanent::DAMAGE_TO_CONTROLLER),
    affected: repl_index::filter::SELF,
    source: repl_index::filter::ANY,
}];

const DEAD_REDIRECT_DEFS: [repl_index::ReplDef; 1] = [repl_index::ReplDef {
    kind: K::DamageDealt,
    zq: 0,
    qualifier: repl_index::qual::ANY,
    class: repl_index::class::OTHER,
    flags: 0,
    routine: repl_index::permanent::damage_to(repl_index::permanent::DAMAGE_TO_SOURCE),
    affected: repl_index::filter::CREATURE_YOU,
    source: repl_index::filter::ANY,
}];

const PLUS_ONE_CARD: u16 = 5;
const PLUS_ONE_DEFS: [repl_index::ReplDef; 1] = [repl_index::ReplDef {
    kind: K::DamageDealt,
    zq: 0,
    qualifier: repl_index::qual::ANY,
    class: repl_index::class::OTHER,
    flags: 0,
    routine: repl_index::routine::code(repl_index::routine::ADD, 1),
    affected: repl_index::filter::ANY,
    source: repl_index::filter::ANY,
}];

const DOUBLER_CARD: u16 = 6;
const DOUBLER_DEFS: [repl_index::ReplDef; 1] = [repl_index::ReplDef {
    kind: K::DamageDealt,
    zq: 0,
    qualifier: repl_index::qual::ANY,
    class: repl_index::class::OTHER,
    flags: 0,
    routine: repl_index::routine::code(repl_index::routine::MULTIPLY, 2),
    affected: repl_index::filter::ANY,
    source: repl_index::filter::ANY,
}];

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let warded = matches!(card, WARDED | WARDED_REDIRECT_YOU);
        let creature = card != DEAD_REDIRECT_ARTIFACT;
        Face {
            types: if creature {
                CREATURE
            } else {
                gx_compile::layout::types::ARTIFACT
            },
            keywords: if warded { kw::PROTECTION } else { 0 },
            protection: if warded { PROTECTION_EVERYTHING } else { 0 },
            power: if creature { 2 } else { 0 },
            toughness: if creature { 2 } else { 0 },
            ..Face::default()
        }
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[repl_index::ReplDef] {
        match card {
            WARDED_REDIRECT_YOU => &REDIRECT_YOU_DEFS,
            DEAD_REDIRECT_ARTIFACT => &DEAD_REDIRECT_DEFS,
            PLUS_ONE_CARD => &PLUS_ONE_DEFS,
            DOUBLER_CARD => &DOUBLER_DEFS,
            _ => &[],
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next: u32,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next: 0,
        }
    }

    fn put(&mut self, card: u16, seat: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(u32::from(card));
        let r = emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[usize::from(r.slot)].set_controller(seat);
        r
    }

    /// "Prevent the next `n` damage that would be dealt to `to`."
    fn shield(&mut self, row: usize, to: ObjRef, n: u16) {
        self.g.shields[row] = Shield {
            recipient: to.to_u32(),
            remaining: n,
            ..Shield::ZERO
        };
        self.g.shields_free[row / 32] &= !(1 << (row % 32));
        EmitDerived::regions(&mut *self.d).bump(facet::SHIELDS);
    }

    /// "The next `n` damage that would be dealt to `from` is dealt to `dest` instead."
    fn redirect_shield(&mut self, row: usize, from: ObjRef, dest: ObjRef, n: u16) {
        self.g.shields[row] = Shield {
            recipient: from.to_u32(),
            source: dest.to_u32(),
            remaining: n,
            rider: repl_index::permanent::damage_to(repl_index::permanent::DAMAGE_TO_DEST),
            ..Shield::ZERO
        };
        self.g.shields_free[row / 32] &= !(1 << (row % 32));
        EmitDerived::regions(&mut *self.d).bump(facet::SHIELDS);
    }

    /// Phase 1 over one `DamageDealt`; `answer` gets the entry offered and
    /// returns the pick. Returns the amount left (`None`: gone), the deciders
    /// asked and the staged `ShieldUse` amounts.
    fn deal(
        &mut self,
        src: ObjRef,
        to: ObjRef,
        n: u32,
        answer: impl Fn(u16) -> u16,
    ) -> (Option<u32>, Vec<u8>, Vec<u32>) {
        let mut ev_buf = [Event::ZERO; replace::MAX_ROWS];
        let mut app = [repl_index::EMPTY; replace::MAX_ROWS];
        let mut rows = Rows::over(gx_view::derive::ReplBuf {
            ev: &mut ev_buf,
            applied: &mut app,
        });
        let ev = Event::new(K::DamageDealt, 0)
            .with_a(src.to_u32())
            .with_b(to.to_u32())
            .with_c(n);
        rows.push(ev).expect("push");
        let (mut asked, mut chosen) = (Vec::new(), None);
        for _ in 0..8 {
            let mut pcx = PullCx::new(&Book, &mut *self.x);
            match replace::phase1(&mut *self.g, &mut *self.d, &mut pcx, &mut rows, 0, chosen)
                .expect("phase1")
            {
                Phase1::Done => break,
                Phase1::Ahead { .. } => panic!("no token is created here"),
                Phase1::Choose { cand, decider, .. } => {
                    asked.push(decider);
                    let i = repl_index::first(&cand).expect("a candidate");
                    chosen = Some(Chosen {
                        entry: answer(u16::try_from(i).unwrap()),
                        amount: 0,
                    });
                }
            }
        }
        let left = rows
            .rows()
            .iter()
            .find(|e| e.event_kind() == Some(K::DamageDealt))
            .map(|e| e.c());
        let used = rows
            .rows()
            .iter()
            .filter(|e| e.event_kind() == Some(K::ShieldUse))
            .map(|e| e.b)
            .collect();
        assert!(rows.result & result::PREVENTED != 0 || left.is_some());
        (left, asked, used)
    }
}

/// CR 702.16e, 615.1, 616.1: protection and a "prevent the next 1" shield both
/// prevent the damage from a source, so the creature's controller (seat 2) is
/// asked; applying the shield uses it up.
#[test]
fn the_controller_orders_protection_and_a_shield() {
    let mut w = World::new();
    let src = w.put(SOURCE, 0);
    let warded = w.put(WARDED, 2);
    w.shield(0, warded, 1);
    let (left, asked, used) = w.deal(src, warded, 3, |i| i);
    assert_eq!(asked, vec![2], "the order is asked of the controller");
    assert_eq!(left, None, "protection takes the rest");
    assert_eq!(used, vec![1], "the shield applied, so it is used up");
}

/// CR 615.7: a shield applied after protection prevented all of it is not used;
/// declining it leaves it whole.
#[test]
fn protection_first_leaves_the_shield_unused() {
    let mut w = World::new();
    let src = w.put(SOURCE, 0);
    let warded = w.put(WARDED, 2);
    w.shield(0, warded, 1);
    let (left, asked, used) = w.deal(src, warded, 3, |i| i | DECLINE);
    assert_eq!(asked, vec![2]);
    assert_eq!(left, None);
    assert!(used.is_empty(), "protection applied first: no shield use");
    assert_eq!(w.g.shields[0].remaining, 1);
}

/// With no shield nothing is asked: protection prevents on its own.
#[test]
fn protection_alone_asks_nothing() {
    let mut w = World::new();
    let src = w.put(SOURCE, 0);
    let warded = w.put(WARDED, 2);
    let (left, asked, used) = w.deal(src, warded, 3, |i| i);
    assert_eq!((left, asked.len(), used.len()), (None, 0, 0));
}

/// CR 616.1, 702.16e, 614.9: a static damage redirect on a protected creature
/// competes with protection; choosing the redirect deals the damage to the
/// controller instead of preventing it.
#[test]
fn static_redirect_orders_against_protection() {
    let mut w = World::new();
    let src = w.put(SOURCE, 0);
    let warded = w.put(WARDED_REDIRECT_YOU, 2);
    let (left, asked, _) = w.deal(src, warded, 3, |i| i);
    assert_eq!(asked, vec![2], "controller must order redirect vs protection");
    assert_eq!(left, Some(3), "redirected damage to controller is not prevented");
}

/// CR 614.9: a static redirect whose destination cannot take damage (e.g. a
/// non-creature artifact) does not apply and must not be offered in probe.
#[test]
fn dead_static_redirect_does_not_offer_against_protection() {
    let mut w = World::new();
    let src = w.put(SOURCE, 0);
    let target = w.put(SOURCE, 2);
    let _art = w.put(DEAD_REDIRECT_ARTIFACT, 2);
    let _plus = w.put(PLUS_ONE_CARD, 0);
    let (left, asked, _) = w.deal(src, target, 3, |i| i);
    assert!(
        asked.is_empty(),
        "dead static redirect must not pose a choice beside +1: {asked:?}"
    );
    assert_eq!(left, Some(4), "+1 alone applies");
    let warded = w.put(WARDED, 2);
    let (left, asked, _) = w.deal(src, warded, 3, |i| i);
    assert!(asked.is_empty(), "dead redirect must not pose a choice: {asked:?}");
    assert_eq!(left, None, "protection prevents the damage");
}

/// Control case (CR 616.1, 702.16e): a protected creature beside only a damage
/// doubler (no redirect, shield, or rider) asks no replacement choice.
#[test]
fn doubler_alone_beside_protection_asks_nothing() {
    let mut w = World::new();
    let src = w.put(SOURCE, 0);
    let warded = w.put(WARDED, 2);
    let _dbl = w.put(DOUBLER_CARD, 1);
    let (left, asked, used) = w.deal(src, warded, 2, |i| i);
    assert_eq!((left, asked.len(), used.len()), (None, 0, 0));
}

/// CR 616.1, 614.5, 702.16e: a protected creature with a 1-damage redirect
/// shield and a damage doubler offers both effects. Doubler first (2 -> 4),
/// then redirect 1 to `ally` (already doubled -> 1), then protection prevents
/// 3, leaves `ally` with 1 damage; redirect first leaves `ally` with 2;
/// declining the redirect lets protection prevent all of it.
#[test]
fn doubler_and_redirect_shield_order_beside_protection() {
    let run = |picks: &[u16]| -> (Vec<Vec<u16>>, u32, u32) {
        let mut w = World::new();
        let src = w.put(SOURCE, 0);
        let warded = w.put(WARDED, 2);
        let ally = w.put(SOURCE, 2);
        let _dbl = w.put(DOUBLER_CARD, 1);
        w.redirect_shield(0, warded, ally, 1);

        let mut ev_buf = [Event::ZERO; replace::MAX_ROWS];
        let mut app = [repl_index::EMPTY; replace::MAX_ROWS];
        let mut rows = Rows::over(gx_view::derive::ReplBuf {
            ev: &mut ev_buf,
            applied: &mut app,
        });
        let ev = Event::new(K::DamageDealt, 0)
            .with_a(src.to_u32())
            .with_b(warded.to_u32())
            .with_c(2);
        rows.push(ev).expect("push");

        let mut offered = Vec::new();
        let mut chosen = None;
        let mut step = 0usize;
        for _ in 0..8 {
            let mut pcx = PullCx::new(&Book, &mut *w.x);
            match replace::phase1(&mut *w.g, &mut *w.d, &mut pcx, &mut rows, 0, chosen)
                .expect("phase1")
            {
                Phase1::Done => break,
                Phase1::Ahead { .. } => panic!("no token"),
                Phase1::Choose { cand, .. } => {
                    let mut m = cand;
                    let mut items = Vec::new();
                    while let Some(i) = repl_index::first(&m) {
                        repl_index::remove(&mut m, i);
                        items.push(u16::try_from(i).unwrap());
                    }
                    offered.push(items);
                    chosen = Some(Chosen {
                        entry: picks[step],
                        amount: 0,
                    });
                    step += 1;
                }
            }
        }
        let dealt = |to: ObjRef| -> u32 {
            rows.rows()
                .iter()
                .filter(|e| e.event_kind() == Some(K::DamageDealt) && e.b == to.to_u32())
                .map(|e| e.c())
                .sum()
        };
        (offered, dealt(warded), dealt(ally))
    };

    // Doubler (0) first, then redirect shield (1): ally takes 1 (already doubled).
    let (offered, to_warded, to_ally) = run(&[0, 1]);
    assert_eq!(offered, vec![vec![0, 1], vec![1]]);
    assert_eq!((to_warded, to_ally), (0, 1));

    // Redirect shield (1) first: ally takes 2 (doubled after redirect); no choice for warded's rest.
    let (offered, to_warded, to_ally) = run(&[1]);
    assert_eq!(offered, vec![vec![0, 1]]);
    assert_eq!((to_warded, to_ally), (0, 2));

    // Decline redirect shield (protection first): ally takes 0, warded takes 0.
    let (offered, to_warded, to_ally) = run(&[1 | DECLINE]);
    assert_eq!(offered, vec![vec![0, 1]]);
    assert_eq!((to_warded, to_ally), (0, 0));

    // Mandatory doubler (0) cannot be declined beside protection.
    let mut w = World::new();
    let src = w.put(SOURCE, 0);
    let warded = w.put(WARDED, 2);
    let ally = w.put(SOURCE, 2);
    let _dbl = w.put(DOUBLER_CARD, 1);
    w.redirect_shield(0, warded, ally, 1);
    let mut ev_buf = [Event::ZERO; replace::MAX_ROWS];
    let mut app = [repl_index::EMPTY; replace::MAX_ROWS];
    let mut rows = Rows::over(gx_view::derive::ReplBuf {
        ev: &mut ev_buf,
        applied: &mut app,
    });
    rows.push(
        Event::new(K::DamageDealt, 0)
            .with_a(src.to_u32())
            .with_b(warded.to_u32())
            .with_c(2),
    )
    .expect("push");
    let mut pcx = PullCx::new(&Book, &mut *w.x);
    let err = replace::phase1(
        &mut *w.g,
        &mut *w.d,
        &mut pcx,
        &mut rows,
        0,
        Some(Chosen {
            entry: DECLINE,
            amount: 0,
        }),
    )
    .unwrap_err();
    assert_eq!(err, replace::ReplError::NotCandidate(DECLINE));
}
