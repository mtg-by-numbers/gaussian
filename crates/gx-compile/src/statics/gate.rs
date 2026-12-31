//! `gx-compile::statics::gate`: "as long as you control a [filter]" (CR
//! 611.3a, 109.4), a static gated on a count of permanents its controller
//! controls that pass a whole filter (`StaticCond::ControlsWhere`).
//!
//! The row keeps the `CONTROLS_AT_LEAST` code with an empty type mask, and the
//! compiled filter rides beside it ([`super::StaticRow::cond_filter`]): the
//! layer walk counts the battlefield permanents the static's controller
//! controls that pass it, so every dependency and refresh path the card-type
//! count takes serves this count too. The count visits every controller's
//! permanents and the filter picks them: "you", an opponent, or either (a
//! filter that names no controller is "you").
//!
//! The count is taken as the walk applies the static. That is the final
//! answer only when every characteristic the filter reads is final by then
//! (CR 613.1, 613.8): the gated static's parts must all sit in layer 6 or
//! later, and the filter may read card types, subtypes, colours, the
//! controller, the source ("another"), what the slot's base holds (a
//! token) and whether it is tapped (CR 110.5), never abilities, other
//! status, counters or a mark, and power or toughness only when every part
//! of the gated static is a rules-layer one (`Op::Rule`): the rules layer
//! applies after every other continuous effect (CR 613.11), so the walk's
//! power and toughness are final when the count is taken, and nothing the
//! rules part does feeds back into them (CR 613.4). A
//! gated static that writes a layer the filter reads (control, text, types,
//! colours) refuses `engine:static controls where layer`, and a filter past
//! those reads `engine:static controls where reads`.

use super::{Op, PartRow};
use crate::filter::{Refusal, Site, Subtypes};
use gx_ir::filter::{ColourAmong, Filter, Relation};
use gx_ir::statics::StaticCond;
use gx_prog::op::spec::chars_field::{self as cf, FieldMask};
use gx_prog::op::spec::facet as f;
use gx_prog::static_cond as cond;

/// The characteristics a gate filter may read: final after layer 5.
const CHARS: FieldMask = EARLY | cf::CHARS_TYPES | cf::CHARS_SUBTYPES | cf::CHARS_COLORS;

/// Those of them that no effect of layer 4 or later changes: a name, a mana value, who controls it
/// (CR 613.1a to 613.1c).
const EARLY: FieldMask = cf::CHARS_COPY | cf::CHARS_CONTROLLER | cf::CHARS_NAME;

/// The characteristics that are final besides [`CHARS`] when `parts` apply: a part of the rules layer
/// alone applies after every other effect, so it may ask for a size or a keyword (CR 613.11, 613.4, 613.1f).
fn last(parts: &[PartRow]) -> FieldMask {
    if parts.iter().all(|p| matches!(p.op, Op::Rule(_))) {
        cf::CHARS_PT | cf::CHARS_ABILITIES
    } else {
        0
    }
}

/// Whether every characteristic of `reads` is final when each of `parts` applies (CR 613.1, 613.8): any
/// of them in layer 6, those of [`EARLY`] alone where a part adds card types in layer 4.
fn settled(parts: &[PartRow], reads: FieldMask) -> bool {
    let types = |op| matches!(op, Op::AddTypes(_));
    (parts.iter()).all(|p| late(p.op) || types(p.op) && reads & !EARLY == 0)
}

/// Whether `op` applies in layer 6 or later (CR 613.1f, 613.4).
pub(super) fn late(op: Op) -> bool {
    !matches!(
        op,
        Op::Control
            | Op::MonarchControls
            | Op::SetName(_)
            | Op::AddTypes(_)
            | Op::SetTypes(_)
            | Op::RemoveTypes(_)
            | Op::RemoveSubtypes(_)
            | Op::AddColors(_)
            | Op::SetColors(_)
            | Op::AddSubtypes(_)
            | Op::SetSubtypes(_)
            | Op::AddChosenType
            | Op::SetChosenLand
            | Op::AddTypesLinked(_)
            | Op::SetCreatureTypes(_)
            | Op::ClearLandTypes
            | Op::Copy { .. }
    )
}

/// Whether `f` names a controller (CR 109.4) at any depth.
fn names_controller(f: &Filter) -> bool {
    match f {
        Filter::Controller(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(names_controller),
        Filter::Not(x) => names_controller(x),
        _ => false,
    }
}

/// Whether `f` asks at any depth for a sticker (CR 123.4), the one mark a count fills.
fn asks_for_stickers(f: &Filter) -> bool {
    match f {
        Filter::Stickered(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(asks_for_stickers),
        Filter::Not(x) => asks_for_stickers(x),
        _ => false,
    }
}

/// The mark a count fills for `f`: that of a sticker alone.
fn sticker_mark(f: &Filter) -> u16 {
    if asks_for_stickers(f) {
        gx_prog::filter::needs::MARK
    } else {
        0
    }
}

/// Whether `f` asks a host for the most common colour among all permanents (CR 105.1, 611.3a), a count of the
/// layer walk with a row of its own: the flag of that row's negation, or `None` for any other filter.
pub(super) fn host_colour(f: &Filter) -> Option<u8> {
    match f {
        Filter::SharesColourAmong(ColourAmong::MostCommonPermanents) => Some(0),
        Filter::Not(x) => host_colour(x).map(|not| not ^ cond::NOT),
        _ => None,
    }
}

/// The code and argument of a test `f` of the host (CR 303.4): of its own filter, or of the colours counted.
pub(super) fn host_test(f: &Filter) -> (u8, (u16, u8)) {
    host_colour(f).map_or((cond::HOST_MATCHES, (0, 0)), |not| {
        (cond::COLOURS_AMONG, (cond::OF_THE_HOST, not))
    })
}

/// Refuses a filter that compares colours with the most common one or with a creature you control:
/// only a resolving effect counts those, and the layer walk would never say yes (CR 105.2, 611.3a).
fn no_common_colour(f: &Filter, what: &str) -> Result<(), Refusal> {
    match f {
        Filter::SharesColourAmong(_) => Err(format!("engine:static {what} common colour")),
        Filter::SharesWithSet(..) | Filter::SharesWithOther(..) => {
            Err(format!("engine:static {what} shares with a set"))
        }
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().try_for_each(|x| no_common_colour(x, what)),
        Filter::Not(x) => no_common_colour(x, what),
        _ => Ok(()),
    }
}

/// The read a refused gate filter makes, as a suffix of the refusal: `" mark"`
/// (a damage mark, CR 120.3), `" choice"` (a value chosen as the source entered,
/// CR 614.12, 607.2), `" defender"` (the defending player or the combat's
/// defender, CR 506.3, 508.1b), `" history"` (a this-turn flag of the object,
/// CR 400.7, 508.6), `" characteristic"` (power, toughness or abilities, not
/// final in layer 6, CR 613.4), `" counters"`, `" status"`, `" context"` or `""`.
pub(super) fn read_kind(pf: &gx_prog::filter::Filter) -> &'static str {
    if pf.reads_mark() {
        " mark"
    } else if pf.reads_chosen() {
        " choice"
    } else if pf.reads_defending() || pf.reads_combat_defender() {
        " defender"
    } else if pf.reads_turn_history() {
        " history"
    } else if pf.chars_reads & !CHARS != 0 {
        " characteristic"
    } else if pf.reads_counters() {
        " counters"
    } else if pf.self_reads & !(f::ZONE | f::CHARS_BASE | f::CONTROLLER) != 0 {
        " status"
    } else if pf.ctx_reads & !(f::ZONE | f::CONTROLLER) != 0 {
        " context"
    } else {
        ""
    }
}

/// The facets a filter's this-turn history atoms read ([`f::DESIGNATION`], the
/// facts word the per-object flags live in), or `0` when it reads none (CR
/// 400.7, 120.3, 508.6). The view decides them in the layer walk and walks
/// again when a seat's tally facets move (`gx-view::ce::history`).
fn history_reads(pf: &gx_prog::filter::Filter) -> f::FacetSet {
    if pf.reads_turn_history() {
        f::DESIGNATION
    } else {
        0
    }
}

/// [`f::LINK`] of a filter that asks for a link row of the object it tests which the walk reads and
/// which wakes it as it is written (`gx-view::derive::dynamic`): the counters put on it this turn (CR
/// 122.6), its pair (CR 702.95b) the last turns it attacked in (CR 508.1) and the damage it has dealt (CR 120.2a). Else `0`.
fn link_reads(pf: &gx_prog::filter::Filter) -> f::FacetSet {
    if pf.reads_counters_put()
        || pf.reads_pair()
        || pf.last_attack().is_some()
        || pf.has_dealt() != 0
    {
        f::LINK
    } else {
        0
    }
}

/// Whether `pf` asks for a mark that nothing fills: a count fills that of a sticker alone, the walk only those of
/// [`link_reads`].
fn unread_mark(pf: &gx_prog::filter::Filter, counted: bool) -> bool {
    let sticker = pf.stickers() != 0 && !pf.reads_counters_put() && !pf.reads_pair();
    pf.reads_mark() && (counted && !sticker || crate::filter::sites::unwalked(pf).is_some())
}

/// What the filter of a count may read of the permanents it counts, beside their zone and
/// characteristics, and of its context. The walk counts again when a status moves while such a gate
/// is live (`gx-view` `ce::head::special::STATUS_SCOPE`; CR 110.5), when a counter comes or goes (CR
/// 122.1, `chars::seed::COUNT_READS`) and when any permanent is attached or comes off (CR 700.9): the
/// gate's source is in every walk, and it reads the attachments as they are. The commander mark
/// never moves (CR 903.3). A sticker comes with a change the count is taken again for (CR 123.4).
fn counted_reads(pf: &gx_prog::filter::Filter) -> f::FacetSet {
    let worn = if pf.reads_worn() {
        f::ATTACH | f::CONTROLLER
    } else {
        0
    };
    // CR 301.5, 303.4: what a counted attachment is on, whose types and controller layer 6 finds final.
    let host = if pf.reads_host() {
        f::ATTACH | f::CONTROLLER | f::COMBAT | f::PHASING
    } else {
        0
    };
    let mark = if pf.reads_commander() {
        f::DESIGNATION
    } else {
        0
    };
    let sticker = if pf.stickers() != 0 { f::STICKERS } else { 0 };
    f::TAPPED | f::COUNTERS | worn | host | mark | sticker
}

/// The condition code and argument of a number of cards in exile, in the controller's library or hand, or
/// linked to the source, or of the colours of permanents; any other condition refuses.
pub(super) fn counted_cond(c: &StaticCond) -> Result<(u8, (u16, u8)), Refusal> {
    Ok(match *c {
        // CR 611.3a, 406.1: counted in the walk, by the filter beside the row ([`filter`]).
        StaticCond::ExileAtLeast { n, .. } => (cond::EXILE_AT_LEAST, (0, n)),
        // CR 607.2a, 205.2a: the types stand where a creature card has none.
        StaticCond::LinkedTypes { link, n: n @ 1.. } => {
            (cond::LINKED_CREATURE_CARD, (n.into(), link))
        }
        // CR 607.2a: the same row counts the cards themselves.
        StaticCond::LinkedAtLeast { link, n } => {
            let least = cond::CARDS_THEMSELVES | u16::from(n);
            (cond::LINKED_CREATURE_CARD, (least, link))
        }
        // CR 611.3a, 401.3: the number of cards in a library is known to all.
        // CR 611.3a, 106.4: read from the pool in the walk.
        StaticCond::UnspentAtLeast(n) => (cond::UNSPENT_AT_LEAST, (0, n)),
        StaticCond::LibraryAtLeast(n) => (cond::LIBRARY_AT_LEAST, (0, n)),
        StaticCond::LibraryTopMatches(_) => {
            (cond::LIBRARY_AT_LEAST, (cond::LIBRARY_TOP_MATCHES, 0))
        }
        // CR 611.3a, 402.1: the controller's hand is counted in the walk.
        StaticCond::HandAtLeast(n) => (cond::HAND_AT_LEAST, (0, n)),
        // CR 611.3a, 402.3: every player's hand is counted in the walk.
        StaticCond::MostCardsInHand => (cond::HAND_AT_LEAST, (cond::MORE_THAN_EACH_OPPONENT, 0)),
        // CR 611.3a, 105.1, 105.2: the colours are counted in the walk.
        StaticCond::MostCommonColour(c) => (cond::COLOURS_AMONG, (c as u16, 0)),
        StaticCond::ShareColour(_) => (cond::COLOURS_AMONG, (cond::SHARED_BY_ALL, 0)),
        _ => return Err("engine:static cards".into()),
    })
}

/// The compiled gate filter of a `ControlsWhere` static (`what` is
/// "controls where"), an `ExileAtLeast` one ("exile where", the cards there), a `ShareColour` one
/// ("colours of") or a `HostMatches` one ("host matches", the filter the host passes, CR 611.3a, 303.4) whose parts are `parts`, or its
/// refusal `engine:static <what> layer` or `engine:static <what> reads` (CR 109.4, 613.8).
pub(super) fn filter(
    filter: &Filter,
    parts: &[PartRow],
    st: &Subtypes,
    what: &str,
) -> Result<gx_prog::filter::Filter, Refusal> {
    // The layer walk counts every controller's permanents and lets the filter
    // pick them, so a filter that names no controller is "yours" (CR 109.4).
    let yours;
    let filter = if what == "controls where" && !names_controller(filter) {
        yours = Filter::AllOf(vec![filter.clone(), Filter::Controller(Relation::You)]);
        &yours
    } else {
        filter
    };
    no_common_colour(filter, what)?;
    let counted = matches!(what, "controls where" | "exile where" | "colours of");
    let fills = match what {
        "controls where" => crate::filter::fills::GATE | sticker_mark(filter),
        "exile where" => crate::filter::fills::EXILE_GATE,
        "colours of" => crate::filter::fills::COUNTERS_THERE,
        // CR 122.1: the walk counts the counters of the host as they stand.
        _ => gx_prog::filter::needs::MARK | crate::filter::fills::COUNTERS_THERE,
    };
    let pf = crate::filter::compile_with(filter, Site::Static, st, fills)?;
    // A host is asked in layer 6 or later alone: which one it is can hang on its types (CR 301.5, 303.4).
    let reads = if counted { pf.chars_reads } else { CHARS };
    if !settled(parts, reads) {
        return Err(format!("engine:static {what} layer"));
    }
    let moves = match what {
        "controls where" => counted_reads(&pf),
        // CR 108.3: who owns a card never changes.
        "exile where" => f::OWNER,
        // CR 110.5, 506.4: the host's own status, which the walk reads again as it moves (`gx-view`
        // `ce::cond::reads_status`).
        "host matches" => {
            history_reads(&pf) | link_reads(&pf) | f::TAPPED | f::COMBAT | f::COUNTERS
        }
        _ => 0,
    };
    let reads_ok = !pf.reads_abilities_printed()
        && pf.chars_reads & !(CHARS | last(parts)) == 0
        && pf.self_reads & !(f::ZONE | f::CHARS_BASE | moves) == 0
        && !(counted && pf.reads_turn_history())
        && !pf.reads_combat_defender()
        && !pf.reads_defending()
        && pf.ctx_reads & !(f::ZONE | f::CONTROLLER | moves & f::ATTACH) == 0
        && !unread_mark(&pf, counted)
        && !(pf.reads_counters() && !counted && (pf.reads_host() || pf.reads_worn()));
    if !reads_ok {
        let kind = if counted { "" } else { read_kind(&pf) };
        return Err(format!("engine:static {what} reads{kind}"));
    }
    Ok(pf)
}

/// The compiled filter `f` of the permanents a static size counts (`gx_prog::count::of_it::FILTERED`,
/// CR 107.1a, 613.4c). The count is taken in layer 7, so what a [`filter`] may read is final, and so
/// is what is attached (CR 700.9). A filter that names no controller counts everybody's. One that asks
/// for a tapped permanent, a size or a keyword refuses `engine:static count filter reads`: the
/// questions a payment asks about sizes read those from the count word alone.
pub(in crate::statics) fn size(
    f: &Filter,
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    let what = "count filter";
    no_common_colour(f, what)?;
    let pf = crate::filter::compile_with(f, Site::Static, st, crate::filter::fills::SIZE)?;
    let worn = if pf.reads_worn() || pf.reads_attached() {
        f::ATTACH | f::CONTROLLER
    } else {
        0
    };
    if pf.chars_reads & !CHARS != 0
        || pf.self_reads & !(f::ZONE | f::CHARS_BASE | f::COUNTERS | worn) != 0
        || pf.ctx_reads & !(f::ZONE | f::CONTROLLER | worn & f::ATTACH) != 0
        || pf.reads_host()
        || pf.reads_turn_history()
        || pf.reads_combat_defender()
        || pf.reads_defending()
        || pf.reads_mark()
    {
        return Err(format!("engine:static {what} reads{}", read_kind(&pf)));
    }
    Ok(pf)
}

/// The compiled filter of a `SourceMatches` static, "as long as this has four
/// or more counters" (CR 611.3a, 122.1): the source's own counters, tapped
/// status, combat status and (when no part of the static writes a layer the
/// filter reads) its characteristics. A filter that reads a characteristic
/// needs every part in layer 6 or later and reads only [`CHARS`]
/// (`engine:static source matches layer` / `reads`, CR 613.1, 613.8); one that
/// reads damage dealt this turn or a choice refuses
/// `engine:static source matches reads`.
pub(super) fn source_filter(
    filter: &Filter,
    parts: &[PartRow],
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    let what = "source matches";
    no_common_colour(filter, what)?;
    let fills = crate::filter::fills::SCOPE | gx_prog::filter::needs::MARK;
    let pf = crate::filter::compile_with(filter, Site::Other, st, fills)?;
    let host_phase = if pf.reads_host() { f::PHASING } else { 0 };
    let status = link_reads(&pf)
        | f::TAPPED
        | f::COMBAT
        | f::COUNTERS
        | f::ATTACH
        | host_phase
        | history_reads(&pf);
    if crate::filter::sites::unwalked(&pf).is_some()
        || pf.chars_reads & !(CHARS | last(parts)) != 0
        || pf.self_reads & !(f::ZONE | f::CHARS_BASE | f::CONTROLLER | status) != 0
        || pf.ctx_reads & !(f::ZONE | f::CONTROLLER) != 0
        || pf.reads_chosen()
        || pf.reads_defending()
        || (pf.reads_defender() && !pf.reads_turn_history())
        || pf.reads_combat_defender()
    {
        return Err(format!("engine:static {what} reads{}", read_kind(&pf)));
    }
    if (pf.chars_reads != 0 || pf.reads_worn()) && !parts.iter().all(|p| late(p.op)) {
        return Err(format!("engine:static {what} layer"));
    }
    Ok(pf)
}

/// The condition code and argument of a `YardAtLeast` gate, "as long as `n` or
/// more [cards] are in your graveyard" (CR 611.3a, 404.1, 205.2a, 205.3): every
/// card (mask `0`), one card type, or a union of card types (a "permanent card",
/// an "instant and/or sorcery card") as a mask, which the view counts over the
/// cards of its controller's graveyard; or one subtype ("a Lesson card"), its
/// program id in the mask place under `YARD_SUBTYPE_AT_LEAST`. Any other filter
/// refuses `engine:static yard filter`.
pub(super) fn yard_cond(filter: &Filter, n: u8, st: &Subtypes) -> Result<(u8, (u16, u8)), Refusal> {
    let refuse = || -> Refusal { "engine:static yard filter".into() };
    let mask = match filter {
        Filter::Subtype(s) => return Ok((super::cond::YARD_SUBTYPE_AT_LEAST, (st.id(s)?, n))),
        Filter::Any => 0,
        &Filter::Type(t) => 1 << crate::filter::type_bit(t),
        Filter::AnyOf(fs) if !fs.is_empty() => fs.iter().try_fold(0u16, |m, f| match f {
            &Filter::Type(t) => Ok(m | 1 << crate::filter::type_bit(t)),
            _ => Err(refuse()),
        })?,
        _ => return Err(refuse()),
    };
    Ok((super::cond::YARD_AT_LEAST, (mask, n)))
}

/// The code and argument of "during <a step> of <whose turn>" (CR 500.1, 611.3a).
pub(super) fn step_window(
    step: gx_ir::ability::Step,
    turns: gx_ir::casting::Turns,
) -> (u8, (u16, u8)) {
    let whose = match turns {
        gx_ir::casting::Turns::Any => 0u16,
        gx_ir::casting::Turns::Yours => 1,
        gx_ir::casting::Turns::Opponents => 2,
    };
    let step = u16::from(crate::layout::parts::step_id(step));
    (cond::DURING_STEP, (step | (whose << 8), 0))
}

/// The code and argument of a count over permanents, whose filter rides beside the row (CR 109.4, 611.3a).
pub(super) fn among(c: &StaticCond) -> Result<(u8, (u16, u8)), Refusal> {
    Ok(match *c {
        StaticCond::ControlsWhere { n, .. } => (cond::CONTROLS_AT_LEAST, (0, n)),
        // CR 122.1: the counters on them, by the same row and filter.
        StaticCond::CountersAmong { n, .. } => {
            (cond::CONTROLS_AT_LEAST, (cond::COUNTERS_ON_THEM, n))
        }
        // CR 122.1: the kinds of counters among them, in their own row and filter.
        StaticCond::CounterKindsAmong { n, .. } => (cond::COUNTER_KINDS_AMONG, (0, n)),
        // CR 709.5: the unlocked doors of them, the same way.
        StaticCond::DoorsAmong { n, .. } => (cond::CONTROLS_AT_LEAST, (cond::DOORS_ON_THEM, n)),
        _ => return Err("engine:static condition".into()),
    })
}
