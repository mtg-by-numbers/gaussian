//! The gap ranking of the interaction templates (#6485): for each pair of effect families, the
//! compiled cards and the precon slots that hold both, and whether a tracked scenario or a
//! template's case already crosses the pair.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! A family is a CR section of the ledger. An ability is in it when its kinds (the parser's kind
//! names, `census::Schema::ability`, as the lowering reads them) hold one of the family's kinds; a
//! scenario or a generated case is in it when it cites an id under one of its sections (the
//! longest section that is a prefix of the id wins, so `614.1c` is the entry family's and `614.5`
//! is not). A card holds a pair when one of its abilities is in both families: two abilities that
//! never meet (a keyword beside an unrelated trigger) are no interaction. Only compiled nonland
//! cards count: a land's abilities are its mana base. A bare zone move is no family: it is a part
//! of most effects (a search puts the card somewhere).

use std::collections::{BTreeMap, BTreeSet};

/// One effect family: the CR sections its ids fall under, a short label, and the kinds that put a
/// card in it.
pub struct Family {
    pub sections: Vec<&'static str>,
    pub label: String,
    pub kinds: Vec<String>,
}

/// The hand-written families, one per line: sections, label and kinds, the lists space-separated.
/// Keywords of `gx_compile::keyword::CONTRACT` are added by [`families`].
const TABLE: &str = "\
106; mana; Operation::AddMana
111; tokens; Operation::CreateTokens
119; life; Operation::GainLife Operation::LoseLife
120; damage; Operation::DealDamage
121; draw; Operation::Draw
122; counters; Operation::PutCounters Operation::RemoveCounters EventChange::AddCounters
303.4 702.5; Auras; Ability::Enchant
508; attacks; ObjectEvent::Attacks EventSpec::Attack
603.6; zone-change triggers; EventSpec::ZoneChange
603.7; delayed triggers; Operation::CreateDelayedTrigger
613 611; continuous effects; Change::Pump Change::GrantKeyword Change::GrantAbility Change::SetBasePowerToughness Change::AddCardType Change::Subtypes Change::Colors Change::LosesAbility Change::RemoveAllAbilities Change::AllCreatureTypes Change::SetController
614 616; replacement effects; ReplacementEvent::Damage ReplacementEvent::ZoneChange Operation::CreateReplacement EventChange::SetDestination
614.1c 614.1d 614.12; entry replacements; ReplacementEvent::Enter
615; prevention; EventChange::PreventDamage DamagePrevention::All
701.3; attach; Operation::Attach
701.6; counter a spell; Operation::Counter
701.8; destroy; Operation::Destroy
701.9; discard; Operation::Discard Operation::DiscardObjects CostPart::Discard
701.14; fight; KeywordAction::Fight
701.16; investigate; KeywordAction::Investigate
701.17; mill; Operation::Mill
701.19; regenerate; Operation::CreateRegenerationShields
701.21; sacrifice; Operation::Sacrifice CostPart::Sacrifice
701.22; scry; Operation::Scry
701.23; search; Operation::Search
701.25; surveil; Operation::Surveil
701.26; tap and untap; Operation::SetTapped
701.27; transform; KeywordAction::Transform
701.34; proliferate; KeywordAction::Proliferate
702.16; protection; Keyword::Protection
702.21; ward; Keyword::Ward
702.33; kicker; Mechanic::Kicker
702.37; morph; Mechanic::Morph
702.51; convoke; Mechanic::Convoke
702.108; prowess; Keyword::Prowess
707; copies; Operation::CopyOnStack
";

/// Every family: [`TABLE`], then one per keyword rule of the expansion contract (`Keyword::Kind`,
/// its CR id without a subrule letter; two keywords of one rule share the family).
pub fn families() -> Vec<Family> {
    let mut out: Vec<Family> = TABLE
        .lines()
        .filter_map(|l| {
            let mut it = l.split("; ");
            Some(Family {
                sections: it.next()?.split(' ').collect(),
                label: it.next()?.to_string(),
                kinds: it.next()?.split(' ').map(String::from).collect(),
            })
        })
        .collect();
    for c in gx_compile::keyword::CONTRACT {
        let section = c.cr.trim_end_matches(|ch: char| ch.is_ascii_lowercase());
        let kind = format!("Keyword::{}", c.kind);
        match out.iter_mut().find(|f| f.sections == [section]) {
            Some(f) => f.kinds.push(kind),
            None => out.push(Family {
                sections: vec![section],
                label: c.kind.to_string(),
                kinds: vec![kind],
            }),
        }
    }
    out
}

impl Family {
    /// `702.19 Trample`: the first section and the label.
    pub fn name(&self) -> String {
        format!("{} {}", self.sections[0], self.label)
    }
}

/// The families whose kinds `kinds` (one ability's) hold.
pub fn of_kinds(fams: &[Family], kinds: &BTreeSet<String>) -> BTreeSet<usize> {
    (0..fams.len())
        .filter(|&i| fams[i].kinds.iter().any(|k| kinds.contains(k)))
        .collect()
}

/// Whether `id` falls under `section`: equal, or longer with no digit right after it
/// (`702.19b` is under `702.19`, `702.190` is not).
fn under(id: &str, section: &str) -> bool {
    id.strip_prefix(section)
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// The families of cited ids: each id joins the family of the longest section it falls under.
pub fn of_cites<'a>(fams: &[Family], cites: impl IntoIterator<Item = &'a str>) -> BTreeSet<usize> {
    cites
        .into_iter()
        .filter_map(|id| {
            fams.iter()
                .enumerate()
                .flat_map(|(i, f)| f.sections.iter().map(move |s| (i, s)))
                .filter(|(_, s)| under(id, s))
                .max_by_key(|(_, s)| s.len())
                .map(|(i, _)| i)
        })
        .collect()
}

/// One pair of families `a < b` and what holds or crosses both.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    pub a: usize,
    pub b: usize,
    /// Compiled cards in both families.
    pub cards: u32,
    /// Precon slots (copies) whose card is such a card.
    pub slots: u32,
    /// Precon lists with at least one such slot.
    pub decks: u32,
    /// Tracked scenarios whose cites fall under both.
    pub scenarios: u32,
    /// Templates with a case whose cites fall under both.
    pub templates: BTreeSet<String>,
}

impl Gap {
    /// Neither a tracked scenario nor a template crosses the pair.
    pub fn uncovered(&self) -> bool {
        self.scenarios == 0 && self.templates.is_empty()
    }
}

/// What the ranking reads: each compiled card's abilities' families (one set per ability), the
/// precon lists (`count`, Oracle id), each tracked scenario's families, and each generated case's
/// template and families.
pub struct Input<'a> {
    pub cards: &'a BTreeMap<String, Vec<BTreeSet<usize>>>,
    pub decks: &'a [Vec<(u32, String)>],
    pub scenarios: &'a [BTreeSet<usize>],
    pub cases: &'a [(String, BTreeSet<usize>)],
}

fn pairs(s: &BTreeSet<usize>) -> impl Iterator<Item = (usize, usize)> + '_ {
    s.iter()
        .flat_map(move |&a| s.range(a + 1..).map(move |&b| (a, b)))
}

/// Every pair some compiled card holds, by precon slots, then cards (most first), then family order.
pub fn rank(inp: &Input) -> Vec<Gap> {
    let held: BTreeMap<&str, BTreeSet<(usize, usize)>> = inp
        .cards
        .iter()
        .map(|(id, abs)| (id.as_str(), abs.iter().flat_map(pairs).collect()))
        .collect();
    let mut by: BTreeMap<(usize, usize), Gap> = BTreeMap::new();
    for &(a, b) in held.values().flatten() {
        let g = by.entry((a, b)).or_insert_with(|| Gap {
            a,
            b,
            ..Gap::default()
        });
        g.cards += 1;
    }
    for deck in inp.decks {
        count_deck(&mut by, &held, deck);
    }
    for p in inp.scenarios.iter().flat_map(pairs) {
        if let Some(g) = by.get_mut(&p) {
            g.scenarios += 1;
        }
    }
    for (name, fams) in inp.cases {
        for p in pairs(fams) {
            if let Some(g) = by.get_mut(&p) {
                g.templates.insert(name.clone());
            }
        }
    }
    let mut out: Vec<Gap> = by.into_values().collect();
    out.sort_by(|x, y| (y.slots, y.cards, x.a, x.b).cmp(&(x.slots, x.cards, y.a, y.b)));
    out
}

/// Adds one precon list's slots, and the list once, to each pair its cards hold.
fn count_deck(
    by: &mut BTreeMap<(usize, usize), Gap>,
    held: &BTreeMap<&str, BTreeSet<(usize, usize)>>,
    deck: &[(u32, String)],
) {
    let mut seen = BTreeSet::new();
    for (n, id) in deck {
        for &p in held.get(id.as_str()).into_iter().flatten() {
            let Some(g) = by.get_mut(&p) else { continue };
            g.slots += n;
            g.decks += u32::from(seen.insert(p));
        }
    }
}

/// A precon list (`count<TAB>Oracle id<TAB>section` lines); a line that does not read is skipped.
pub fn read_deck(text: &str) -> Vec<(u32, String)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split('\t');
            let n = it.next()?.trim().parse().ok()?;
            Some((n, it.next()?.trim().to_string()))
        })
        .collect()
}

/// The report: a count line, then the top `top` uncovered pairs as a Markdown table.
pub fn table(fams: &[Family], gaps: &[Gap], top: usize) -> String {
    let crossed = |f: fn(&Gap) -> bool| gaps.iter().filter(|g| f(g)).count();
    let mut s = format!(
        "gaps: {} pairs held by a compiled card, {} crossed by a tracked scenario, {} by a template, {} uncovered\n\n",
        gaps.len(),
        crossed(|g| g.scenarios > 0),
        crossed(|g| !g.templates.is_empty()),
        crossed(Gap::uncovered),
    );
    s.push_str("| Rank | Family | Family | Precon slots | Precon lists | Cards |\n");
    s.push_str("|---|---|---|---|---|---|\n");
    for (i, g) in gaps.iter().filter(|g| g.uncovered()).take(top).enumerate() {
        s.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            i + 1,
            fams[g.a].name(),
            fams[g.b].name(),
            g.slots,
            g.decks,
            g.cards
        ));
    }
    s
}
