//! `gx-scenario::run::engine::ext::cr2_costs`: the `costs` lane's expectations,
//! setup words and verbs on the engine. Seams stub: every word is unknown,
//! every setup refused and no verb answered.

use super::super::verbs::{Answer, Kind};
use super::super::{Game, Layout, Observed, refused};
use crate::dsl::{Action, Arg, ExtFact, Verb};
use gx_core::legal::{class, code};
use gx_state::event::emit::cast_as;
use gx_prog::op::Opcode;
use crate::run::Refusal;
use gx_state::store::ObjRef;

/// `costs`'s expectation `f`, read from the game.
pub(in crate::run::engine) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match (f.word, f.args.as_slice()) {
        ("mana-value", [Arg::Handle(h), Arg::Int(want)]) => mana_value(g, h, *want),
        ("castable-yard" | "not-castable-yard", [Arg::Handle(h)]) => {
            yard_castable(g, h, f.word == "castable-yard")
        }
        ("castable-turn" | "not-castable-turn", [Arg::Handle(h)]) => {
            mode_castable(g, h, TURN, f.word == "castable-turn")
        }
        ("castable-impulse" | "not-castable-impulse", [Arg::Handle(h)]) => {
            mode_castable(g, h, IMPULSE, f.word == "castable-impulse")
        }
        ("castable-as" | "not-castable-as", [Arg::Handle(h), Arg::Word(w)]) => {
            if w == "converted" {
                converted_listed(g, h, f.word == "castable-as")
            } else {
                match permit_mode(w) {
                    Some((mode, face)) => cast_listed(g, h, (mode, face), f.word == "castable-as"),
                    None => Observed::Broken(format!("{}: no play permission named {w:?}", f.word)),
                }
            }
        }
        ("gift-promised" | "not-gift-promised", [Arg::Handle(h)]) => {
            gift_fact(g, h, f.word == "gift-promised")
        }
        ("gifted", [Arg::Handle(h), Arg::Seat(s)]) => gifted(g, h, s.0),
        _ => Observed::Unknown,
    }
}

/// Whether the pending decision lists casting the card the handle names from
/// its owner's graveyard by a permission at its own cost (mode [`YARD`],
/// CR 601.3).
fn yard_castable<G: Layout>(g: &mut Game<G>, h: &str, want: bool) -> Observed {
    mode_castable(g, h, YARD, want)
}

/// Whether the pending decision lists casting the card the handle names from
/// its owner's graveyard in the cast-as `mode` (CR 601.3, 702.34a).
fn mode_castable<G: Layout>(g: &mut Game<G>, h: &str, mode: u8, want: bool) -> Observed {
    let Some(si) = g.follow(h) else {
        return Observed::Differs("the card is in no zone".into());
    };
    let action = code(
        class::CAST,
        gx_core::control::cast::operand(si as u16, 0, mode),
    );
    match g.listed(action) {
        Ok(l) if l == want => Observed::Holds,
        Ok(l) => Observed::Differs(format!("castable from the graveyard {l}")),
        Err(e) => Observed::Broken(format!(
            "{}: the engine failed while observing: {e}",
            if want { "castable" } else { "not-castable" }
        )),
    }
}

/// The nibble under `FLASHBACK` of a cast with an escape, harmonize, mayhem or written flashback the card was given, as its printed
/// face, its face 1 (`-left`, `-other`) or its face 2 (`-right`)
/// (`gx_core::control::cast::origin::given::costed`, CR 113.10).
fn costed(w: &str) -> Option<(u8, u8)> {
    let (way, face) = [("-left", 1), ("-other", 1), ("-right", 2)]
        .into_iter()
        .find_map(|(end, f)| w.strip_suffix(end).map(|w| (w, f)))
        .unwrap_or((w, 0));
    let ways = [
        "escape",
        "escape-more",
        "harmonize",
        "mayhem",
        "written-flashback",
    ];
    let way = way.strip_prefix("given-")?;
    let i = ways.iter().position(|x| *x == way)?;
    Some((FLASHBACK, 1 + 3 * i as u8 + face))
}

/// The cast-as mode and face nibble of a static play permission's name
/// (`gx_core::control::cast::origin::{TOP, FREE_HAND, GRAVE_TYPE}`, CR 601.3,
/// 118.9, 205.2a): `top`, `free` or `grave-` and a permanent type.
fn permit_mode(w: &str) -> Option<(u8, u8)> {
    if let Some(at) = costed(w) {
        return Some(at);
    }
    match w {
        // CR 611.2c, 712.8b: the back face by a permission that grants a keyword.
        "top-granted-other" => return Some((TOP, 2)),
        // CR 205.2a, 709.3: a permanent type of another face, by its place among them.
        "grave-other-1" => return Some((GRAVE_TYPE, 5)),
        "grave-other-2" => return Some((GRAVE_TYPE, 6)),
        "grave-other-3" => return Some((GRAVE_TYPE, 7)),
        // CR 702.81a, 702.133a, 709.3: as the card's face 1, a left half or the other face of a card, or
        // its face 2 (`gx_core::control::cast::origin::{retrace, jumpstart}::OTHER`).
        // CR 601.3: by a permission of the card's own, at its own cost
        // (`gx_core::control::cast::origin::yard`).
        "yard" => return Some((YARD, 0)),
        // CR 702.37c, 702.168a: face down by the same, and with retrace.
        "yard-face-down" => return Some((cast_as::FACE_DOWN, 0)),
        // CR 708.4, 601.3: by a permission that is spent or has a cost (`top_permit::down::TURN_FACE`).
        "limited-face-down" => return Some((cast_as::FACE_DOWN, 8)),
        "retrace-face-down" => return Some((cast_as::FACE_DOWN, 14)),
        "retrace-left" | "retrace-other" => return Some((YARD, 7)),
        "retrace-right" => return Some((YARD, 8)),
        "jump-start-left" => return Some((YARD, 9)),
        "jump-start-right" => return Some((YARD, 10)),
        _ => {}
    }
    // CR 709.3, 716.3, 712.8b, 702.102a: the same as another face, by its place among the card's
    // options (`gx_core::control::cast::origin::top_permit::faces`): a half, the back face or the
    // inset (`other`), fused.
    for (end, i) in [("-left", 0), ("-right", 1), ("-other", 1), ("-fused", 2)] {
        let base = w.strip_suffix(end).filter(|b| !b.starts_with("given"));
        if let Some((mode, face)) = base.and_then(permit_mode) {
            let nibble = match mode {
                // `gx_core::control::cast::origin::faced::FREE`.
                IMPULSE => match face {
                    2 => 8 + i,
                    3 => 10 + i,
                    4 => 12 + i,
                    _ => 14 + i,
                },
                _ if face < 8 => 4 + i,
                _ => 10 + 2 * i + (face & 1),
            };
            return Some((mode, nibble));
        }
    }
    match w {
        "top" => Some((TOP, 0)),
        // CR 601.3b, 614.1c: the top cast by a permission with an entering rider
        // (`gx_core::control::cast::origin::top_permit::RIDER`).
        "top-rider" => Some((7, 0)),
        // CR 611.2c: the top cast of a permission that grants a keyword
        // (`gx_core::control::cast::origin::top_permit::GRANT_FACE`).
        "top-granted" => Some((TOP, 1)),
        "free" => Some((FREE_HAND, 0)),
        // CR 118.9, 601.3: a once-each-turn rule's cast for the mana cost
        // (face nibble 8) or for free (9; `top_permit::each_turn`).
        "grave-limited" => Some((GRAVE_TYPE, 8)),
        "grave-limited-free" => Some((GRAVE_TYPE, 9)),
        "top-limited" => Some((TOP, 8)),
        "top-limited-free" => Some((TOP, 9)),
        "hand-limited" => Some((FREE_HAND, 8)),
        "hand-limited-free" => Some((FREE_HAND, 9)),
        // CR 702.143a: a foretold card's cast from exile for its foretell cost.
        // (`gx_core::control::cast::origin::foretell::FACE`, face nibble 1).
        "foretold" => Some((IMPULSE, 1)),
        // CR 702.170d: a plotted card's free cast from exile
        // (`gx_core::control::cast::origin::plot::FACE`, face nibble 2).
        "plotted" => Some((IMPULSE, 2)),
        // CR 609.4b: a held permission's cast with mana of any type
        // (`gx_core::control::cast::origin::exile_permit::HELD_FACE`, face nibble 3).
        "held-any" => Some((IMPULSE, 3)),
        // CR 609.4b, 107.4c: the same for mana of any colour, which leaves {C}
        // (`exile_permit::HELD_FACE_COLOUR`, face nibble 4).
        "held-colour" => Some((IMPULSE, 4)),
        // CR 701.65a: an airbent card's cast for {2}
        // (`exile_permit::HELD_FACE_TWO`, face nibble 6).
        "airbent" => Some((IMPULSE, 6)),
        // CR 118.9: a permission's cast for a cost of its own rather than the mana cost
        // (`exile_permit::HELD_FACE_COST`, face nibble 7).
        "held-cost" => Some((IMPULSE, 7)),
        // CR 702.81a: a retrace card's cast from its owner's graveyard
        // (`gx_core::control::cast::origin::retrace::FACE`, face nibble 1).
        "retrace" => Some((YARD, 1)),
        // CR 702.133a: a jump-start card's cast from its owner's graveyard
        // (`gx_core::control::cast::origin::jumpstart::FACE`, face nibble 2).
        "jump-start" => Some((YARD, 2)),
        // CR 702.138a: an escape card's cast from its owner's graveyard
        // (`gx_core::control::cast::origin::escape::FACE`, face nibble 3).
        "escape" => Some((YARD, 3)),
        // CR 702.34a, 113.10: a cast with a flashback the card was given, or of a split card's
        // half with it (`gx_core::control::cast::origin::given::FACE`, face nibbles 4 to 6).
        "given-flashback" => Some((YARD, 4)),
        "given-flashback-left" => Some((YARD, 5)),
        "given-flashback-right" => Some((YARD, 6)),
        // CR 601.3, 118.9: a card's cast from its owner's graveyard for a cost of its own
        // (the same face nibble as escape's: the record decides which it is).
        "yard-cost" => Some((YARD, 3)),
        // CR 702.146a, 702.162a: a card with disturb or More Than Meets the Eye, cast transformed
        // (`gx_core::control::cast::origin::disturb`, face 1; limited = 8; grave-type = 9..=13).
        "disturb" | "converted" => Some((gx_state::event::emit::cast_as::TRANSFORMED, 1)),
        "converted-limited" => Some((gx_state::event::emit::cast_as::TRANSFORMED, 8)),
        // CR 702.180a: a card with harmonize, cast from its owner's graveyard for that cost.
        "harmonize" => Some((FLASHBACK, 0)),
        // CR 702.127a: the aftermath half of a split card, cast from its owner's graveyard.
        "aftermath" => Some((AFTERMATH, 2)),
        // CR 723.3c: the copy of a prepared permanent's prepare spell, named by
        // the permanent (`gx_core::control::cast::origin::prepared::FACE`, face nibble 5).
        "prepared" => Some((IMPULSE, PREPARED_FACE)),
        _ => {
            let t = ["artifact", "battle", "creature", "enchantment", "planeswalker"];
            if let Some(i) = t
                .iter()
                .position(|n| w.strip_prefix("converted-") == Some(n))
            {
                return Some((gx_state::event::emit::cast_as::TRANSFORMED, 9 + i as u8));
            }
            let i = t.iter().position(|n| w.strip_prefix("grave-") == Some(n))?;
            Some((GRAVE_TYPE, i as u8))
        }
    }
}

/// Face nibbles that a converted (`TRANSFORMED`) cast may carry across all permission kinds:
/// plain (1), limited once-each-turn (8), or per-type graveyard allowance (9..=13).
const CONVERTED_FACES: [u8; 7] = [1, 8, 9, 10, 11, 12, 13];

/// Whether the pending decision lists casting `h` converted under any permission nibble.
fn converted_listed<G: Layout>(g: &mut Game<G>, h: &str, want: bool) -> Observed {
    let Some(si) = g.follow(h) else {
        return Observed::Differs("the card is in no zone".into());
    };
    let mut any = false;
    for face in CONVERTED_FACES {
        let action = code(
            class::CAST,
            gx_core::control::cast::operand(si as u16, face, cast_as::TRANSFORMED),
        );
        match g.listed(action) {
            Ok(true) => {
                any = true;
                break;
            }
            Ok(false) => {}
            Err(e) => {
                return Observed::Broken(format!(
                    "castable-as: the engine failed while observing: {e}"
                ));
            }
        }
    }
    if any == want {
        Observed::Holds
    } else {
        Observed::Differs(format!("castable {any}"))
    }
}

/// Whether the pending decision lists casting the card in a play permission's
/// `mode` and type nibble (CR 601.3).
fn cast_listed<G: Layout>(g: &mut Game<G>, h: &str, (mode, face): (u8, u8), want: bool) -> Observed {
    let si = if (mode, face) == (IMPULSE, PREPARED_FACE) {
        match cast_slot(g, h, (mode, face)) {
            Ok(s) => s as usize,
            // No copy: the cast is not listed.
            Err(_) => return if want { Observed::Differs("no copy".into()) } else { Observed::Holds },
        }
    } else if let Some(si) = g.follow(h) {
        si
    } else {
        return Observed::Differs("the card is in no zone".into());
    };
    let action = code(
        class::CAST,
        gx_core::control::cast::operand(si as u16, face, mode),
    );
    match g.listed(action) {
        Ok(l) if l == want => Observed::Holds,
        Ok(l) => Observed::Differs(format!("castable {l}")),
        Err(e) => Observed::Broken(format!("castable-as: the engine failed while observing: {e}")),
    }
}

/// The facts word of the object the handle names now, wherever the card is.
fn word_of<G: Layout>(g: &mut Game<G>, h: &str) -> Option<u64> {
    let si = g.follow(h)?;
    let inc = g.g.regions().slots.get(si)?.incarnation;
    let obj = ObjRef {
        slot: si as u16,
        incarnation: inc,
    }
    .to_u32();
    Some(gx_core::facts::of(&mut *g.g, None, obj))
}

/// Whether the object's facts word has the gift promised bit (CR 702.174b).
fn gift_fact<G: Layout>(g: &mut Game<G>, h: &str, want: bool) -> Observed {
    let Some(w) = word_of(g, h) else {
        return Observed::Differs("the card is in no zone".into());
    };
    let got = gx_state::facts::get(w, gx_state::facts::GIFT) != 0;
    if got == want {
        Observed::Holds
    } else {
        Observed::Differs(format!("gift promised {got}"))
    }
}

/// The seat the object's `ref_seat` names, less 1 (`SEAT_NONE` when none).
fn gifted<G: Layout>(g: &mut Game<G>, h: &str, seat: u8) -> Observed {
    let Some(w) = word_of(g, h) else {
        return Observed::Differs("the card is in no zone".into());
    };
    match gx_state::facts::get(w, gx_state::facts::REF_SEAT) {
        0 => Observed::Differs("no gifted seat".into()),
        s => {
            let got = (s - 1) as u8;
            if got == seat {
                Observed::Holds
            } else {
                Observed::Differs(format!("gifted p{}", got + 1))
            }
        }
    }
}

/// The mana value `chars` gives the card wherever it is now (CR 202.3).
fn mana_value<G: Layout>(g: &mut Game<G>, h: &str, want: i64) -> Observed {
    use gx_view::derive::Buffer;
    let Some(si) = g.follow(h) else {
        return Observed::Differs("the card is in no zone".into());
    };
    if gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).is_err() {
        return Observed::Broken("mana value: chars failed".into());
    }
    let v = g.d.view();
    match gx_view::chars::get(&v, si) {
        Some(e) if i64::from(e.mana_value) == want => Observed::Holds,
        Some(e) => Observed::Differs(format!("mana value {}", e.mana_value)),
        None => Observed::Broken("mana value: no chars entry".into()),
    }
}

/// `costs`'s setup word `f`, applied to the game.
pub(in crate::run::engine) fn setup<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Result<(), Refusal> {
    match (f.word, f.args.as_slice()) {
        // The game option of automatic payment (the seat header's bit, 05 "Automatic payment").
        ("autopay", []) => {
            g.set_autopay(true);
            Ok(())
        }
        _ => Err(refused(format!("no costs setup word {:?} yet", f.word))),
    }
}

/// The cast-as mode of a spell cast with its alternative cost from the
/// graveyard (`gx_core::control::cast::origin::FLASHBACK`, CR 702.34a, 118.9).
const FLASHBACK: u8 = 8;

/// The cast-as mode of a spell cast from the graveyard by a permission at its
/// own cost (`gx_core::control::cast::origin::YARD`, CR 601.3).
const YARD: u8 = 9;
/// The cast mode of an aftermath half (`gx_core::control::cast::origin::AFTERMATH`).
const AFTERMATH: u8 = 11;

/// The cast-as modes of the static play permissions
/// (`gx_core::control::cast::origin::{TOP, FREE_HAND, GRAVE_TYPE}`, CR 601.3,
/// 118.9): the top of the library, the hand for free, the graveyard by type.
const TOP: u8 = 13;
const FREE_HAND: u8 = 14;
const GRAVE_TYPE: u8 = 15;

/// The cast-as mode of a spell cast from the graveyard by a permission a
/// resolving ability granted until the turn ends
/// (`gx_core::control::cast::origin::TURN`, CR 601.3).
const TURN: u8 = 10;

/// The cast-as mode of a spell cast from exile by the permission an impulse
/// exile left its card (`gx_core::control::cast::origin::EXILE_PERMIT`,
/// CR 601.2).
const IMPULSE: u8 = 12;

/// The face nibble of the prepared copy's cast under the impulse mode.
const PREPARED_FACE: u8 = 5;

/// The slot a cast of `way`, a mode and a face nibble, names for the handle `h`: for the prepared copy
/// (CR 723.3c) the handle names the permanent and the cast the copy in exile.
fn cast_slot<G: Layout>(g: &mut Game<G>, h: &str, way: (u8, u8)) -> Result<u32, Refusal> {
    if way != (IMPULSE, PREPARED_FACE) {
        return g.slot_of_card(h);
    }
    let perm = g.slot_of(h)?;
    let inc = g.g.regions().slots.get(perm as usize).map_or(0, |s| s.incarnation);
    let obj = ObjRef {
        slot: perm as u16,
        incarnation: inc,
    };
    gx_core::control::sba::prepared_copy_slot(&mut *g.g, obj)
        .map(u32::from)
        .ok_or_else(|| refused(format!("@{h} has no prepare-spell copy")))
}

/// The answers `costs` gives the verb `a`: `cast @h as flashback|yard|turn|impulse [x N]
/// [target SEAT|@h]... [pay @h [N]]...`, the cast by the permission the card
/// has from its owner's graveyard (CR 118.9, 601.2b, 601.3); `None` for every
/// other verb.
pub(in crate::run::engine) fn answers<G: Layout>(
    g: &mut Game<G>,
    a: &Action,
) -> Option<Result<Vec<Answer>, Refusal>> {
    if a.verb != Verb::Cast {
        return None;
    }
    let [Arg::Handle(h), Arg::Word(as_), Arg::Word(how), rest @ ..] = a.args.as_slice() else {
        return None;
    };
    if as_ != "as" {
        return None;
    }
    let (mode, face) = match how.as_str() {
        "flashback" => (FLASHBACK, 0),
        "yard" => (YARD, 0),
        "turn" => (TURN, 0),
        "impulse" => (IMPULSE, 0),
        "converted" => {
            let picked = g.follow(h).and_then(|si| {
                CONVERTED_FACES.into_iter().find(|&f| {
                    let action = code(
                        class::CAST,
                        gx_core::control::cast::operand(si as u16, f, cast_as::TRANSFORMED),
                    );
                    g.listed(action).ok() == Some(true)
                })
            });
            (cast_as::TRANSFORMED, picked.unwrap_or(1))
        }
        w => permit_mode(w)?,
    };
    Some(cast_mode(g, h, how, (mode, face), rest))
}

fn cast_mode<G: Layout>(
    g: &mut Game<G>,
    h: &str,
    how: &str,
    (mode, face): (u8, u8),
    rest: &[Arg],
) -> Result<Vec<Answer>, Refusal> {
    let slot = cast_slot(g, h, (mode, face))?;
    let cast = gx_core::control::cast::operand(slot as u16, face, mode);
    let mut out = vec![Answer {
        want: code(class::CAST, cast),
        alt: None,
        kind: Kind::Verb,
    }];
    let mut it = rest.iter().peekable();
    while let Some(k) = it.next() {
        let Arg::Word(w) = k else {
            return Err(refused(format!("cast as {how}: a key word, not {k:?}")));
        };
        let (kind, want) = match (w.as_str(), it.next()) {
            ("mode", Some(Arg::Int(n))) => (Kind::Announce, code(class::CHOOSE, *n as u32)),
            ("mode", Some(Arg::Word(d))) if d == "done" => (Kind::Announce, code(class::DONE, 0)),
            ("x", Some(Arg::Int(n))) => (Kind::Announce, code(class::CHOOSE, *n as u32)),
            ("target", Some(Arg::Seat(s))) => (Kind::Target, code(class::CHOOSE, u32::from(s.0))),
            ("target", Some(Arg::Handle(t))) => {
                (Kind::Target, code(class::CHOOSE, g.slot_of(t)? + 16))
            }
            ("pay", Some(Arg::Handle(p))) => {
                let i = match it.peek() {
                    Some(Arg::Int(n)) => u8::try_from(*n).unwrap_or(0),
                    _ => 0,
                };
                if matches!(it.peek(), Some(Arg::Int(_))) {
                    it.next();
                }
                let o = gx_core::control::activate::operand(g.slot_of(p)? as u16, i);
                (Kind::Pay, code(class::MANA, o))
            }
            (w, v) => return Err(refused(format!("cast as {how} {w} {v:?}"))),
        };
        out.push(Answer {
            want,
            alt: None,
            kind,
        });
    }
    Ok(out)
}

/// An `op ... WORD` operand word the `costs` lane accepts (`may` is the first):
/// `None` when the word is not `costs`'s, so the engine refuses it as before.
pub(in crate::run::engine) fn op_word<G: Layout>(
    _g: &mut Game<G>,
    _code: Opcode,
    _word: &str,
) -> Option<Result<(), Refusal>> {
    None
}
