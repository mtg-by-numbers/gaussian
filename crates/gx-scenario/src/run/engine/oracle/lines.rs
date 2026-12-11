//! `gx-scenario::run::engine::oracle::lines`: which keyword abilities a card
//! prints on one line. The corpus numbers abilities by printed line (CR
//! 113.1), so "Flying, first strike" is one line and a keyword on its own
//! line is another; the lowered card keeps only the ability order, so the
//! grouping is read from the rules text's line breaks.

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
    if plain.is_empty() || plain.contains(':') || plain.ends_with('.') || plain.contains('\u{2014}')
    {
        return None;
    }
    let parts: Vec<&str> = plain.split(',').map(str::trim).collect();
    let known = |p: &str| {
        names
            .iter()
            .any(|n| p.to_lowercase().starts_with(n.as_str()))
    };
    parts.iter().all(|p| known(p)).then_some(parts.len())
}

/// The printed lines of face `c`, each the activated rows it compiled to
/// (`rows`, one per `c.abilities` entry). A colour indicator and the
/// commander permission print no ability line; keywords that share a text
/// line share one (`groups`, in order; none means one line each); an entry
/// replacement counts one per clause it holds (`entry_lines`). A Class's level
/// bar prints before the first ability of its level (`bars`: those abilities'
/// indices); its row follows the activated rows of the abilities (CR 717.2a).
pub(super) fn printed_lines(
    c: &gx_front::ir::card::Card,
    rows: &[core::ops::Range<usize>],
    groups: &[usize],
    bars: &[u16],
) -> Vec<core::ops::Range<usize>> {
    use gx_front::ir::ability::Ability;
    let mut out: Vec<core::ops::Range<usize>> = Vec::new();
    let (mut groups, mut skip) = (groups.iter(), 0usize);
    let base = rows.last().map_or(0, |r| r.end);
    for (idx, (a, r)) in c.abilities.iter().zip(rows).enumerate() {
        for (j, _) in bars
            .iter()
            .enumerate()
            .filter(|(_, b)| usize::from(**b) == idx)
        {
            out.push(base + j..base + j + 1);
        }
        let lines = match a {
            Ability::ColourIndicator(_) | Ability::CanBeCommander => continue,
            Ability::Keyword(_) if skip > 0 => {
                skip -= 1;
                continue;
            }
            Ability::Keyword(_) => {
                skip = groups.next().map_or(0, |g| g.saturating_sub(1));
                1
            }
            Ability::Enter(e) => entry_lines(e),
            _ => 1,
        };
        out.extend(std::iter::repeat_n(r.clone(), lines));
    }
    out
}

/// How many abilities an entry replacement prints: one for "enters tapped"
/// (conditional or with a reveal), one for its counters, one per grant and
/// one for its "as it enters" choice (CR 614.1c, 614.12); at least one.
fn entry_lines(e: &gx_front::ir::enter::Entry) -> usize {
    let tapped = e.tapped || e.tapped_if.is_some() || e.reveal.is_some();
    let n = usize::from(tapped)
        + usize::from(!e.counters.is_empty())
        + e.grants.len()
        + usize::from(e.choose.is_some());
    n.max(1)
}

#[cfg(test)]
mod tests {
    use super::{keyword_groups, keyword_name};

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
        assert_eq!(keyword_name("FirstStrike"), "first strike");
        assert_eq!(keyword_name("Protection(3)"), "protection");
    }
}
