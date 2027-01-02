//! `gx-scenario::run::engine::verbs`: the key and value pairs of `cast` and
//! `activate` (docs/hld/16-scenarios.md, "Each verb has a fixed argument
//! shape"), as the answers to the decisions a cast or an activation poses,
//! in the order `gx-core::control::cast` poses them: mode and X (601.2b),
//! targets (601.2c), shares (601.2d), the mana window's abilities (601.2g,
//! 605.3a), then `DONE` when the window is still open (601.2h).

use super::{CoreEngine, Counts, Either, Game, Layout, ScenarioTape, not_impl, refused};
use crate::dsl::{Action, Arg};
use crate::run::Refusal;
use gx_core::control::{Ctx, Decision, DecisionKind, FrameKind, Topic, cast};
use gx_core::legal::{self, class, code};
use gx_state::event::emit::cast_as;
use gx_state::{journal::Full, store::ObjRef, zone};
use gx_view::derive::Program;

/// Casting facts for a handle: `(layout, flags, kickers, modes_f0, normal)`.
/// `flags`: bit 0 aftermath, bit 1 in_graveyard, bit 2 has_alt. The sixth field
/// marks the kicker records that are entwine costs (bit `i` for record `i`).
/// The last is the `(face, mode)` of a listed cast that a permanent's rule lets
/// its controller make without paying the mana cost (CR 118.9).
#[derive(Clone, Copy, Default)]
pub struct CastInfo(
    pub u8,
    pub u8,
    pub u8,
    pub u8,
    pub (u8, u8),
    pub u8,
    pub Option<(u8, u8)>,
    /// The kicker records that objects pay and no mana does, a bit each.
    pub u8,
    /// The fewest and the most modes it has when its extra cost is paid, and the same when it is not (CR 702.33d).
    pub Option<[(u8, u8); 2]>,
);

/// The casts a zone offers by a play permission: `(paid, free)`, each the face
/// nibble and the mode of the operand, in the order they are tried. A rule that
/// says once each turn has face 8 (for the mana cost) or 9 (for nothing), the
/// graveyard rule by permanent type faces 0 to 4 of mode 15 (CR 601.3, 118.9).
type Offers = (&'static [(u8, u8)], &'static [(u8, u8)]);
const FROM_HAND: Offers = (&[(0, 0), (8, 14)], &[(0, 14), (9, 14)]);
const FROM_LIBRARY: Offers = (&[(0, 13), (1, 13), (8, 13)], &[(9, 13)]);
// Face 1 of mode 9 is retrace (CR 702.81a), face 2 jump-start (CR 702.133a),
// face 3 escape (CR 702.138a), face 4 a given flashback (CR 702.34a).
const FROM_GRAVEYARD: Offers = (
    &[
        (0, 8),
        (0, 9),
        (1, 9),
        (2, 9),
        (3, 9),
        // A flashback the card was given (CR 702.34a, 113.10).
        (4, 9),
        (0, 10),
        // Disturb: the back face cast transformed from the graveyard (CR 702.146a, 712.8c).
        (1, 5),
        // "You may play that card this turn" of a card in a graveyard (CR 601.3).
        (0, 12),
        (8, 15),
        (0, 15),
        (1, 15),
        (2, 15),
        (3, 15),
        (4, 15),
    ],
    &[(9, 15)],
);
// Faces 3, 4 and 6 are a held permission's casts (CR 609.4b, 701.65a).
const FROM_EXILE: Offers = (&[(0, 12), (1, 12), (2, 12), (3, 12), (4, 12), (6, 12)], &[]);

/// Pending `Cast` frame ask (CR 601.2b-h).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CastPending {
    None,
    /// Alternative-cost question at announce (CR 118.9, 601.2b): bit 0 is the
    /// mana cost, bit 1 the card's own alternative cost, and bits 2.. are costs
    /// given by rules.
    AltCost(u16),
    CostChoice,
    Kick(u8),
    Gift,
    Mode,
    X,
    Target,
    /// A divided amount's share (CR 601.2d).
    Share,
    CostLeg,
    /// The creature harmonize may tap (CR 702.180b), asked at the total.
    Harmonize,
    /// A hybrid or Phyrexian symbol's payment (CR 107.4e, 107.4f, 601.2b).
    Flex,
    Mana,
}

pub(super) mod cast_costs;
mod mode_infer;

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
    /// `DONE` only if the picks left a target stage open with `DONE` legal:
    /// that of the object and, when given, of the word in `place`.
    pub(super) fn done_if_open(place: Option<u32>) -> Self {
        Self {
            alt: place,
            ..Self::of(Kind::Verb, DONE_IF_OPEN)
        }
    }
    /// `DONE` after the picks of a list, only if that list still asks: it ends by itself when nothing
    /// more can be picked.
    pub(super) fn done_of_list() -> Self {
        Self::of(Kind::Verb, DONE_OF_LIST)
    }
    pub(super) fn of(kind: Kind, want: u32) -> Self {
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

/// An answer that closes a still-open target stage with `DONE`, or does
/// nothing when the picks already filled it (CR 601.2c, 603.3d).
pub(super) const DONE_IF_OPEN: u32 = u32::MAX - 1;
/// [`Answer::done_of_list`]: no code of the engine's.
pub(super) const DONE_OF_LIST: u32 = u32::MAX - 2;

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
    /// A handle whose card has moved to a hand (drawn or returned), to the
    /// stack (cast), to exile (an Adventure resolved, CR 716.3d) or onto the
    /// battlefield (a permanent the handle named, a face-down one included)
    /// follows it there; a card in any other zone is gone (16 "Handles",
    /// CR 400.7: the move made a new object).
    pub(super) fn slot_of(&mut self, h: &str) -> Result<u32, Refusal> {
        self.slot_following(h, false)
    }

    /// [`Self::slot_of`] for the card a `cast` or a `play` names: it also
    /// follows the card into a graveyard (a milled card, offered by a play
    /// permission over it, CR 701.17a, 305.1, 601.3). A target stays strict.
    pub(super) fn slot_of_card(&mut self, h: &str) -> Result<u32, Refusal> {
        self.slot_following(h, true)
    }

    fn slot_following(&mut self, h: &str, graveyard: bool) -> Result<u32, Refusal> {
        let n = self.g.regions().n;
        let moved = self.follow(h).filter(|&i| {
            self.g.regions().slots.get(i).is_some_and(|s| {
                zone::kind(s.zone, n) == zone::ZoneKind::Hand
                    || s.zone == zone::stack(n)
                    || s.zone == zone::exile(n)
                    || s.zone == zone::battlefield(n)
                    || graveyard && zone::kind(s.zone, n) == zone::ZoneKind::Graveyard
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
                "cast-as" => p.face |= (int_of(it.next(), "cast-as")? & 0xf) << 4,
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
                "cost-mana" | "hold-mana" => {}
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
        let slot = self.slot_of_card(h)?;
        let p = self.pairs(a)?;
        let choose = |k: Kind, v: u32| Answer::of(k, code(class::CHOOSE, v));
        let (mut face, mode) = ((p.face & 0xf) as u8, (p.face >> 4) as u8);
        if self.yard_down(slot as u16, face, mode) {
            for f in super::combat::YARD_DOWN {
                face = f;
                if self.listed(code(class::CAST, cast::operand(slot as u16, f, mode)))? {
                    break;
                }
            }
        }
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
        let rest = match a.args.get(1..).unwrap_or(&[]) {
            // Keeps the mana window open (`pay_activation`).
            [rest @ .., Arg::Word(w)] if w == "hold-mana" => rest,
            rest => rest,
        };
        let (i, tail) = match rest {
            [Arg::Word(w), n, tail @ ..] if w == "ability" => (int_of(Some(n), "ability")?, tail),
            _ => (0, rest),
        };
        // `target SEAT|@h` pairs, then `sacrifice @h`, `discard @h` and `move @h` cost
        // choices, in the order the Activate frame asks (602.2b, 601.2c,
        // 601.2h): targets, then cost parts.
        // From the first `pay @m` on, the pairs are the mana window's (601.2g, 605.3a).
        let at = tail
            .iter()
            .position(|a| matches!(a, Arg::Word(w) if w == "pay"));
        let (tail, paying) = tail.split_at(at.unwrap_or(tail.len()));
        let mut targets = Vec::new();
        let mut costs: Vec<(&str, u32)> = Vec::new();
        let (x, tail) = split_x(tail);
        // `divide N...`: the shares of a divided ability, asked after its targets (601.2d).
        let (shares, tail) = split_shares(&tail);
        for pair in tail.chunks(2) {
            match pair {
                [Arg::Word(w), Arg::Seat(s)] if w == "target" => targets.push(u32::from(s.0)),
                [Arg::Word(w), Arg::Word(d)] if is_done(w, d) => targets.push(TARGET_DONE),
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
        // Whether ability `i` is a mana ability (CR 605.1a): the engine lists it
        // as `MANA`, any other as `ACTIVATE`, never both; `None` when the
        // card table does not say (the face has no such ability to read).
        let mana = self.ability_class(h, (slot, i, i8), &mut costs)?;
        let o = gx_core::control::activate::operand(slot as u16, i8);
        // The class follows the ability asked for; only when the table does not
        // say is either class taken, and never another index (602.2, 605.1a).
        let mut out = vec![verb_answer(mana, o)];
        out.extend(x.map(|v| Answer::of(Kind::Announce, code(class::CHOOSE, v))));
        out.extend(target_answers(&targets, &shares));
        out.extend(
            costs
                .iter()
                .map(|&(_, s)| Answer::of(Kind::Cost, code(class::CHOOSE, s + 16))),
        );
        out.extend(self.window_answers(paying)?);
        Ok(out)
    }

    /// The answers of `pay @m` pairs, each followed by the `sacrifice @h` or `discard @h`
    /// pairs that are that mana ability's own cost (CR 601.2g, 605.3a, 602.2b).
    fn window_answers(&mut self, paying: &[Arg]) -> Result<Vec<Answer>, Refusal> {
        let mut out = Vec::new();
        for pair in paying.chunks(2) {
            match pair {
                [Arg::Word(w), Arg::Handle(t)] if w == "pay" => {
                    let o = gx_core::control::activate::operand(self.slot_of(t)? as u16, 0);
                    out.push(Answer::of(Kind::Pay, code(class::MANA, o)));
                }
                [Arg::Word(w), Arg::Handle(t)] if matches!(w.as_str(), "sacrifice" | "discard") => {
                    let c = code(class::CHOOSE, self.slot_of(t)? + 16);
                    out.push(Answer::of(Kind::Cost, c));
                }
                other => return Err(refused(format!("activate {other:?}"))),
            }
        }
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

    fn cast_rows(&self, card: u16, face: u8) -> &[gx_prog::casting::Casting] {
        if self.prog.has_casting() {
            self.prog.casting(card, face)
        } else {
            &[]
        }
    }

    fn cast_info(&mut self, seat: u8, h: &str) -> Result<CastInfo, Refusal> {
        use gx_view::ce::part::layout as L;
        let Some(sl) = self.live_slot(h).or_else(|| self.follow(h)) else {
            return Ok(CastInfo::default());
        };
        let r = self.g.regions();
        let Some(s) = r.slots.get(sl) else {
            return Ok(CastInfo::default());
        };
        let (card, z, own, ctl, as_, n) =
            (s.card, s.zone, s.owner(), s.controller(), s.cast_as, r.n);
        let lay = self.prog.layout(card);
        let rows = self.cast_rows(card, 0);
        let gy = z == zone::graveyard(usize::from(own));
        let ex = z == zone::exile(n) && !(as_ == cast_as::ON_ADVENTURE && ctl == seat);
        let lib = z == zone::library(usize::from(own));
        let (paid, free) = match (gy, ex, lib) {
            (true, _, _) => FROM_GRAVEYARD,
            (_, true, _) => FROM_EXILE,
            (_, _, true) => FROM_LIBRARY,
            _ => FROM_HAND,
        };
        let afm = lay == L::SPLIT && self.prog.split_flags(card) & 2 != 0;
        let ha = rows.iter().any(|c| c.alternative());
        let fl = u8::from(afm) | (u8::from(gy) << 1) | (u8::from(ha) << 2);
        let k = rows.iter().filter(|c| c.is_kick()).count() as u8;
        let ent = rows
            .iter()
            .filter(|c| c.is_kick())
            .take(8)
            .enumerate()
            .fold(0u8, |m, (i, c)| m | (u8::from(c.entwine()) << i));
        let objects = (rows.iter().filter(|c| c.is_kick()).take(8).enumerate())
            .filter(|(_, c)| c.alt.kind != 0 && c.pips == [0; 8])
            .fold(0u8, |m, (i, _)| m | 1 << i);
        let when = (self.prog.spell(card, 0)).and_then(|sp| self.prog.mode_when(sp.routine));
        let picks = when.map(|w| [(w.then.min, w.then.max), (w.otherwise.min, w.otherwise.max)]);
        let m0 = self.prog.spell(card, 0).map_or(0, |sp| sp.modes);
        let mut nm = paid[0];
        let mut nothing = None;
        if lay == L::NORMAL {
            nothing = self.first_listed(sl, free)?;
            let listed = self.first_listed(sl, paid)?.or(nothing);
            nm = match listed {
                None => self.sole_cast(sl)?.unwrap_or(nm),
                Some(way) => way,
            };
        }
        Ok(CastInfo(lay, fl, k, m0, nm, ent, nothing, objects, picks))
    }

    /// The first of `casts`, each a face nibble and a mode, that the pending
    /// decision lists for the card in `slot`.
    fn first_listed(
        &mut self,
        slot: usize,
        casts: &[(u8, u8)],
    ) -> Result<Option<(u8, u8)>, Refusal> {
        for &fm in casts {
            if self.listed(code(class::CAST, cast::operand(slot as u16, fm.0, fm.1)))? {
                return Ok(Some(fm));
            }
        }
        Ok(None)
    }

    /// The face nibble and the mode of the one way the pending decision lists to cast the card in `slot`
    /// face up: face down is a way that is said (CR 708.4).
    fn sole_cast(&mut self, slot: usize) -> Result<Option<(u8, u8)>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        let codes = self.legal_codes(&dec)?.into_iter();
        let mut ways = codes
            .filter(|&c| gx_core::legal::class_of(c) == class::CAST)
            .map(|c| cast::split(gx_core::legal::arg_of(c)))
            .filter(|c| usize::from(c.0) == slot && c.2 != cast_as::FACE_DOWN);
        Ok(match (ways.next(), ways.next()) {
            (Some((_, face, mode)), None) => Some((face, mode)),
            _ => None,
        })
    }

    /// The operand the pending decision lists for the cast of `h`, a card of several faces, as `face` in
    /// the mode `mode` a cast from the hand has: itself, or the one of a permission to cast the card from
    /// where it is, which names the face by its place among the card's options (CR 601.3e, 709.3).
    fn cast_permitted(&mut self, h: &str, (face, mode): (u8, u8)) -> Result<(u8, u8), Refusal> {
        use gx_view::ce::part::layout as L;
        let as_said = (face, mode);
        let Some(sl) = self.live_slot(h).or_else(|| self.follow(h)) else {
            return Ok(as_said);
        };
        let r = self.g.regions();
        let Some(s) = r.slots.get(sl) else {
            return Ok(as_said);
        };
        let lay = self.prog.layout(s.card);
        let at = (s.zone, r.n);
        if lay == L::NORMAL || self.first_listed(sl, &[as_said])?.is_some() {
            return Ok(as_said);
        }
        let halves = matches!(lay, L::SPLIT | L::ROOM);
        let i = if halves { face.saturating_sub(1) } else { face };
        let kind = zone::kind(at.0, at.1);
        let ways: Vec<(u8, u8)> = match kind {
            zone::ZoneKind::Graveyard if !halves && face == 0 => {
                let own = FROM_GRAVEYARD.0.iter().copied();
                own.filter(|&(_, m)| m != cast_as::TRANSFORMED).collect()
            }
            zone::ZoneKind::Graveyard => {
                let typed = if halves { 5 + i } else { 5 };
                let given = [(4 + face, 9), (6 + face, 9), (8 + face, 9)];
                let by_rule = [(10 + 2 * i, 15), (typed, 15), (face, 10)];
                by_rule.into_iter().chain(given).collect()
            }
            zone::ZoneKind::Exile if !halves && face == 0 => FROM_EXILE.0.to_vec(),
            zone::ZoneKind::Exile => (0..4).map(|price| (8 + 2 * price + i, 12)).collect(),
            zone::ZoneKind::Library if !halves && face == 0 => FROM_LIBRARY.0.to_vec(),
            zone::ZoneKind::Library => vec![(4 + i, 13), (10 + 2 * i, 13), (2, 13)],
            _ => return Ok(as_said),
        };
        Ok(self.first_listed(sl, &ways)?.unwrap_or(as_said))
    }

    /// Whether the announce stage's open decision is a hybrid or Phyrexian
    /// symbol's payment choice: the cost paid ([`Self::flex_symbols`]) has such
    /// symbols and the decision lists only numbered choices.
    fn flex_pending(&mut self, card: (u16, u8), instead: bool) -> Result<bool, Refusal> {
        if self.flex_symbols(card, instead).is_empty() {
            return Ok(false);
        }
        Ok(self.listed(code(class::CHOOSE, 0))? || self.listed(code(class::CHOOSE, 1))?)
    }

    /// The hybrid and Phyrexian symbols of the cost a cast pays: the mana cost's, or those of the
    /// cost paid `instead` of it (CR 107.4e, 118.9).
    pub(super) fn flex_symbols(
        &self,
        (card, face): (u16, u8),
        instead: bool,
    ) -> Vec<gx_prog::spell::FlexPip> {
        let rows = self.cast_rows(card, face);
        let other = rows.iter().map(|c| c.symbols.all()).find(|s| !s.is_empty());
        let other = other.filter(|_| instead);
        other.unwrap_or(self.prog.flex_pips(card, face)).to_vec()
    }

    /// Whether `obj` was cast for an alternative cost, as the core's facts hold it.
    fn alt_fact(&mut self, obj: u32) -> bool {
        let facts = gx_core::facts::of(&mut *self.g, None, obj);
        gx_state::facts::get(facts, gx_state::facts::ALT) != 0
    }

    fn announce_pending(
        &mut self,
        (d, card, face, as_, fl, fr, cur, addl): (Decision, u16, u8, u8, u8, u8, u8, u16),
    ) -> Result<CastPending, Refusal> {
        let instead = as_ != cast_as::NORMAL || fl & cast::flag::ALT != 0;
        let rs = self.cast_rows(card, face);
        let ha = rs.iter().any(|c| c.alternative());
        let hc = rs.iter().any(|c| c.choice());
        let wp = gx_prog::casting::rider::WARP;
        let wok = !(self.prog.has_alt_riders() && self.prog.alt_rider(card, face) == wp && fr != 1);
        let aok = fl & (cast::flag::FREE | cast::flag::ALT_ASKED) == 0
            && !matches!(as_, 8 | 12 | 16 | cast_as::FACE_DOWN);
        let mut ways = 0u16;
        if aok {
            for c in self.legal_codes(&d)? {
                if gx_core::legal::class_of(c) == class::CHOOSE {
                    let arg = gx_core::legal::arg_of(c);
                    if arg < 16 {
                        ways |= 1u16 << arg;
                    }
                }
            }
        }
        let asked = cast::asked(&mut *self.g, &self.prog, d.frame);
        let has_given = self.prog.rare() & gx_prog::rare::COST_INSTEAD != 0;
        Ok(if ha && wok && aok && ways == 0b11 {
            CastPending::AltCost(0b11)
        } else if is_given_alt_ways(has_given, aok, asked, ha, ways) {
            CastPending::AltCost(ways)
        } else if cast::way_of(addl) == cast::UNSAID && hc {
            CastPending::CostChoice
        } else {
            match asked {
                Some(cast::Asked::Kick(_, _)) => CastPending::Kick(cur),
                Some(cast::Asked::Gift) => CastPending::Gift,
                Some(cast::Asked::Mode) => CastPending::Mode,
                Some(cast::Asked::X) => CastPending::X,
                Some(cast::Asked::Mana(..)) => CastPending::Mana,
                _ if self.flex_pending((card, face), instead)? => CastPending::Flex,
                _ => CastPending::None,
            }
        })
    }

    fn cast_probe(&mut self, h: &str) -> Result<(CastPending, bool, bool), Refusal> {
        use core::mem::offset_of as off;
        use gx_state::store::d05_cast_resolve::CastFrame as CF;
        let d = self.pending()?.filter(|d| d.kind == DecisionKind::Choose);
        let sl = self.live_slot(h).or_else(|| self.follow(h));
        let (mut p, mut ann) = (CastPending::None, None);
        let (ob_h, fa) = {
            let r = self.g.regions();
            let top_cast = cast_costs::paying(r.frames, r.control.used, r.control.top)
                .filter(|f| f.kind == FrameKind::Cast);
            let fa = top_cast.is_some_and(|f| {
                r.frames[usize::from(f.at) + off!(CF, flags)] & cast::flag::ALT != 0
            });
            let ob_h = sl.and_then(|i| {
                r.slots
                    .get(i)
                    .map(|s| (u32::from(s.incarnation) << 16) | i as u32)
            });
            if let Some(d) = d
                && let Some(f) = cast_costs::paying(r.frames, r.control.used, d.frame)
                && f.kind == FrameKind::Cast
            {
                match f.pc {
                    cast::stage::MANA => p = CastPending::Mana,
                    cast::stage::TARGETS => p = CastPending::Target,
                    cast::stage::COSTS => p = CastPending::CostLeg,
                    cast::stage::DIVIDE => p = CastPending::Share,
                    cast::stage::TOTAL => p = CastPending::Harmonize,
                    cast::stage::ANNOUNCE => {
                        let b = &r.frames[usize::from(d.frame)..];
                        let ob = u32::from_le_bytes(b[off!(CF, obj)..][..4].try_into().unwrap());
                        if let Some(s) = r.slots.get(usize::from(ObjRef::from_u32(ob).slot)) {
                            let a = off!(CF, plan) + 18;
                            let ad = u16::from_le_bytes([b[a], b[a + 1]]);
                            let (fl, fr, cu) =
                                (b[off!(CF, flags)], b[off!(CF, from)], b[off!(CF, cursor)]);
                            ann = Some((d, s.card, s.face, s.cast_as, fl, fr, cu, ad));
                        }
                    }
                    _ => {}
                }
            }
            (ob_h, fa)
        };
        if let Some(ann) = ann {
            p = self.announce_pending(ann)?;
        }
        let dn = matches!(
            p,
            CastPending::Mode | CastPending::Target | CastPending::CostLeg
        ) && self.listed(code(class::DONE, 0))?;
        let alt = fa || ob_h.is_some_and(|o| self.alt_fact(o));
        Ok((p, dn, alt))
    }
}

impl CoreEngine {
    pub fn cast_info(&mut self, s: u8, h: &str) -> Option<Result<CastInfo, Refusal>> {
        Some(match self.game.as_mut()? {
            Either::N2(g) => g.cast_info(s, h),
            Either::N4(g) => g.cast_info(s, h),
            Either::N8(g) => g.cast_info(s, h),
        })
    }
    pub fn cast_permitted(&mut self, h: &str, fm: (u8, u8)) -> Option<Result<(u8, u8), Refusal>> {
        Some(match self.game.as_mut()? {
            Either::N2(g) => g.cast_permitted(h, fm),
            Either::N4(g) => g.cast_permitted(h, fm),
            Either::N8(g) => g.cast_permitted(h, fm),
        })
    }
    pub fn cast_probe(&mut self, h: &str) -> Option<Result<(CastPending, bool, bool), Refusal>> {
        Some(match self.game.as_mut()? {
            Either::N2(g) => g.cast_probe(h),
            Either::N4(g) => g.cast_probe(h),
            Either::N8(g) => g.cast_probe(h),
        })
    }

    pub fn autopay(&mut self) -> bool {
        match self.game.as_mut() {
            Some(Either::N2(g)) => g.autopay(),
            Some(Either::N4(g)) => g.autopay(),
            Some(Either::N8(g)) => g.autopay(),
            None => false,
        }
    }

    pub fn has_cost_instead(&self) -> bool {
        match self.game.as_ref() {
            Some(Either::N2(g)) => g.prog.rare() & gx_prog::rare::COST_INSTEAD != 0,
            Some(Either::N4(g)) => g.prog.rare() & gx_prog::rare::COST_INSTEAD != 0,
            Some(Either::N8(g)) => g.prog.rare() & gx_prog::rare::COST_INSTEAD != 0,
            None => false,
        }
    }

    /// Whether casting `h` as `(face, mode)` for `seat` would auto-take a rule-given
    /// alternative cost (`COST_INSTEAD`, CR 118.9, 601.2b) without posing `AltCost`.
    pub fn would_auto_take_given(
        &mut self,
        seat: u8,
        h: &str,
        fm: (u8, u8),
    ) -> Option<Result<bool, Refusal>> {
        Some(match self.game.as_mut()? {
            Either::N2(g) => g.would_auto_take_given(seat, h, fm),
            Either::N4(g) => g.would_auto_take_given(seat, h, fm),
            Either::N8(g) => g.would_auto_take_given(seat, h, fm),
        })
    }

    /// The way to pay the cost choice a cast asks for ([`cast_costs`]), for an object named as `kind`.
    pub fn cost_way(&mut self, kind: Option<&str>) -> Option<Result<Option<CostWay>, Refusal>> {
        Some(match self.game.as_mut()? {
            Either::N2(g) => g.cost_way(kind),
            Either::N4(g) => g.cost_way(kind),
            Either::N8(g) => g.cost_way(kind),
        })
    }
}

/// The way of a cost choice: the way named, or the first that takes no object, and whether every
/// choice record is a reduction paid yes or no or for a count, not one of several ways.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CostWay {
    pub way: Option<u32>,
    pub special: bool,
}

/// The X an activation announces (CR 107.3a), a `x N` pair among the others,
/// and the other pairs.
fn split_x(tail: &[Arg]) -> (Option<u32>, Vec<Arg>) {
    let (mut x, mut rest) = (None, Vec::new());
    for pair in tail.chunks(2) {
        match pair {
            [Arg::Word(w), Arg::Int(n)] if w == "x" => x = Some(*n as u32),
            _ => rest.extend_from_slice(pair),
        }
    }
    (x, rest)
}

/// The shares `divide N...` names and the arguments without them (CR 601.2d).
fn split_shares(tail: &[Arg]) -> (Vec<u32>, Vec<Arg>) {
    let (mut shares, mut rest, mut on) = (Vec::new(), Vec::new(), false);
    for a in tail {
        match a {
            Arg::Word(w) if w == "divide" => on = true,
            Arg::Int(n) if on => shares.push(*n as u32),
            other => {
                on = false;
                rest.push(other.clone());
            }
        }
    }
    (shares, rest)
}

/// Whether `target done` leaves an "up to" word's place unchosen (CR 601.2c).
fn is_done(w: &str, d: &str) -> bool {
    (w, d) == ("target", "done")
}

/// An activation's target answers, then its shares (CR 601.2c, 601.2d).
fn target_answers(targets: &[u32], shares: &[u32]) -> Vec<Answer> {
    let target = |&v: &u32| match v {
        TARGET_DONE => Answer::done(),
        v => Answer::of(Kind::Target, code(class::CHOOSE, v)),
    };
    let share = |&v: &u32| Answer::of(Kind::Share, code(class::CHOOSE, v));
    targets
        .iter()
        .map(target)
        .chain(shares.iter().map(share))
        .collect()
}

/// The answer that begins an activation: `MANA` or `ACTIVATE`, whichever the
/// ability is, and either when the card table does not say (CR 602.2, 605.1a).
fn verb_answer(mana: Option<bool>, o: u32) -> Answer {
    let (want, alt) = match mana {
        Some(true) => (code(class::MANA, o), None),
        Some(false) => (code(class::ACTIVATE, o), None),
        None => (code(class::ACTIVATE, o), Some(code(class::MANA, o))),
    };
    Answer {
        want,
        alt,
        kind: Kind::Verb,
    }
}

impl<G: Layout> Game<G> {
    /// Whether casting `h` as `(face, mode)` for `seat` would auto-take a rule-given
    /// alternative cost without posing `AltCost`.
    fn would_auto_take_given(
        &mut self,
        seat: u8,
        h: &str,
        (face, mode): (u8, u8),
    ) -> Result<bool, Refusal> {
        let Some(slot) = self.live_slot(h).or_else(|| self.follow(h)) else {
            return Ok(false);
        };
        let arg = cast::operand(slot as u16, face, mode);
        let mut no_log = ();
        let mut env = gx_core::control::Env::new(&mut self.tape, &self.prog, &mut *self.walk);
        let mut cx = Ctx::<gx_state::journal::Undo, (), G, ScenarioTape>::new(
            &mut self.g,
            &mut self.d,
            &mut no_log,
            &mut env,
        );
        cast::would_auto_take(&mut cx, seat, arg).map_err(|e| refused(format!("{e:?}")))
    }

    /// Whether ability `i8` of the permanent in `slot` is a mana ability (CR
    /// 605.1a), `None` when the card table does not say; its self costs leave
    /// `costs` (the engine pays them itself).
    fn ability_class(
        &mut self,
        h: &str,
        (slot, i, i8): (u32, u32, u8),
        costs: &mut Vec<(&str, u32)>,
    ) -> Result<Option<bool>, Refusal> {
        let mut mana = None;
        if let Some(at) = self.ability_face(slot as usize) {
            let v = gx_view::derive::Buffer::view(&*self.d);
            let has = self.prog.ability(at.0, at.1, 0).is_some()
                || gx_view::act_sets::ability_at(&self.prog, &v, Some(at), slot as usize, i8)
                    .is_some();
            if !has {
                // A face no `def ... activated` names has a blank face (16).
                return Err(not_impl(format!(
                    "@{h} has no ability {i} in the card table (def ... activated)"
                )));
            }
            if let Some(ab) =
                gx_view::act_sets::ability_at(&self.prog, &v, Some(at), slot as usize, i8)
            {
                mana = Some(ab.mana);
                cast_costs::strip_self_costs(ab.costs, slot, costs);
            }
        }
        Ok(mana)
    }
}

/// Whether the open announce `Choose` bitmask `ways` is a rule-given alternative-cost
/// question (CR 118.9, 601.2b) rather than a multi-way additional cost choice (`CostChoice`):
/// requires a `COST_INSTEAD` rule in play, an unasked alternative-cost stage, at least one
/// bit above `0b11`, and bit 1 clear unless the face has its own alternative cost.
fn is_given_alt_ways(
    has_given: bool,
    aok: bool,
    asked: Option<cast::Asked>,
    ha: bool,
    ways: u16,
) -> bool {
    has_given
        && aok
        && matches!(asked, None | Some(cast::Asked::Other))
        && ways & !0b11 != 0
        && (ha || ways & 0b10 == 0)
}

#[cfg(test)]
mod tests {
    use super::is_given_alt_ways;
    use gx_core::control::cast;

    #[test]
    fn three_way_cost_choice_is_not_given_alt_cost() {
        // Without a COST_INSTEAD rule in play, a 3-way cost choice (0b111) is never AltCost.
        assert!(!is_given_alt_ways(false, true, None, false, 0b111));
        // Even with a COST_INSTEAD rule in play, a 3-way cost choice on a face without its
        // own alternative cost sets bit 1 (0b111) and must not be mistaken for AltCost.
        assert!(!is_given_alt_ways(true, true, None, false, 0b111));
        // A rule-given alternative cost alongside the printed cost sets bits 0 and 2 (0b101).
        assert!(is_given_alt_ways(true, true, None, false, 0b101));
        // A face with its own alternative cost plus a rule-given cost sets bits 0, 1, 2 (0b111).
        assert!(is_given_alt_ways(true, true, None, true, 0b111));
        // Already asked or inside a later announce stage -> false.
        assert!(!is_given_alt_ways(true, false, None, false, 0b101));
        assert!(!is_given_alt_ways(
            true,
            true,
            Some(cast::Asked::Mode),
            false,
            0b101
        ));
    }
}
