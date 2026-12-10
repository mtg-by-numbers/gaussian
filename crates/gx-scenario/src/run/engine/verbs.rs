//! `gx-scenario::run::engine::verbs`: the key and value pairs of `cast` and
//! `activate` (docs/hld/16-scenarios.md, "Each verb has a fixed argument
//! shape"), as the answers to the decisions a cast or an activation poses,
//! in the order `gx-core::control::cast` poses them: mode and X (601.2b),
//! targets (601.2c), shares (601.2d), the mana window's abilities (601.2g,
//! 605.3a), then `DONE` when the window is still open (601.2h).

use super::{Counts, Game, Layout, ScenarioTape, not_impl, refused};
use crate::dsl::{Action, Arg};
use crate::run::Refusal;
use gx_core::control::{Ctx, FrameKind, Topic};
use gx_core::legal::{self, class, code};
use gx_state::journal::Full;
use gx_state::zone;

pub(super) mod cast_costs;

/// What an answer chooses, for the mutations that misread one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// The verb's own code at priority (`CAST`, `MANA` or `ACTIVATE`).
    Verb,
    /// A mode or X (601.2b).
    Announce,
    /// A target (601.2c).
    Target,
    /// A share of a divided amount (601.2d).
    Share,
    /// A mana ability in the mana window (601.2g).
    Pay,
    /// A block declaration (509.1a).
    Block,
    /// An object chosen to pay a cost part (602.2b, 701.9b).
    Cost,
}

/// One answer: the code, and a second code that also answers it (a mana
/// ability's `MANA` and a stack ability's `ACTIVATE` share an operand).
#[derive(Clone, Copy, Debug)]
pub(super) struct Answer {
    pub(super) want: u32,
    pub(super) alt: Option<u32>,
    pub(super) kind: Kind,
}

impl Answer {
    /// `DONE` in the mana window: pay now (601.2h).
    pub(super) fn done() -> Self {
        Self::of(Kind::Verb, code(class::DONE, 0))
    }
    fn of(kind: Kind, want: u32) -> Self {
        Self {
            want,
            alt: None,
            kind,
        }
    }
}

/// `target done` in a cast: `DONE` at a target stage, leaving the rest of an
/// "up to" word unchosen (601.2c).
const TARGET_DONE: u32 = u32::MAX;

/// The parsed pairs of one `cast` or `activate` action.
#[derive(Default)]

struct Pairs {
    /// The face cast (bits 0 to 3) and its cast-as mode (4 to 7; 11
    /// "Choosing a face").
    face: u32,
    kicks: Vec<u32>,
    /// `gift pN` (seat + 1) or `gift none` (0) answers (CR 601.2b, 702.174a).
    gifts: Vec<u32>,
    /// `mode N` answers, in order; `mode done` ends a several-mode pick
    /// (CR 700.2, 601.2b).
    modes: Vec<u32>,
    x: Option<u32>,
    targets: Vec<u32>,
    shares: Vec<u32>,
    pays: Vec<u32>,
}

fn int_of(a: Option<&Arg>, what: &str) -> Result<u32, Refusal> {
    match a {
        Some(Arg::Int(i)) => u32::try_from(*i).map_err(|_| refused(format!("{what} {i}"))),
        other => Err(refused(format!("{what} {other:?}"))),
    }
}

/// An `ability N` or `pay @h N` index as the operand's byte; a larger one
/// is refused, never wrapped.
fn ability_index(i: u32) -> Result<u8, Refusal> {
    u8::try_from(i).map_err(|_| refused(format!("ability {i}: 0 to 255")))
}

impl<G: Layout> Game<G> {
    /// A handle's live slot, or a refusal naming it.
    /// A handle whose card has moved to the stack (cast), to exile (an
    /// Adventure resolved, CR 716.3d) or onto the battlefield (a permanent
    /// the handle named, a face-down one included) follows it there; a card
    /// in any other zone is gone (16 "Handles", CR 400.7: the move made a new
    /// object).
    pub(super) fn slot_of(&mut self, h: &str) -> Result<u32, Refusal> {
        let n = self.g.regions().n;
        let moved = self.follow(h).filter(|&i| {
            self.g.regions().slots.get(i).is_some_and(|s| {
                s.zone == zone::stack(n)
                    || s.zone == zone::exile(n)
                    || s.zone == zone::battlefield(n)
            })
        });
        self.live_slot(h)
            .or(moved)
            .map(|s| s as u32)
            .ok_or_else(|| refused(format!("@{h} is gone")))
    }

    fn pairs(&mut self, a: &Action) -> Result<Pairs, Refusal> {
        let mut p = Pairs::default();
        let mut it = a.args.get(1..).unwrap_or(&[]).iter().peekable();
        while let Some(k) = it.next() {
            let Arg::Word(w) = k else {
                return Err(refused(format!("{:?}: a key word, not {k:?}", a.verb)));
            };
            match w.as_str() {
                "kick" => p.kicks.push(int_of(it.next(), "kick")?),
                "gift" => match it.next() {
                    Some(Arg::Seat(s)) => p.gifts.push(u32::from(s.0) + 1),
                    Some(Arg::Word(w)) if w == "none" => p.gifts.push(0),
                    other => return Err(refused(format!("gift {other:?}: pN or none"))),
                },
                "mode" => p.modes.push(match it.next() {
                    Some(Arg::Word(w)) if w == "done" => code(class::DONE, 0),
                    m => code(class::CHOOSE, int_of(m, "mode")?),
                }),
                "x" => p.x = Some(int_of(it.next(), "x")?),
                "face" => p.face |= int_of(it.next(), "face")? & 0xf,
                "as" => {
                    let m = match it.next() {
                        Some(Arg::Word(w)) if w == "half" => 1,
                        Some(Arg::Word(w)) if w == "fused" => 2,
                        Some(Arg::Word(w)) if w == "inset" => 3,
                        Some(Arg::Word(w)) if w == "prototype" => 4,
                        Some(Arg::Word(w)) if w == "face-down" => 6,
                        Some(Arg::Word(w)) if w == "aftermath" => 11,
                        // An impulse permission's mode; with `face 1`, a
                        // foretold card's cast (CR 702.143a).
                        Some(Arg::Word(w)) if w == "impulse" => 12,
                        other => {
                            return Err(refused(format!(
                                "as {other:?}: half, fused, inset, prototype, face-down, aftermath or impulse"
                            )));
                        }
                    };
                    p.face |= m << 4;
                }
                "target" => {
                    let v = match it.next() {
                        Some(Arg::Seat(s)) => u32::from(s.0),
                        Some(Arg::Handle(h)) => self.slot_of(h)? + 16,
                        // An "up to" word's other targets left unchosen (601.2c).
                        Some(Arg::Word(w)) if w == "done" => TARGET_DONE,
                        other => return Err(refused(format!("target {other:?}"))),
                    };
                    p.targets.push(v);
                }
                "divide" => {
                    while let Some(Arg::Int(_)) = it.peek() {
                        p.shares.push(int_of(it.next(), "share")?);
                    }
                }
                "pay" => {
                    let Some(Arg::Handle(h)) = it.next() else {
                        return Err(refused("pay names a mana source @h"));
                    };
                    let slot = self.slot_of(h)?;
                    let i = match it.peek() {
                        Some(Arg::Int(_)) => int_of(it.next(), "ability")?,
                        _ => 0,
                    };
                    p.pays.push(gx_core::control::activate::operand(
                        slot as u16,
                        ability_index(i)?,
                    ));
                }
                "sacrifice" | "discard" | "exile" => {
                    if !matches!(it.next(), Some(Arg::Handle(_))) {
                        return Err(refused("cost names an object @h"));
                    }
                }
                "cost-mana" => {}
                other => return Err(not_impl(format!("{:?} {other}: not built", a.verb))),
            }
        }
        Ok(p)
    }

    /// Every answer a `cast` action gives, in the order the Cast frame asks.
    pub(super) fn cast_answers(&mut self, a: &Action) -> Result<Vec<Answer>, Refusal> {
        let Some(Arg::Handle(h)) = a.args.first() else {
            return Err(refused("cast @h"));
        };
        let slot = self.slot_of(h)?;
        let p = self.pairs(a)?;
        let choose = |k: Kind, v: u32| Answer::of(k, code(class::CHOOSE, v));
        let (face, mode) = ((p.face & 0xf) as u8, (p.face >> 4) as u8);
        let cast = gx_core::control::cast::operand(slot as u16, face, mode);
        let mut out = vec![Answer::of(Kind::Verb, code(class::CAST, cast))];
        out.extend(p.kicks.iter().map(|&v| choose(Kind::Announce, v)));
        out.extend(p.gifts.iter().map(|&v| choose(Kind::Announce, v)));
        out.extend(p.modes.iter().map(|&c| Answer::of(Kind::Announce, c)));
        out.extend(p.x.map(|v| choose(Kind::Announce, v)));
        out.extend(p.targets.iter().map(|&v| match v {
            TARGET_DONE => Answer::done(),
            v => choose(Kind::Target, v),
        }));
        out.extend(p.shares.iter().map(|&v| choose(Kind::Share, v)));
        out.extend(
            p.pays
                .iter()
                .map(|&o| Answer::of(Kind::Pay, code(class::MANA, o))),
        );
        Ok(out)
    }

    /// The answers an `activate @h [ability N] [target X]...` gives at
    /// priority (CR 602.2): `MANA` or `ACTIVATE`, whichever the engine lists
    /// for that ability, then each target (602.2b, 601.2c).
    pub(super) fn activate_answers(&mut self, a: &Action) -> Result<Vec<Answer>, Refusal> {
        let Some(Arg::Handle(h)) = a.args.first() else {
            return Err(refused("activate @h"));
        };
        let slot = self.slot_of(h)?;
        let rest = a.args.get(1..).unwrap_or(&[]);
        let (i, tail) = match rest {
            [Arg::Word(w), n, tail @ ..] if w == "ability" => (int_of(Some(n), "ability")?, tail),
            _ => (0, rest),
        };
        // `target SEAT|@h` pairs, then `sacrifice @h`, `discard @h` and `move @h` cost
        // choices, in the order the Activate frame asks (602.2b, 601.2c,
        // 601.2h): targets, then cost parts.
        let mut targets = Vec::new();
        let mut costs: Vec<(&str, u32)> = Vec::new();
        for pair in tail.chunks(2) {
            match pair {
                [Arg::Word(w), Arg::Seat(s)] if w == "target" => targets.push(u32::from(s.0)),
                [Arg::Word(w), Arg::Handle(t)] if w == "target" => {
                    targets.push(self.slot_of(t)? + 16);
                }
                [Arg::Word(w), Arg::Handle(t)]
                    if matches!(w.as_str(), "sacrifice" | "discard" | "move" | "exile") =>
                {
                    costs.push((w.as_str(), self.slot_of(t)?));
                }
                other => return Err(refused(format!("activate {other:?}"))),
            }
        }
        let i8 = ability_index(i)?;
        // The face the engine reads: a copy's copied card, a transformed
        // permanent's back (CR 707.2, 712.6d). A face-down card has none, and
        // the engine refuses it. An index past the card's abilities is the
        // engine's refusal too (16 "Failure modes").
        // A granted ability counts as the face's (CR 113.10a).
        if let Some(at) = self.ability_face(slot as usize) {
            let v = gx_view::derive::Buffer::view(&*self.d);
            let has =
                gx_view::act_sets::ability_at(&self.prog, &v, Some(at), slot as usize, 0).is_some();
            if !has {
                // A face no `def ... activated` names has a blank face (16).
                return Err(not_impl(format!(
                    "@{h} has no ability {i} in the card table (def ... activated)"
                )));
            }
            if let Some(ab) =
                gx_view::act_sets::ability_at(&self.prog, &v, Some(at), slot as usize, i8)
            {
                cast_costs::strip_self_costs(ab.costs, slot, &mut costs);
            }
        }
        let o = gx_core::control::activate::operand(slot as u16, i8);
        let mut out = vec![Answer {
            want: code(class::ACTIVATE, o),
            alt: Some(code(class::MANA, o)),
            kind: Kind::Verb,
        }];
        out.extend(
            targets
                .iter()
                .map(|&v| Answer::of(Kind::Target, code(class::CHOOSE, v))),
        );
        out.extend(
            costs
                .iter()
                .map(|&(_, s)| Answer::of(Kind::Cost, code(class::CHOOSE, s + 16))),
        );
        Ok(out)
    }

    /// Whether the pending decision is a Cast frame's mana window that
    /// offers `DONE` (CR 601.2g, 601.2h).
    pub(super) fn window_open(&mut self) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        if dec.topic != Topic::Mana {
            return Ok(false);
        }
        if let Some(codes) = self.posed(&dec) {
            return Ok(codes.contains(&code(class::DONE, 0)));
        }
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let Some(f) = cx.frame(dec.frame) else {
                return Ok(false);
            };
            if !matches!(
                f.kind,
                FrameKind::Cast
                    | FrameKind::Activate
                    | FrameKind::DeclareAttackers
                    | FrameKind::DeclareBlockers
            ) {
                return Ok(false);
            }
            Ok((0..u32::from(dec.count))
                .any(|i| legal::nth(&mut cx, f, dec.kind, i) == Some(code(class::DONE, 0))))
        })
    }

    /// The `(card, face)` whose abilities the permanent in `slot` has, read
    /// as `gx_core` reads it (`chars::ability_face`): none face down, a
    /// copy's copied values, a transformed permanent's back face.
    pub(super) fn ability_face(&mut self, slot: usize) -> Option<(u16, u8)> {
        use gx_view::derive::Buffer;
        let s = *self.g.regions().slots.get(slot)?;
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk).ok()?;
        let v = self.d.view();
        let copies = gx_view::chars::copies(v.ce_orders);
        gx_view::chars::ability_face(&self.prog, copies, &s, v.chars, slot)
    }

    /// Objects on the stack.
    pub(super) fn stack_len(&mut self) -> usize {
        let n = self.n();
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(n)).len()
    }
}
