//! `gx-scenario::run::engine::ext::cr2_objects`: the `objects` lane's expectations,
//! setup words and verbs on the engine: the `play` verb (CR 116.2a, 305.1,
//! 701.18; `play @h up` turns a face-down card up, CR 116.2b, 708.7, `play @h up mana` a cloaked card with morph by its mana cost, CR 701.58c, and `play @h suspend` suspends a card from hand, CR 116.2f, 702.62a) and facts about the object a card is now (CR 400.7).

use super::super::mutant::Mutation;
use super::super::verbs::{Answer, Kind};
use super::super::{Bound, Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, Expect, ExtFact, Verb};
use crate::run::Refusal;
use gx_core::control::land;
use gx_core::legal::operand::{self, decode};
use gx_core::legal::{class, code};
use gx_prog::op::Opcode;
use gx_state::store::ObjRef;
use gx_state::zone;

/// `objects`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    if matches!(f.word, "playable" | "not-playable") {
        return observe_playable(g, f.word == "playable", &f.args);
    }
    match (f.word, f.args.as_slice()) {
        ("graveyard-order", [Arg::Seat(s), rest @ ..]) => {
            let want: Vec<Option<usize>> = rest
                .iter()
                .map(|a| {
                    if let Arg::Handle(h) = a {
                        g.follow(h)
                    } else {
                        None
                    }
                })
                .collect();
            let r = g.g.regions();
            let seg = zone::segment(r.order, r.zones, r.index, zone::graveyard(usize::from(s.0)));
            let got: Vec<usize> = seg
                .iter()
                .take(want.len())
                .map(|&x| usize::from(x))
                .collect();
            let ok = got.len() == want.len() && got.iter().zip(&want).all(|(a, b)| Some(*a) == *b);
            verdict(ok, format!("graveyard slots {got:?}"))
        }
        ("lands-played", [Arg::Seat(s), Arg::Int(n)]) => {
            let got =
                g.g.regions()
                    .seats
                    .get(usize::from(s.0))
                    .map_or(0, |x| i64::from(x.lands_played));
            verdict(got == *n, format!("lands played {got}"))
        }
        ("now-tapped" | "now-untapped", [Arg::Handle(h)]) => {
            let want = f.word == "now-tapped";
            g.now(h, |g, t| {
                if want {
                    g.observe(&Expect::Tapped(t))
                } else {
                    g.observe(&Expect::Untapped(t))
                }
            })
        }
        ("new-object", [Arg::Handle(h)]) => {
            let Some((b, si)) = g.bound(h).zip(g.follow(h)) else {
                return Observed::Differs("the card is in no zone".into());
            };
            let obj = ObjRef {
                slot: si as u16,
                incarnation: g.g.regions().slots[si].incarnation,
            };
            g.handles.insert(h.clone(), Bound { obj, card: b.card });
            Observed::Holds
        }
        ("stack-source", [Arg::Int(n), Arg::Handle(h)]) => g.stack_source(*n as usize, h),
        ("stack", [Arg::Int(want)]) => g.stack_count(*want),
        ("same-move-batch", rest) if !rest.is_empty() => same_move_batch(g, rest),
        ("now-counter", [Arg::Handle(h), Arg::Word(k), Arg::Int(n)]) => {
            let (k, n) = (k.clone(), u32::try_from(*n).unwrap_or(u32::MAX));
            g.now(h, |g, t| g.observe(&Expect::Counter(t, k, n)))
        }
        _ => Observed::Unknown,
    }
}

fn same_move_batch<G: Layout>(g: &mut Game<G>, rest: &[Arg]) -> Observed {
    let mut got = Vec::with_capacity(rest.len());
    for a in rest {
        let Arg::Handle(h) = a else {
            return Observed::Unknown;
        };
        let Some(si) = g.follow(h) else {
            return Observed::Differs(format!("@{h} is in no zone"));
        };
        let Some(batch) = g.log.last_move_batch(si as u16) else {
            return Observed::Differs(format!("@{h} has no zone move"));
        };
        got.push((h.as_str(), batch));
    }
    let first = got[0].1;
    verdict(
        got.iter().all(|&(_, b)| b == first),
        format!("move batches {got:?}"),
    )
}

fn verdict(ok: bool, got: String) -> Observed {
    if ok {
        Observed::Holds
    } else {
        Observed::Differs(got)
    }
}

fn observe_playable<G: Layout>(g: &mut Game<G>, want: bool, args: &[Arg]) -> Observed {
    match args {
        [Arg::Handle(h)] => g.playable(h, land::action::PLAY_LAND as u8, want),
        [Arg::Handle(h), Arg::Word(w), Arg::Int(n)] if w == "face" => match u8::try_from(*n) {
            Ok(face) => g.playable(h, face, want),
            Err(_) => Observed::Differs(format!("face {n}")),
        },
        // CR 601.3: with use N of the permissions that cover it, counted from 0.
        [Arg::Handle(h), Arg::Word(w), Arg::Int(n @ 1..=31)] if w == "use" => {
            // An encoded action, a search edge and the wire read the use from the decoded action.
            let act = land::with_use(0, *n as u8);
            match decode(code(class::SPECIAL, land::operand(0, act))) {
                operand::Action::PlayLand { permit, .. } if i64::from(permit) == *n => {
                    g.playable(h, act, want)
                }
                a => Observed::Differs(format!("told as {a:?}")),
            }
        }
        [Arg::Handle(h), Arg::Word(w)] if w == "up" => {
            g.playable(h, land::action::TURN_FACE_UP as u8, want)
        }
        [Arg::Handle(h), Arg::Word(w)] if w == "suspend" => {
            g.playable(h, land::action::SUSPEND as u8, want)
        }
        [Arg::Handle(h), Arg::Word(w)] if w == "foretell" => {
            g.playable(h, land::action::FORETELL as u8, want)
        }
        [Arg::Handle(h), Arg::Word(w)] if w == "plot" => {
            g.playable(h, land::action::PLOT as u8, want)
        }
        [Arg::Handle(h), Arg::Word(w)] if on_field(w).is_some() => {
            g.playable(h, on_field(w).unwrap_or(0) as u8, want)
        }
        [Arg::Handle(h), Arg::Word(w), Arg::Word(m)] if w == "up" && m == "mana" => {
            g.playable(h, land::action::TURN_FACE_UP_BY_MANA as u8, want)
        }
        _ => Observed::Unknown,
    }
}

impl<G: Layout> Game<G> {
    /// `stack`: total objects on the stack across all seats (CR 405.1), without one that has
    /// ceased to exist and only runs its text to the end (CR 608.2m, 800.4a).
    fn stack_count(&mut self, want: i64) -> Observed {
        let r = self.g.regions();
        let left = zone::left_seats(&r.header.seat_fields);
        let got = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
            .iter()
            .filter(|&&i| !zone::ceased(&r.slots[usize::from(i)], r.n, left))
            .count();
        verdict(i64::try_from(got) == Ok(want), format!("stack {got}"))
    }

    /// `stack-source`: the stack object `depth` below the top is an ability
    /// whose source is the object the handle's card is now (CR 113.7, 603.7e).
    fn stack_source(&mut self, depth: usize, h: &str) -> Observed {
        let Some(want) = self.follow(h) else {
            return Observed::Differs("the card is in no zone".into());
        };
        let r = self.g.regions();
        let seg = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
        let Some(&top) = seg.get(depth) else {
            return Observed::Differs("the stack is not that deep".into());
        };
        let src = r.slots[usize::from(top)].stack_source;
        if src == 0 {
            return Observed::Differs("a spell, not an ability".into());
        }
        if src == gx_state::event::emit::SOURCELESS {
            return Observed::Differs("an ability with no source".into());
        }
        let got = usize::from(ObjRef::from_u32(src).slot);
        verdict(got == want, format!("source slot {got}, wanted {want}"))
    }

    /// `playable` or `not-playable`: whether the pending decision lists
    /// playing the handle's card from hand as a land with `face` up (CR 305.1,
    /// 712.9). Under [`Mutation::PlayableAnyTime`] the list is the wrong
    /// engine's: any land card in its owner's hand, whatever the timing, stack
    /// or count.
    fn playable(&mut self, h: &str, face: u8, want: bool) -> Observed {
        let Some(si) = self.follow(h) else {
            return Observed::Differs("no live object".into());
        };
        let mut listed = match self.listed(code(class::SPECIAL, land::operand(si as u16, face))) {
            Ok(l) => l,
            Err(_) => return Observed::Broken("playable: the list failed".into()),
        };
        if self.mutation == Mutation::PlayableAnyTime {
            let s = self.g.regions().slots[si];
            listed = (0..self.seats).any(|p| s.zone == zone::hand(usize::from(p)));
        }
        let up = [
            land::action::TURN_FACE_UP,
            land::action::TURN_FACE_UP_BY_MANA,
        ];
        if up.contains(&u32::from(face)) && self.turn_up_blocked() {
            listed = false;
        }
        verdict(listed == want, format!("playable {listed}"))
    }

    /// Under [`Mutation::TurnUpNeedsEmptyStack`] with a card on the stack: the
    /// wrong engine lists no turn-up (CR 116.2b).
    fn turn_up_blocked(&mut self) -> bool {
        let stack = zone::stack(self.n());
        self.mutation == Mutation::TurnUpNeedsEmptyStack
            && self.g.regions().slots.iter().any(|s| s.zone == stack)
    }

    /// Runs `f` with a temporary handle bound to the object the card of
    /// `h` is now, wherever it went (CR 400.7: `follow` finds the card).
    pub(in crate::run::engine) fn now(
        &mut self,
        h: &str,
        f: impl FnOnce(&mut Self, String) -> Observed,
    ) -> Observed {
        let (Some(b), Some(si)) = (self.bound(h), self.follow(h)) else {
            return Observed::Differs("the card is in no zone".into());
        };
        let obj = ObjRef {
            slot: si as u16,
            incarnation: self.g.regions().slots[si].incarnation,
        };
        let tmp = format!("now#{h}");
        self.handles
            .insert(tmp.clone(), Bound { obj, card: b.card });
        let r = f(self, tmp.clone());
        self.handles.remove(&tmp);
        r
    }
}

/// `objects`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(
    _g: &mut Game<G>,
    f: &ExtFact,
) -> Result<(), Refusal> {
    Err(refused(format!("no objects setup word {:?} yet", f.word)))
}

/// The answers `objects` gives the verb `a`: `play @h [face N]` is playing a
/// land from hand with that face up (CR 116.2a, 305.1, 712.9) or casting the
/// card as a spell (CR 701.18b), whichever the pending decision lists for it.
pub(in crate::run::engine) fn answers<G: Layout>(
    g: &mut Game<G>,
    a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    if a.verb != Verb::Play {
        return None;
    }
    Some(play(g, a))
}

/// The special-action kind of a word for an action on a permanent: `unlock-left`, `unlock-right` or
/// `end-effect` (CR 116.2m, 116.2c).
fn on_field(w: &str) -> Option<u32> {
    match w {
        "unlock-left" => Some(land::action::UNLOCK_LEFT),
        "unlock-right" => Some(land::action::UNLOCK_RIGHT),
        "end-effect" => Some(land::action::END_EFFECT),
        _ => None,
    }
}

/// `play @h up`: the special action that turns the face-down card up (CR 116.2b,
/// 708.7), or a refusal when the pending decision does not list it.
fn turn_up<G: Layout>(g: &mut Game<G>, h: &str, kind: u32) -> Result<Vec<Answer>, Refusal> {
    // A handle follows its card onto the battlefield (a cloaked card included).
    let slot = g.slot_of(h)?;
    let want = code(class::SPECIAL, land::operand(slot as u16, kind as u8));
    if g.turn_up_blocked() || !g.listed(want)? {
        return Err(refused(format!("@{h} cannot be turned up")));
    }
    Ok(vec![Answer {
        want,
        alt: None,
        kind: Kind::Verb,
    }])
}

fn play<G: Layout>(g: &mut Game<G>, a: &Action) -> Result<Vec<Answer>, Refusal> {
    let args = match a.args.as_slice() {
        [rest @ .., Arg::Word(w)] if w == "hold-mana" => rest,
        all => all,
    };
    let (h, face) = match args {
        [Arg::Handle(h), Arg::Word(w)] if w == "up" => {
            return turn_up(g, h, land::action::TURN_FACE_UP);
        }
        [Arg::Handle(h), Arg::Word(w), Arg::Word(m)] if w == "up" && m == "mana" => {
            return turn_up(g, h, land::action::TURN_FACE_UP_BY_MANA);
        }
        // CR 116.2f, 702.62a: `play @h suspend` exiles it with its time counters.
        [Arg::Handle(h), Arg::Word(w)] if w == "suspend" => {
            return turn_up(g, h, land::action::SUSPEND);
        }
        // CR 116.2h, 702.143a: `play @h foretell` exiles it face down.
        [Arg::Handle(h), Arg::Word(w)] if w == "foretell" => {
            return turn_up(g, h, land::action::FORETELL);
        }
        // CR 116.2k, 702.170a: `play @h plot` exiles it face up.
        [Arg::Handle(h), Arg::Word(w)] if w == "plot" => {
            return turn_up(g, h, land::action::PLOT);
        }
        // CR 116.2m, 709.5e: `play @h unlock-left|unlock-right` pays a Room's locked half.
        [Arg::Handle(h), Arg::Word(w)] if on_field(w).is_some() => {
            return turn_up(g, h, on_field(w).unwrap_or(0));
        }
        [Arg::Handle(h)] => (h, land::action::PLAY_LAND as u8),
        // The front is `PLAY_LAND`, the back `PLAY_BACK`.
        [Arg::Handle(h), Arg::Word(w), Arg::Int(n @ (0 | 1))] if w == "face" => (h, *n as u8),
        // CR 601.3: the player says which permission the play uses up.
        [Arg::Handle(h), Arg::Word(w), Arg::Int(n @ 1..=31)] if w == "use" => {
            (h, land::with_use(0, *n as u8))
        }
        _ => return Err(refused("play @h [face 0|1] or play @h use N")),
    };
    // A land on an adventure in exile is played from there (CR 716.3d), a
    // milled one from its graveyard (CR 305.1).
    let slot = g.slot_of_card(h)?;
    let special = code(class::SPECIAL, land::operand(slot as u16, face));
    let as_land = g.mutation == Mutation::PlayAlwaysLand || g.listed(special)?;
    if !as_land {
        return g.cast_answers(&Action {
            verb: Verb::Cast,
            ..a.clone()
        });
    }
    let mut out = vec![Answer {
        want: special,
        alt: None,
        kind: Kind::Verb,
    }];
    if g.mutation == Mutation::PlayThenPass {
        // The wrong engine: priority passes at once after the land (CR 116.3).
        out.push(Answer {
            want: code(class::PASS, 0),
            alt: None,
            kind: Kind::Verb,
        });
    }
    Ok(out)
}

/// An `op ... WORD` operand word the `objects` lane accepts (`may` is the first):
/// `None` when the word is not `objects`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
