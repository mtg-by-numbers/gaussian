//! `gx-scenario::run::engine::oracle::lines`: which keyword abilities a card
//! prints on one line. The corpus numbers abilities by printed line (CR
//! 113.1), so "Flying, first strike" is one line and a keyword on its own
//! line is another; the lowered card keeps only the ability order, so the
//! grouping is read from the rules text's line breaks.

/// The keyword special action a face's printed line names, when it is one
/// (CR 116.2b, 116.2f, 116.2h, 116.2k, 702.37, 702.62a, 702.143a, 702.168,
/// 702.170a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Special {
    /// Cast face down for {3} (morph, megamorph or disguise, from hand).
    FaceDown,
    /// Turn a face-down permanent face up (morph, megamorph or disguise, on the battlefield).
    TurnUp,
    /// Exile from hand with time counters (suspend).
    Suspend,
    /// Exile from hand face down for {2} (foretell).
    Foretell,
    /// Exile from hand face up for its plot cost (plot).
    Plot,
    /// Pay for the end of an effect that lasts until then (CR 116.2c); no printed line names it.
    EndEffect,
    /// Pay a Room's locked first half to unlock it (CR 116.2m, 709.5e).
    UnlockLeft,
    /// Pay a Room's locked second half to unlock it (CR 116.2m, 709.5e).
    UnlockRight,
}

/// One printed line of a face: the activated-ability indices it compiled to
/// and the keyword special action it names, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Line {
    pub(super) rows: core::ops::Range<usize>,
    pub(super) special: Option<Special>,
}

/// The size of each group of keyword abilities that share a printed line, in
/// order, for a face whose `text` prints the keyword abilities `names`
/// (lowercase words, as the text spells them). Empty (each keyword its own
/// line) when the text's keyword lines do not account for exactly those
/// abilities.
pub(super) fn keyword_groups(text: &str, names: &[String]) -> Vec<usize> {
    let groups: Vec<usize> = text
        .lines()
        .filter_map(|l| keyword_line(l, names))
        .collect();
    if groups.iter().sum::<usize>() == names.len() {
        groups
    } else {
        Vec::new()
    }
}

/// The words of a keyword's name (`FirstStrike` is "first strike"), from its
/// debug form.
pub(super) fn keyword_name(debug: &str) -> String {
    let mut out = String::new();
    for ch in debug.chars().take_while(|c| c.is_alphabetic()) {
        if ch.is_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.extend(ch.to_lowercase());
    }
    out
}

/// The number of comma-separated keywords on `line` when it is a keyword
/// line: no reminder text, no cost colon and no closing full stop, and every
/// part opens with one of the face's keyword `names`.
fn keyword_line(line: &str, names: &[String]) -> Option<usize> {
    let mut plain = String::new();
    let mut depth = 0u32;
    for ch in line.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push(ch),
            _ => {}
        }
    }
    let plain = plain.trim();
    if plain.is_empty()
        || plain.contains(':')
        || plain.ends_with('.')
        || (plain.contains('\u{2014}') && plain.contains(','))
    {
        return None;
    }
    let parts: Vec<&str> = plain.split([',', ';']).map(str::trim).collect();
    let known = |p: &str| {
        names
            .iter()
            .any(|n| p.to_lowercase().starts_with(n.as_str()))
    };
    // "Protection from X and from Y" is one printed keyword with two
    // protection abilities (CR 702.16a).
    let extra: usize = parts
        .iter()
        .filter(|p| p.to_lowercase().starts_with("protection"))
        .map(|p| p.matches(" and from ").count())
        .sum();
    parts
        .iter()
        .all(|p| known(p))
        .then_some(parts.len() + extra)
}

/// The keyword special action `a` names, if it is one (CR 116.2b, 116.2f,
/// 116.2h, 116.2k). Face-down-cast keywords record [`Special::FaceDown`] here;
/// `printed_special` turns them into [`Special::TurnUp`] on a face-down
/// permanent on the battlefield.
fn special_of(a: &gx_front::ir::ability::Ability) -> Option<Special> {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::keyword::Keyword as K;
    let Ability::Keyword(k) = a else {
        return None;
    };
    Some(match k {
        K::Morph(_) | K::Megamorph(_) | K::Disguise(_) => Special::FaceDown,
        K::Suspend(_, _) => Special::Suspend,
        K::Foretell(_) => Special::Foretell,
        K::Plot(_) => Special::Plot,
        _ => return None,
    })
}

/// The printed lines of face `c`, each the activated rows it compiled to
/// (`rows`, one per `c.abilities` entry) and any keyword special action on
/// that line. A colour indicator and the commander permission print no ability
/// line; keywords that share a text line share one (`groups`, in order; none
/// means one line each); an entry replacement counts one per clause it holds
/// (`entry_lines`). A Class's level bar prints before the first ability of its
/// level (`bars`: those abilities' indices); its row follows the activated rows
/// of the abilities (CR 717.2a).
pub(super) fn printed_lines(
    c: &gx_front::ir::card::Card,
    rows: &[core::ops::Range<usize>],
    groups: &[usize],
    bars: &[u16],
) -> Vec<Line> {
    use gx_front::ir::ability::Ability;
    let mut out: Vec<Line> = Vec::new();
    let (mut groups, mut skip) = (groups.iter(), 0usize);
    let base = rows.last().map_or(0, |r| r.end);
    let level_bars = leveler_bars(c);
    for (idx, (a, r)) in c.abilities.iter().zip(rows).enumerate() {
        if level_bars.contains(&idx) {
            out.push(Line {
                rows: 0..0,
                special: None,
            });
        }
        for (j, _) in bars
            .iter()
            .enumerate()
            .filter(|(_, b)| usize::from(**b) == idx)
        {
            out.push(Line {
                rows: base + j..base + j + 1,
                special: None,
            });
        }
        // One printed ability that compiled to two (bushido, graft, gift): the
        // second prints on the first's line.
        if idx > 0 && companion(&c.abilities[idx - 1], a) {
            // A keyword companion still takes its place in the keyword groups.
            if matches!(a, Ability::Keyword(_)) {
                next_group(&mut skip, &mut groups);
            }
            continue;
        }
        // A band's keyword grants that follow one another print on one line
        // ("Flying, trample"), as a keyword line does (`keyword_groups`).
        if idx > 0 && !level_bars.contains(&idx) && band_keywords(a, &c.abilities[idx - 1]) {
            continue;
        }
        let (lines, special) = match a {
            // Prototype is an inset of the frame (CR 719.2), not a line of text.
            Ability::ColourIndicator(_)
            | Ability::CanBeCommander
            | Ability::DeckCopies(_)
            | Ability::Prototype { .. } => continue,
            Ability::Keyword(_) if skip > 0 => {
                skip -= 1;
                if let Some(last) = out.last_mut()
                    && last.special.is_none()
                {
                    last.special = special_of(a);
                }
                continue;
            }
            Ability::Keyword(_) => {
                next_group(&mut skip, &mut groups);
                (1, special_of(a))
            }
            Ability::Enter(e) => (entry_lines(e), None),
            _ => (1, None),
        };
        out.extend(line_copies(a, r, special, lines));
    }
    out
}

/// `lines` numbered by the face's text where the text prints more or fewer lines
/// than the lowered card kept: two printed lines may lower to one ability (two
/// statics of the same objects), a deck rule prints a line, one line may lower to
/// two triggered abilities ("when X and when Y"), and a line that gives several
/// quoted abilities counts once for each (CR 113.1). The activated abilities keep
/// their order; without exactly as many activated lines in the text, or with a
/// special action to place, `lines` stands.
pub(super) fn by_text(text: &str, lines: Vec<Line>, triggers: usize) -> Vec<Line> {
    let mut printed: Vec<bool> = Vec::new();
    for l in text.lines() {
        let (plain, quoted) = unquoted(l);
        let plain = plain.trim();
        // A mode's bullet and a prototype inset (CR 719.2) take no number.
        let inset = plain.starts_with('\u{2022}') || plain.starts_with("Prototype ");
        if (plain.is_empty() && quoted == 0) || inset {
            continue;
        }
        printed.extend(core::iter::repeat_n(false, quoted.saturating_sub(1)));
        // Two permissions in one sentence are two abilities: to look at a card, and to cast it (CR 401.5).
        if plain.contains(" any time, and you may ") {
            printed.push(false);
        }
        printed.extend(core::iter::repeat_n(activated_line(plain), numbers(plain)));
    }
    let mut rows = lines.iter().map(|l| &l.rows).filter(|r| !r.is_empty());
    let activated = printed.iter().filter(|a| **a).count();
    // Fewer lines than the card kept counts only where one printed line gave
    // two triggered abilities: elsewhere one line may hold two abilities.
    let joined = triggers > text.lines().filter(|l| triggers_on(l)).count();
    // As many lines as the card kept, with no quoted ability among them, are still not its lines when it
    // took two statics for one and one ability for two.
    let kept = lines.iter().map(|l| !l.rows.is_empty());
    let same = printed.iter().copied().eq(kept);
    if printed.len() == lines.len() && (same || quotes(text) > 0)
        || (printed.len() < lines.len() && !joined)
        || activated != rows.clone().count()
        || lines.iter().any(|l| l.special.is_some())
    {
        return lines;
    }
    let row = |a: bool| if a { rows.next().cloned() } else { None };
    (printed.into_iter().map(row))
        .map(|r| Line {
            rows: r.unwrap_or(0..0),
            special: None,
        })
        .collect()
}

/// `lines` with each number that names nothing to activate read by paragraph
/// instead: the corpus counts the text's paragraphs, the lowered card may keep
/// two abilities for one ("enters tapped and doesn't untap", "enters or
/// attacks"), and a later ability then has a lower number. A number that
/// already names an ability keeps it. Nothing changes unless the text has
/// exactly one activated paragraph for each activated ability. A number past the
/// paragraphs is that of an ability the object was given.
pub(super) fn fill_by_paragraph(text: &str, lines: Vec<Line>) -> Vec<Line> {
    // A keyword special action has a paragraph too (CR 116.2), unless the card kept it another way.
    let filled = paragraphs(text, &lines, true).or_else(|| paragraphs(text, &lines, false));
    let Some(filled) = filled else {
        return lines;
    };
    let mut lines = lines;
    while lines.len() > filled.len()
        && (lines.last()).is_some_and(|l| l.rows.is_empty() && l.special.is_none())
    {
        lines.pop();
    }
    for (line, named) in lines.iter_mut().zip(filled) {
        if let Some(l) = named
            && line.rows.is_empty()
            && line.special.is_none()
        {
            *line = l;
        }
    }
    lines
}

/// What each paragraph of `text` names of what `lines` hold, `None` for a paragraph with nothing to
/// activate; `None` when the two do not have as many. `specials`: count the keyword special actions.
fn paragraphs(text: &str, lines: &[Line], specials: bool) -> Option<Vec<Option<Line>>> {
    let mut rows: Vec<&Line> = Vec::new();
    for l in lines {
        if (!l.rows.is_empty() || (specials && l.special.is_some())) && rows.last() != Some(&l) {
            rows.push(l);
        }
    }
    let mut rows = rows.into_iter().cloned();
    let mut filled: Vec<Option<Line>> = Vec::new();
    for l in text.lines() {
        let (plain, quoted) = unquoted(l);
        let plain = plain.trim();
        let inset = plain.starts_with('\u{2022}') || plain.starts_with("Prototype ");
        if (plain.is_empty() && quoted == 0) || inset {
            continue;
        }
        filled.extend(core::iter::repeat_n(None, quoted.saturating_sub(1)));
        for _ in 0..numbers(plain) {
            let named = activated_line(plain) || (specials && special_line(plain));
            filled.push(if named { Some(rows.next()?) } else { None });
        }
    }
    rows.next().is_none().then_some(filled)
}

/// Whether the printed line `plain` is a keyword special action's (CR 116.2b, 116.2f, 116.2h, 116.2k).
fn special_line(plain: &str) -> bool {
    const WORDS: [&str; 6] = [
        "Morph",
        "Megamorph",
        "Disguise",
        "Suspend",
        "Foretell",
        "Plot",
    ];
    let first = plain.split([' ', '\u{2014}']).next();
    first.is_some_and(|w| w != plain && WORDS.contains(&w))
}

/// How many abilities the line `plain` is: reconfigure is attach, then unattach (CR 702.151a).
fn numbers(plain: &str) -> usize {
    1 + usize::from(plain.starts_with("Reconfigure "))
}

/// Whether `a` is a triggered ability.
pub(super) fn is_triggered(a: &gx_front::ir::ability::Ability) -> bool {
    matches!(a, gx_front::ir::ability::Ability::Triggered { .. })
}

/// Whether printed line `l` is a triggered ability's (CR 603.1), after any
/// ability word.
fn triggers_on(l: &str) -> bool {
    let l = l.split_once(" \u{2014} ").map_or(l, |(_, rest)| rest);
    ["When ", "Whenever ", "At "]
        .iter()
        .any(|w| l.starts_with(w))
}

/// Whether the printed line `plain` (no reminder, no quote) is an activated
/// ability: it prints a colon, or is a keyword that is one and prints none
/// (CR 702.6a, 702.29a, 702.29e, 702.67a, 702.84a, 702.122a, 702.151a, 702.171a, 702.184a).
fn activated_line(plain: &str) -> bool {
    plain.contains(':')
        || ACTIVATED_WORDS.iter().any(|w| plain.starts_with(w))
        || (plain.split_whitespace().next()).is_some_and(|w| w.ends_with("ycling"))
}

/// Keywords that are activated abilities and print no colon.
const ACTIVATED_WORDS: &[&str] = &[
    "Equip ",
    "Equip\u{2014}",
    "Fortify ",
    "Reconfigure ",
    "Basic landcycling ",
    "Crew ",
    "Saddle ",
    "Unearth ",
    "Unearth\u{2014}",
    "Station",
];

/// How many abilities `text` quotes.
pub(super) fn quotes(text: &str) -> usize {
    text.lines().map(|l| unquoted(l).1).sum()
}

/// `line` without its quoted abilities and its reminder text, and how many
/// quoted abilities it has.
fn unquoted(line: &str) -> (String, usize) {
    let (mut out, mut depth, mut quoted, mut count) = (String::new(), 0u32, false, 0);
    for ch in line.chars() {
        match ch {
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth = depth.saturating_sub(1),
            '"' if depth == 0 => {
                count += usize::from(!quoted);
                quoted = !quoted;
            }
            _ if depth == 0 && !quoted => out.push(ch),
            _ => {}
        }
    }
    (out, count)
}

/// How many ways there are to pay the part of `cost` that is paid in one way of several (CR 601.2b), each counted
/// as an ability of its own; `None` without one, or where every way is mana ("{3} or {B}") or every way is objects
/// that the case names ("sacrifice an artifact or discard a card").
fn ways_apart(cost: &gx_front::ir::cost::Cost) -> Option<usize> {
    use gx_front::ir::cost::{Cost, CostPart};
    let mana = |c: &Cost| (c.parts.iter()).all(|p| matches!(p, CostPart::Mana(_) | CostPart::Tap));
    let named = |p: &CostPart| matches!(p, CostPart::Sacrifice { .. } | CostPart::Discard { .. });
    let objects = |c: &Cost| c.parts.iter().all(named);
    cost.parts.iter().find_map(|p| match p {
        CostPart::OneOf(ways) if !ways.iter().all(mana) && !ways.iter().all(objects) => {
            Some(ways.len())
        }
        _ => None,
    })
}

/// The `lines` printed lines that ability `a` (compiled to rows `r`) fills.
/// Reconfigure is two abilities, attach then unattach (CR 702.151a): the text
/// names them as consecutive printed abilities, one row each.
fn line_copies(
    a: &gx_front::ir::ability::Ability,
    r: &core::ops::Range<usize>,
    special: Option<Special>,
    lines: usize,
) -> Vec<Line> {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::keyword::Keyword;
    if matches!(a, Ability::Keyword(Keyword::Reconfigure(_))) && r.len() == 2 {
        return vec![
            Line {
                rows: r.start..r.start + 1,
                special,
            },
            Line {
                rows: r.start + 1..r.end,
                special,
            },
        ];
    }
    if let Ability::Activated { cost, .. } | Ability::Keyword(Keyword::EquipWhere { cost, .. }) = a
        && ways_apart(cost) == Some(r.len())
    {
        return (r.clone())
            .map(|i| Line {
                rows: i..i + 1,
                special,
            })
            .collect();
    }
    vec![
        Line {
            rows: r.clone(),
            special,
        };
        lines
    ]
}

/// A keyword ability's place in the text's keyword groups: it opens a group
/// (`skip` more keywords share its line) or is one of those still to come.
fn next_group(skip: &mut usize, groups: &mut core::slice::Iter<'_, usize>) {
    if *skip > 0 {
        *skip -= 1;
    } else {
        *skip = groups.next().map_or(0, |g| g.saturating_sub(1));
    }
}

/// Whether `a` is the second ability one printed line compiled to, after `prev`
/// (CR 113.1): bushido's two triggers (CR 702.45a), graft's entry counters and
/// its enters trigger (CR 702.58a), and a permanent's gift with its enters
/// trigger (CR 702.174b); also a keyword that follows the row of its own
/// effect: kicker's casting option (CR 702.33a), cumulative upkeep's and
/// prowess's trigger (CR 702.24a, 702.108a), and the optional cost of squad and
/// offspring with its token copies (CR 702.157a, 702.175a). Fading and vanishing are their
/// entry counters and triggers ([`counts_down`]), and "cast or copy" one
/// trigger for each event ([`cast_or_copy`]).
fn companion(prev: &gx_front::ir::ability::Ability, a: &gx_front::ir::ability::Ability) -> bool {
    use gx_front::ir::ability::{Ability, Step, TriggerEvent};
    use gx_front::ir::casting::Casting;
    use gx_front::ir::effect::Effect;
    use gx_front::ir::filter::{Filter, ObjRef};
    use gx_front::ir::flow::Cond;
    use gx_front::ir::keyword::Keyword;
    let me = |f: &Filter| matches!(f, Filter::SameObject(ObjRef::Source));
    if counts_down(prev, a) || cast_or_copy(prev, a) {
        return true;
    }
    match (prev, a) {
        (
            Ability::Triggered {
                event: TriggerEvent::Blocks(x),
                body: b0,
            },
            Ability::Triggered {
                event: TriggerEvent::BecomesBlocked(y),
                body: b1,
            },
        )
        | (
            Ability::Triggered {
                event: TriggerEvent::BecomesBlocked(x),
                body: b0,
            },
            Ability::Triggered {
                event: TriggerEvent::Blocks(y),
                body: b1,
            },
        ) => me(x) && me(y) && b0 == b1,
        (Ability::Enter(e), Ability::Triggered { body, .. }) => {
            !e.counters.is_empty()
                && body
                    .effects
                    .iter()
                    .any(|f| matches!(f, Effect::MoveCounters { from: ObjRef::Source, .. }) || matches!(f, Effect::May(v) if v.iter().any(|g| matches!(g, Effect::MoveCounters { from: ObjRef::Source, .. }))))
        }
        (Ability::Casting(_), Ability::Keyword(Keyword::Kicker)) => true,
        // "Partner with" is a deck rule and a trigger (CR 702.124j).
        (Ability::Keyword(Keyword::PartnerWith(_)), Ability::Triggered { .. }) => true,
        (Ability::Casting(c), Ability::Triggered { body, .. }) => {
            matches!(**c, Casting::Kicker(_) | Casting::Multikicker(_))
                && matches!(
                    body.effects.as_slice(),
                    [Effect::Intervening(Cond::Kicked), Effect::CreateTokenCopies(_)]
                )
        }
        (
            Ability::Triggered {
                event: TriggerEvent::Step { step: Step::Upkeep, .. },
                ..
            },
            Ability::Keyword(Keyword::CumulativeUpkeep),
        )
        | (
            Ability::Triggered {
                event: TriggerEvent::Cast { .. },
                ..
            },
            Ability::Keyword(Keyword::Prowess),
        ) => true,
        (Ability::Keyword(Keyword::Gift), Ability::Triggered { body, .. }) => {
            matches!(body.effects.first(), Some(Effect::Intervening(Cond::GiftPromised)))
        }
        _ => false,
    }
}

/// Whether `a` follows `prev` inside fading (CR 702.32a) or vanishing (CR
/// 702.63a-b): the entry counters, the upkeep trigger that takes one off, and
/// vanishing's trigger on the last.
fn counts_down(prev: &gx_front::ir::ability::Ability, a: &gx_front::ir::ability::Ability) -> bool {
    use gx_front::ir::ability::{Ability, Step, TriggerEvent};
    use gx_front::ir::effect::{Counter, Effect};
    use gx_front::ir::filter::ObjRef;
    let takes = |a: &Ability| -> Option<Counter> {
        let Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::Upkeep, ..
            },
            body,
        } = a
        else {
            return None;
        };
        let effects = match body.effects.as_slice() {
            [Effect::If { then, .. }] => then.as_slice(),
            [Effect::Intervening(_), rest @ ..] => rest,
            _ => return None,
        };
        match effects {
            [Effect::RemoveCounters(_, c @ Counter::Time, _)] => Some(*c),
            [Effect::RemoveCounters(_, c @ Counter::Plain(i), _)] => {
                (gx_front::ir::effect::PLAIN_COUNTERS.get(usize::from(*i)) == Some(&"Fade"))
                    .then_some(*c)
            }
            _ => None,
        }
    };
    match (prev, a) {
        (Ability::Enter(e), _) => takes(a).is_some_and(|c| e.counters.iter().any(|x| x.0 == c)),
        (
            _,
            Ability::Triggered {
                event: TriggerEvent::LastCounterRemoved { counter, objects },
                ..
            },
        ) => {
            takes(prev) == Some(*counter)
                && matches!(
                    objects,
                    gx_front::ir::filter::Filter::SameObject(ObjRef::Source)
                )
        }
        _ => false,
    }
}

/// Whether `prev` and `a` are the two triggers of "you cast or copy" (CR
/// 601.2i, 707.10): one body, on a cast and on a copy.
fn cast_or_copy(prev: &gx_front::ir::ability::Ability, a: &gx_front::ir::ability::Ability) -> bool {
    use gx_front::ir::ability::{Ability, TriggerEvent};
    matches!(
        (prev, a),
        (
            Ability::Triggered {
                event: TriggerEvent::Cast { .. },
                body: b0,
            },
            Ability::Triggered {
                event: TriggerEvent::Copies { .. },
                body: b1,
            },
        ) if b0 == b1
    )
}

/// The ability indices a leveler's level bars print before (CR 702.87a, 711.1,
/// 711.2): each band's bar is a printed line of its own, and carries no
/// ability. A band starts where an ability's gate (the level range it holds
/// in) differs from the one before it; a card with no level up has none.
fn leveler_bars(c: &gx_front::ir::card::Card) -> Vec<usize> {
    use gx_front::ir::ability::{Ability, ActCond};
    use gx_front::ir::effect::{Counter, Effect};
    use gx_front::ir::filter::{Filter, ObjRef};
    use gx_front::ir::flow::Cond;
    use gx_front::ir::statics::StaticCond;
    let up = c.abilities.iter().any(|a| {
        matches!(a, Ability::Activated { body, .. }
            if matches!(body.effects.first(), Some(Effect::AddCounters { counter: Counter::Level, .. })))
    });
    if !up {
        return Vec::new();
    }
    let gate = |a: &Ability| -> Option<Filter> {
        match a {
            Ability::Static(s) => match &s.cond {
                Some(StaticCond::SourceMatches(f)) => Some((**f).clone()),
                _ => None,
            },
            Ability::Activated { limits, .. } => match &limits.cond {
                Some(ActCond::SourceMatches(f)) => Some(f.clone()),
                _ => None,
            },
            Ability::Triggered { body, .. } => match body.effects.first() {
                Some(Effect::Intervening(Cond::OnEvent(w))) => match &**w {
                    Cond::Is(ObjRef::Source, f) => Some(f.clone()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    };
    let mut out = Vec::new();
    let mut last: Option<Filter> = None;
    for (i, a) in c.abilities.iter().enumerate() {
        if let Some(g) = gate(a)
            && last.as_ref() != Some(&g)
        {
            out.push(i);
            last = Some(g);
        }
    }
    out
}

/// Whether `a` and `prev` are both keyword grants of one level band (the same
/// gate), which print on one line (CR 702.87a, 711.2).
fn band_keywords(
    a: &gx_front::ir::ability::Ability,
    prev: &gx_front::ir::ability::Ability,
) -> bool {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::change::Change;
    let grant = |x: &Ability| match x {
        Ability::Static(s) if s.cond.is_some() && !s.changes.is_empty() => s
            .changes
            .iter()
            .all(|c| matches!(c, Change::GrantKeyword(_)))
            .then(|| s.cond.clone()),
        _ => None,
    };
    matches!((grant(a), grant(prev)), (Some(x), Some(y)) if x == y)
}

/// How many abilities an entry replacement prints: one for "enters tapped"
/// (conditional or with a reveal), one for its counters, one per grant and
/// one for its "as it enters" choice (CR 614.1c, 614.12); at least one.
fn entry_lines(e: &gx_front::ir::enter::Entry) -> usize {
    let tapped = e.tapped || e.tapped_if.is_some() || e.price.is_some();
    let n = usize::from(tapped)
        + usize::from(!e.counters.is_empty())
        + e.grants.len()
        + usize::from(e.choose.is_some());
    n.max(1)
}

/// Whether `c` has something its controller may pay as it enters (CR 614.12a).
pub(super) fn priced(c: &gx_front::ir::card::Card) -> bool {
    use gx_front::ir::ability::Ability;
    (c.abilities.iter()).any(|a| matches!(a, Ability::Enter(e) if e.price.is_some()))
}

/// The subtypes named in "as this enters, you may reveal a ... card from your hand", whatever hangs
/// on it (CR 614.1c, 614.12); empty without such a line.
pub(super) fn shown_to_enter(text: &str) -> Vec<String> {
    let named = |line: &str| {
        let (_, rest) = line.split_once(" enters, you may reveal a")?;
        let (what, _) = rest.split_once(" card from your hand.")?;
        let what = what.strip_prefix('n').unwrap_or(what);
        let names = what.split(" or ").map(|w| w.trim().to_owned());
        (line.starts_with("As ") && !what.is_empty()).then(|| names.collect())
    };
    text.lines().find_map(named).unwrap_or_default()
}

/// What a card's text says of the choices it asks for as it resolves (CR 608.2d).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::run::engine) struct Asks {
    /// The words of the one list it has a player choose from, in the order in which the engine numbers them
    /// (`gx_front::lower::chosen`); empty for a text with no such list, or with two.
    pub(in crate::run::engine) words: Vec<&'static str>,
    /// It offers a number of cards ("may draw up to three cards"); "draws up to four cards" has the player say one.
    pub(in crate::run::engine) offers: bool,
    /// It adds mana of one of two colours for each of something, a colour asked for each mana.
    pub(in crate::run::engine) either_each: bool,
    /// It offers to forage (CR 701.61a).
    pub(in crate::run::engine) forages: bool,
}

/// The "may" bits of a face's rules text, reminder text left out (CR 207.2, 608.2d).
pub(in crate::run::engine) mod may {
    /// Somebody may do something, or "you" may stop it ("unless you").
    pub(in crate::run::engine) const ANY: u8 = 1;
    /// Somebody other than "you" may.
    pub(in crate::run::engine) const OTHER: u8 = 2;
    /// "Learn" (CR 701.48a).
    pub(in crate::run::engine) const LEARN: u8 = 4;
    /// Every "may" is said of the player a target names: the one it is, or its
    /// controller. No "you may" and no "each" or "any" player's.
    pub(in crate::run::engine) const TOLD: u8 = 8;

    /// Who a "may" is said of when the spell's target tells who that is.
    const NAMED: [&str; 3] = ["controller ", "that player ", "that opponent "];
    /// A further "may" of the same player.
    const AGAIN: [&str; 2] = ["they ", "and "];

    /// Reads the bits from `text`.
    pub(in crate::run::engine) fn bits(text: &str) -> u8 {
        let mut plain = String::new();
        let mut depth = 0u32;
        for c in text.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                _ if depth == 0 => plain.extend(c.to_lowercase()),
                _ => {}
            }
        }
        let mut out = 0;
        let word = |w: &str| w == "learn";
        if plain.split(|c: char| !c.is_alphabetic()).any(word) {
            out |= LEARN;
        }
        if plain.contains("unless you ") {
            out |= ANY;
        }
        let (mut named, mut rest) = (false, false);
        for (at, _) in plain.match_indices("may ") {
            out |= ANY;
            let before = &plain[..at];
            if !before.ends_with("you ") {
                out |= OTHER;
            }
            let said_of = |who: &&str| before.ends_with(*who);
            if NAMED.iter().any(said_of) {
                named = true;
            } else if !AGAIN.iter().any(said_of) {
                rest = true;
            }
        }
        if named && !rest {
            out |= TOLD;
        }
        out
    }
}

/// Reads [`Asks`] from `text`.
pub(super) fn asks(text: &str) -> Asks {
    Asks {
        words: listed(text),
        offers: text.contains("may draw up to"),
        either_each: either_each(text),
        forages: text.contains("you may forage"),
    }
}

/// [`Asks::either_each`] of `text`.
fn either_each(text: &str) -> bool {
    text.split(['.', '\n']).any(|s| {
        s.split_once(" for each ")
            .and_then(|(adds, _)| adds.split_once("dd {"))
            .is_some_and(|(_, m)| m.len() == "B} or {G}".len() && m.contains("} or {"))
    })
}

/// Parses an English `"a, b, ..., or z"` or `"a or b"` list of two or more distinct words from
/// `vocab`, returning each matched word in its canonical spelling.
fn word_list(phrase: &str, vocab: &[&'static str]) -> Option<Vec<&'static str>> {
    let clause = phrase.split(['.', '\n', ';', '—', ':']).next()?.trim();
    let (head, tail) = clause.split_once(" or ")?;
    let mut out = Vec::new();
    let mut push = |raw: &str| {
        let w = raw.trim();
        let canon = vocab.iter().copied().find(|v| v.eq_ignore_ascii_case(w))?;
        if out.contains(&canon) {
            return None;
        }
        out.push(canon);
        Some(())
    };
    for part in head.split(',') {
        let p = part.trim();
        if !p.is_empty() {
            push(p)?;
        }
    }
    push(tail)?;
    (out.len() >= 2).then_some(out)
}

/// [`Asks::words`] of `text`.
fn listed(text: &str) -> Vec<&'static str> {
    const COLOURS: [&str; 5] = ["white", "blue", "black", "red", "green"];
    const FIXED: [(&str, &[&str]); 6] = [
        ("hoose a card type", &gx_front::lower::chosen::CARD_TYPES),
        ("hoose odd or even", &gx_front::lower::chosen::PARITY),
        ("friend or foe", &["Friend", "Foe"]),
        (
            "hoose a basic land type",
            &gx_front::lower::chosen::BASIC_LANDS,
        ),
        (
            "basic land type of your choice",
            &gx_front::lower::chosen::BASIC_LANDS,
        ),
        (
            "hoose a permanent type",
            &gx_front::lower::chosen::PERMANENTS,
        ),
    ];
    let mut found: Vec<Vec<&'static str>> = FIXED
        .iter()
        .filter(|(ask, _)| text.contains(ask))
        .map(|(_, words)| words.to_vec())
        .collect();
    for (lead, vocab) in [
        ("votes for ", &COLOURS[..]),
        ("hoose ", &gx_front::lower::chosen::CARD_TYPES[..]),
        ("hoose ", &COLOURS[..]),
    ] {
        for (i, m) in text.match_indices(lead) {
            if let Some(words) = word_list(&text[i + m.len()..], vocab) {
                found.push(words);
            }
        }
    }
    match found.as_slice() {
        [only] => only.clone(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{asks, keyword_groups, keyword_name, listed, shown_to_enter};

    #[test]
    fn the_list_a_text_asks_from_is_read_from_its_words() {
        assert_eq!(listed("Choose odd or even. Exile them."), ["Odd", "Even"]);
        assert_eq!(
            listed("For each player, choose friend or foe."),
            ["Friend", "Foe"]
        );
        let land = "{T}: Target land becomes the basic land type of your choice.";
        assert_eq!(listed(land)[1], "Island");
        assert!(listed("Draw a card.").is_empty());
        let two = "Choose odd or even. Then choose a permanent type.";
        assert!(listed(two).is_empty());
        assert!(asks("Each player may draw up to two cards.").offers);
        assert!(!asks("That player draws up to three cards.").offers);
        assert_eq!(
            listed("Choose creature or land. Reveal it."),
            ["Creature", "Land"]
        );
        assert_eq!(
            listed("Choose artifact, creature, or enchantment."),
            ["Artifact", "Creature", "Enchantment"]
        );
        assert_eq!(
            listed("Each player votes for white, blue, or red."),
            ["white", "blue", "red"]
        );
        assert_eq!(
            listed("Each player votes for blue, black, red, or green."),
            ["blue", "black", "red", "green"]
        );
        assert!(listed("Each player votes for time or money.").is_empty());
        assert!(asks("Destroy each. Add {B} or {G} for each permanent destroyed.").either_each);
        assert!(!asks("{T}: Add {B} or {G}. Draw a card for each Elf.").either_each);
        assert!(!asks("Add {G} for each Elf.").either_each);
    }

    #[test]
    fn the_cards_a_land_may_be_shown_are_read_from_its_line() {
        let t = "As this land enters, you may reveal an Elf or Bear card from your hand. If you don't, this land enters tapped.\n{T}: Add {G}.";
        assert_eq!(shown_to_enter(t), ["Elf", "Bear"]);
        assert!(
            shown_to_enter("When this enters, you may reveal a card from your hand.").is_empty()
        );
        let either = "As this enters, you may reveal an Elf card from your hand. This land enters tapped unless you revealed an Elf card this way or you control an Elf.";
        assert_eq!(shown_to_enter(either), ["Elf"]);
        assert!(shown_to_enter("As this enters, you may reveal a card from your hand.").is_empty());
    }

    #[test]
    fn comma_lists_share_a_line_and_separate_lines_do_not() {
        let t = "Flash\nFlying, deathtouch (reminder, text.)\nWhen this enters, draw a card.\n{T}: Add {G}.";
        let n = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let kw = n(&["flash", "flying", "deathtouch"]);
        assert_eq!(keyword_groups(t, &kw), [1, 2]);
        assert!(keyword_groups(t, &n(&["flash", "flying", "deathtouch", "reach"])).is_empty());
        assert_eq!(keyword_groups("Haste", &n(&["haste"])), [1]);
        // A cycling line is no keyword of this face.
        assert_eq!(
            keyword_groups("Trample, haste\nCycling {2}", &n(&["trample", "haste"])),
            [2]
        );
        // A semicolon joins keywords as a comma does; two protections of one
        // line count twice.
        let kw = n(&["flying", "flanking", "protection", "protection"]);
        assert_eq!(
            keyword_groups("Flying; flanking\nProtection from red and from blue", &kw),
            [2, 2]
        );
        assert_eq!(keyword_name("FirstStrike"), "first strike");
        assert_eq!(keyword_name("Protection(3)"), "protection");
        // Suspend carries an em-dash parameter and stays its own keyword line.
        assert_eq!(
            keyword_groups(
                "Flying, vigilance\nSuspend 4\u{2014}{1}{W} (reminder.)",
                &n(&["flying", "vigilance", "suspend"]),
            ),
            [2, 1]
        );
    }
}
