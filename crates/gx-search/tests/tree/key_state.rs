//! (r) Two same-card permanents one seat controls are one edge while the actor
//! sees the same public state on them, and two edges once a counter, a status
//! bit or an attached Aura tells them apart. The digest they differ by is the
//! same in every world of the root (a redeal touches identities in hidden
//! zones, never public state), and `Config::edge_state` off is main's single
//! key.
//!
//! The pair is placed by editing a root's store copy directly: a test's own
//! copy, never a live game. Two battlefield slots one seat controls are made
//! two copies of one card with no public state, and a third permanent plays
//! the Aura.

use gx_core::control::{Decision, DecisionKind, Topic, activate};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, class};
use gx_search::determinise::{Dv, Redeal, St, world_seed};
use gx_search::sim::{Config, MAX_CANDIDATES};
use gx_search::tree::key::{EdgeKey, candidates, key};
use gx_state::play::store as lay;
use gx_state::store::ObjRef;
use gx_state::zone::{self, ZoneKind};

use super::SEED;
use super::roots;

/// The knob is a correctness fix, so it is on by default.
const _: () = assert!(Config::DEFAULT.edge_state);

/// The keys of `codes`, in order, under `edge_state`.
fn keys(g: &St, dec: &Decision, seat: u8, codes: &[u32], edge_state: bool) -> Vec<EdgeKey> {
    codes
        .iter()
        .map(|&c| key(g, dec, seat, c, edge_state).0)
        .collect()
}

/// The candidate keys of a two-code list.
fn cand_keys(g: &St, dec: &Decision, seat: u8, codes: &[u32], edge_state: bool) -> Vec<EdgeKey> {
    candidates(g, dec, seat, codes, 0, MAX_CANDIDATES, edge_state)
        .keys()
        .collect()
}

/// A permanent activation of `slot` (class `ACTIVATE`, ability 0).
fn act(slot: u16) -> u32 {
    legal::code(class::ACTIVATE, activate::operand(slot, 0))
}

/// A target naming the permanent in `slot` (`CHOOSE` by slot, CR 601.2c).
fn target(slot: u16) -> u32 {
    legal::code(class::CHOOSE, OBJECT_BASE + u32::from(slot))
}

/// A root copy with two same-card permanents one seat controls, a third
/// permanent to play the Aura, and the decisions that pose their codes.
struct Bench {
    g: St,
    /// The acting seat: the controller of the pair.
    seat: u8,
    /// The two copies.
    a: u16,
    b: u16,
    /// A battlefield permanent that is neither copy.
    aura: u16,
}

impl Bench {
    /// A priority decision of the acting seat (where an activation is posed).
    fn act_dec(&self) -> Decision {
        Decision {
            seat: self.seat,
            answerer: self.seat,
            kind: DecisionKind::Priority,
            topic: Topic::Plain,
            frame: 0,
            count: 2,
            tag: 0,
        }
    }

    /// A target decision of the acting seat.
    fn target_dec(&self) -> Decision {
        Decision {
            kind: DecisionKind::Choose,
            topic: Topic::Target,
            ..self.act_dec()
        }
    }

    /// Attaches the third permanent to `a` as an Aura (CR 701.3).
    fn enchant_a(&mut self) {
        let aura = usize::from(self.aura);
        self.g.slots[aura].attached = ObjRef {
            slot: self.a,
            incarnation: self.g.slots[usize::from(self.a)].incarnation,
        }
        .to_u32();
        self.g.slots[aura].attach_next = 0;
        self.g.slots[usize::from(self.a)].attach_head = self.aura + 1;
    }
}

/// The first root that holds two battlefield permanents of one seat and a
/// third permanent, with the pair made two copies of one card.
fn bench() -> Option<Bench> {
    let fx = roots::build()?;
    for r in fx.all() {
        let mut g = *r.g;
        let Some((a, b, aura, seat)) = twins(&mut g) else {
            continue;
        };
        return Some(Bench {
            g,
            seat,
            a,
            b,
            aura,
        });
    }
    None
}

/// Makes two battlefield slots one seat controls two copies of one card with
/// no public state, and returns them with a third battlefield permanent.
fn twins(g: &mut St) -> Option<(u16, u16, u16, u8)> {
    let bf = zone::battlefield(lay::N);
    let mut first: [Option<u16>; 8] = [None; 8];
    let mut pair: Option<(u16, u16, u8)> = None;
    let mut all: Vec<u16> = Vec::new();
    for (i, s) in g.slots.iter().enumerate() {
        if s.zone != bf {
            continue;
        }
        all.push(i as u16);
        let c = usize::from(s.controller());
        match first[c] {
            None => first[c] = Some(i as u16),
            Some(x) if pair.is_none() => pair = Some((x, i as u16, s.controller())),
            _ => {}
        }
    }
    let (a, b, seat) = pair?;
    let aura = all
        .into_iter()
        .find(|&i| i != a && i != b)
        .expect("a third battlefield permanent");
    let (card, face) = (g.slots[usize::from(a)].card, g.slots[usize::from(a)].face);
    for slot in [a, b] {
        let s = &mut g.slots[usize::from(slot)];
        s.card = card;
        s.face = face;
        s.set_owner(seat);
        s.set_controller(seat);
        s.known = 0xFF;
        s.status = 0;
        s.damage = 0;
        s.counters_0 = 0;
        s.counters_1 = 0;
        s.counters_2 = 0;
        s.spill = zone::END;
        s.attached = ObjRef::NONE.to_u32();
        s.attach_head = 0;
        s.attach_next = 0;
    }
    Some((a, b, aura, seat))
}

/// The digest is a public state's: two copies with none are one edge, through
/// an activation and through a target.
#[test]
fn identical_public_state_is_one_edge() {
    let Some(b) = bench() else {
        return;
    };
    assert_eq!(
        zone::kind(b.g.slots[usize::from(b.a)].zone, lay::N),
        ZoneKind::Battlefield
    );
    for (label, dec, codes) in [
        ("activate", b.act_dec(), [act(b.a), act(b.b)]),
        ("target", b.target_dec(), [target(b.a), target(b.b)]),
    ] {
        let k = keys(&b.g, &dec, b.seat, &codes, true);
        assert_eq!(
            k[0], k[1],
            "{label}: two copies, one public state, two keys"
        );
        assert_eq!(
            cand_keys(&b.g, &dec, b.seat, &codes, true),
            vec![k[0]],
            "{label}: the candidates list the copies twice"
        );
    }
}

/// A counter on one copy is a different public state, so a different edge and
/// a second candidate.
#[test]
fn a_counter_makes_a_second_edge() {
    let Some(mut b) = bench() else {
        return;
    };
    b.g.slots[usize::from(b.b)].counters_0 += 1;
    let (dec, codes) = (b.act_dec(), [act(b.a), act(b.b)]);
    let k = keys(&b.g, &dec, b.seat, &codes, true);
    assert_ne!(k[0], k[1], "a +1/+1 counter: the copies are one edge");
    assert_ne!(k[0].state(), k[1].state(), "the digest did not move");
    assert_eq!(
        cand_keys(&b.g, &dec, b.seat, &codes, true),
        vec![k[0], k[1]],
        "the counter copy is not a candidate of its own"
    );
    // A tapped copy differs the same way.
    b.g.slots[usize::from(b.b)].counters_0 = 0;
    b.g.slots[usize::from(b.b)].status |= gx_state::zone::status::TAPPED;
    let k = keys(&b.g, &dec, b.seat, &codes, true);
    assert_ne!(k[0], k[1], "tapped: the copies are one edge");
}

/// An Aura on one copy is a different public state of it.
#[test]
fn an_aura_makes_a_second_edge() {
    let Some(mut b) = bench() else {
        return;
    };
    let (dec, codes) = (b.act_dec(), [act(b.a), act(b.b)]);
    let plain = keys(&b.g, &dec, b.seat, &codes, true);
    assert_eq!(plain[0], plain[1], "the copies start as one edge");
    b.enchant_a();
    let k = keys(&b.g, &dec, b.seat, &codes, true);
    assert_ne!(k[0], k[1], "an Aura on one copy: the copies are one edge");
}

/// The digest is the same in every world of the root: a redeal changes hidden
/// identities, never public state.
#[test]
fn the_digest_holds_in_every_world() {
    let Some(fx) = roots::build() else {
        return;
    };
    let mut redeal = Redeal::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut worlds = 0u32;
    for (i, r) in fx.all().enumerate() {
        let mut root = *r.g;
        let Some((a, b, _, seat)) = twins(&mut root) else {
            continue;
        };
        root.slots[usize::from(b)].counters_0 += 1;
        let dec = Decision {
            seat,
            answerer: seat,
            kind: DecisionKind::Priority,
            topic: Topic::Plain,
            frame: 0,
            count: 2,
            tag: 0,
        };
        let codes = [act(a), act(b)];
        let at_root = keys(&root, &dec, seat, &codes, true);
        assert_ne!(at_root[0], at_root[1], "root {i} ({}): the pair", r.label);
        for w in 0..8 {
            if redeal
                .world(&root, &r.d, &mut g, &mut d, seat, world_seed(SEED, w))
                .is_err()
            {
                continue;
            }
            worlds += 1;
            assert_eq!(
                keys(&g, &dec, seat, &codes, true),
                at_root,
                "root {i} ({}), world {w}: the digest moved",
                r.label
            );
        }
    }
    assert!(worlds >= 8, "only {worlds} worlds were built");
}

/// With the knob off the pair is one edge again, and no key carries a digest:
/// exactly main's keys.
#[test]
fn with_the_rule_off_the_copies_are_one_edge() {
    let Some(mut b) = bench() else {
        return;
    };
    b.g.slots[usize::from(b.b)].counters_0 += 1;
    let (dec, codes) = (b.act_dec(), [act(b.a), act(b.b)]);
    let k = keys(&b.g, &dec, b.seat, &codes, false);
    assert_eq!(k[0], k[1], "the rule off: the copies are two edges");
    assert_eq!(k[0].state(), 0, "the rule off: a key carries a digest");
    assert_eq!(
        cand_keys(&b.g, &dec, b.seat, &codes, false),
        vec![k[0]],
        "the rule off: the copies are two candidates"
    );
}

/// An object in a hidden zone keeps a zero digest, whatever public state a
/// hand-built slot carries: a redeal changes what is there.
#[test]
fn a_hidden_object_keeps_a_zero_digest() {
    let Some(mut b) = bench() else {
        return;
    };
    let hand = zone::hand(0);
    let Some(slot) = b.g.slots.iter().position(|s| s.zone == hand) else {
        return;
    };
    b.g.slots[slot].counters_0 = 5;
    b.g.slots[slot].status |= gx_state::zone::status::TAPPED;
    let k = key(&b.g, &b.act_dec(), b.seat, act(slot as u16), true).0;
    assert_eq!(k.state(), 0, "a hand card's key carries a digest");
}
