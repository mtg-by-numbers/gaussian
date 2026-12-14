//! Card facts table (`--list-cards --facts-table`), format-aware deck check
//! (`--check [--format F] [--min-deck-size N]`), and name resolver (`--resolve FILE`).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use gx_bench::real::{Missing, legalities, legality_of};
use gx_bench::real_cmdr::link::{self, Linked, Pool};
use gx_bench::real_cmdr::names::{self, Names};
use gx_compile::filter::Subtypes;
use gx_compile::layout::Row;
use gx_front::ir::card::Card;
use gx_front::{lower, ogram};
use gx_prog::card::{CardId, CopyLimit, DeckFacts};
use gx_prog::format::{DeckError, FORMATS, Format, Legality};
use gx_prog::spell::{FlexKind, FlexPip, Timing};
use gx_prog::table::NameId;

/// TSV header for `--list-cards --facts-table` (28 columns).
pub const FACTS_HEADER: &str = concat!(
    "oracle_id\tname\tfaces\tlayout\tmana_value\t",
    "pip_w\tpip_u\tpip_b\tpip_r\tpip_g\tpip_c\t",
    "generic\tsnow\thybrid\tphyrexian\tx\tno_cost\t",
    "colours\tidentity\tproduced\ttypes\tsupertypes\t",
    "power\ttoughness\tkeywords\ttiming\tlegality\tcopy_limit"
);

/// Options for `--check`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CheckOpts {
    pub format: Option<&'static Format>,
    pub min_deck_size: Option<u16>,
}

/// Validates `[self_check, list, facts_table, check, has_format, has_min_deck_size, has_resolve]`.
pub fn validate_modes(m: [bool; 7]) -> Result<(), String> {
    let [sc, list, ft, check, fmt, min, res] = m;
    if usize::from(sc) + usize::from(list) + usize::from(check) + usize::from(res) > 1 {
        return Err("--self-check, --list-cards, --check, and --resolve are separate modes".into());
    }
    if ft && !list {
        return Err("--facts-table requires --list-cards".into());
    }
    if fmt && !check {
        return Err("--format requires --check".into());
    }
    if min && (!check || !fmt) {
        return Err("--min-deck-size requires --check --format".into());
    }
    Ok(())
}

/// Maps a `--format` name (case-insensitive) to its [`Format`] row.
pub fn parse_format(name: &str) -> Result<&'static Format, String> {
    FORMATS
        .iter()
        .find(|f| f.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("unknown --format {name}"))
}

fn missing(e: Missing) -> String {
    match e {
        Missing::Absent => ogram::ABSENT.to_owned(),
        Missing::Broken(b) => b,
    }
}

fn flex_counts(flex: &[FlexPip]) -> (u8, u8) {
    flex.iter().fold((0u8, 0u8), |(h, p), fp| match fp.kind {
        FlexKind::Hybrid | FlexKind::TwoGeneric => (h.saturating_add(1), p),
        FlexKind::Phyrexian => (h, p.saturating_add(1)),
        FlexKind::HybridPhyrexian => (h.saturating_add(1), p.saturating_add(1)),
    })
}

/// Formats one card's 28-column TSV row for `--list-cards --facts-table`.
pub fn format_facts_row(
    l: &lower::Lowered,
    row: &Row,
    df: &DeckFacts,
    leg: Legality,
    out: &mut String,
) {
    let [w, u, b, r, g, c, snow, generic] = row.cost;
    let (hyb, phy) = flex_counts(&row.flex);
    let x = l.card.cost.map_or(row.x, |m| m.x.max(row.x));
    let timing = if row.timing == Timing::Instant {
        "instant"
    } else {
        "sorcery"
    };
    let layout = format!("{:?}", l.layout).to_ascii_lowercase();
    let prod = df.produces.or(df.land_types.mana()).bits();
    let limit: Cow<'static, str> = match df.copy_limit {
        CopyLimit::Row => "row".into(),
        CopyLimit::Any => "any".into(),
        CopyLimit::UpTo(n) => n.to_string().into(),
    };
    let (id, nm, fc, mv) = (&l.oracle_id, &l.name, 1 + l.faces.len(), row.mana_value);
    let (nc, col, cid) = (
        u8::from(row.no_cost),
        row.colours & 0x1F,
        df.identity.bits(),
    );
    let (ty, sup, pw, tg, kw, lw) = (
        row.types,
        row.supertypes,
        row.power,
        row.toughness,
        row.keywords,
        leg.0,
    );
    let _ = writeln!(
        out,
        "{id}\t{nm}\t{fc}\t{layout}\t{mv}\t{w}\t{u}\t{b}\t{r}\t{g}\t{c}\t{generic}\t{snow}\t\
         {hyb}\t{phy}\t{x}\t{nc}\t{col}\t{cid}\t{prod}\t{ty}\t{sup}\t{pw}\t{tg}\t{kw}\t\
         {timing}\t{lw}\t{limit}"
    );
}

fn compile_for_facts(l: &lower::Lowered) -> Option<Row> {
    let st = Subtypes::default();
    let front = gx_compile::layout::compile(&l.card, &st).ok()?;
    if l.faces.is_empty() {
        return Some(front);
    }
    let faces: Vec<&Card> = core::iter::once(&l.card).chain(&l.faces).collect();
    gx_compile::layout::compile_card(&faces, l.layout, &st)
        .ok()?
        .into_iter()
        .next()
}

/// Builds the `--list-cards --facts-table` TSV over `cards`, sorted by `oracle_id`.
pub fn facts_table_for(cards: &[lower::Lowered], legal: &BTreeMap<String, [u8; 7]>) -> String {
    let mut order: Vec<usize> = (0..cards.len()).collect();
    order.sort_by(|&a, &b| cards[a].oracle_id.cmp(&cards[b].oracle_id));
    let mut out = format!("{FACTS_HEADER}\n");
    for i in order {
        let l = &cards[i];
        // CR 712.1, 701.42a: a melded card is no card of a deck.
        if l.is_meld_result() {
            continue;
        }
        let Some(row) = compile_for_facts(l) else {
            continue;
        };
        let faces: Vec<&Card> = core::iter::once(&l.card).chain(&l.faces).collect();
        let df = gx_compile::layout::deck_facts(NameId(0), &faces);
        format_facts_row(l, &row, &df, legality_of(legal.get(&l.oracle_id)), &mut out);
    }
    out
}

/// `--list-cards --facts-table`: 28-column TSV for every card that compiles.
pub fn list_cards_facts_table() -> Result<String, String> {
    let dir = ogram::default_dir().ok_or(ogram::ABSENT)?;
    let rel = ogram::Release::open(&dir).map_err(|e| format!("{e:?}"))?;
    let all = lower::cached(&rel).map_err(|e| format!("{e:?}"))?;
    let legal = legalities(&rel).map_err(|e| format!("{e:?}"))?;
    Ok(facts_table_for(&all, &legal))
}

/// Formats one [`DeckError`] in `--check`'s 3-column TSV format (`stem\tcard\treason\n`).
pub fn format_deck_error(stem: &str, linked: &Linked, err: DeckError) -> String {
    let name = |c: CardId| {
        usize::from(c.0)
            .checked_sub(1)
            .and_then(|i| linked.names.get(i))
            .map_or("*", String::as_str)
    };
    let (card, why): (&str, Cow<'static, str>) = match err {
        DeckError::UnknownCard(c) => (name(c), "format:unknown_card".into()),
        DeckError::CommanderCount(n) => ("*", format!("format:commander_count:{n}").into()),
        DeckError::NotCommander(c) => (name(c), "format:not_commander".into()),
        DeckError::Pairing(c) => (name(c), "format:pairing".into()),
        DeckError::Chosen(id) => ("*", format!("format:chosen:{}", id.bits()).into()),
        DeckError::Size(n) => ("*", format!("format:size:{n}").into()),
        DeckError::Sideboard(n) => ("*", format!("format:sideboard:{n}").into()),
        DeckError::Copies(c) => (name(c), "format:copies".into()),
        DeckError::NotLegal(c) => (name(c), "format:not_legal".into()),
        DeckError::Banned(c) => (name(c), "format:banned".into()),
        DeckError::Identity(c) => (name(c), "format:identity".into()),
        DeckError::LandIdentity(c) => (name(c), "format:land_identity".into()),
    };
    format!("{stem}\t{card}\t{why}\n")
}

fn check_deck_paths(path: &Path) -> Result<Vec<PathBuf>, String> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    v.sort();
    Ok(v)
}

/// Checks one deck file or a directory of `*.txt` deck files using `pool` and `names`.
/// Returns `(tsv_refusals, all_passed)`.
pub fn check_decks_with(
    pool: &Pool,
    names: &Names,
    path: &Path,
    opts: CheckOpts,
) -> Result<(String, bool), String> {
    let mut out = String::new();
    let mut clean = true;
    for f in check_deck_paths(path)? {
        let stem = f
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let (_, lines) = names::read_list(names, &f)?;
        let list = names::list_of(&lines);
        match link::link(pool, core::slice::from_ref(&list)) {
            Ok(linked) => {
                let Some(base_fmt) = opts.format else {
                    continue;
                };
                let mut fmt = *base_fmt;
                if let Some(min) = opts.min_deck_size {
                    fmt.deck_min = min;
                }
                if let Err(err) = linked.check(0, &fmt) {
                    clean = false;
                    out.push_str(&format_deck_error(&stem, &linked, err));
                }
            }
            Err(r) if r.cards.is_empty() => {
                clean = false;
                for reason in r.by_reason.keys() {
                    let _ = writeln!(out, "{stem}\t*\t{reason}");
                }
            }
            Err(r) => {
                clean = false;
                for (card, reasons) in &r.cards {
                    let nm = lines
                        .iter()
                        .find(|l| l.oracle.as_deref() == Some(card.as_str()))
                        .map_or(card.as_str(), |l| l.line.name.as_str());
                    let _ = writeln!(out, "{stem}\t{nm}\t{}", reasons.join(","));
                }
            }
        }
    }
    Ok((out, clean))
}

/// `--check [--format F] [--min-deck-size N] --decks DIR|FILE`.
pub fn check_decks(path: &Path, opts: CheckOpts) -> Result<(String, bool), String> {
    let pool = Pool::load().map_err(missing)?;
    let names = super::names_cache::load().map_err(missing)?;
    check_decks_with(&pool, &names, path, opts)
}

/// Resolves one card name per line (skipping blank and `#` lines) using [`Names::resolve`].
/// Output is deterministic TSV: `<name>\t<oracle_id>\n`, or `<name>\t\n` when unresolved.
pub fn resolve_text(names: &Names, text: &str) -> String {
    let mut out = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if !line.is_empty() && !line.starts_with('#') {
            let _ = writeln!(out, "{line}\t{}", names.resolve(line).unwrap_or(""));
        }
    }
    out
}

/// `--resolve FILE` (`-` reads stdin): maps card names to Oracle ids.
pub fn resolve_file(path: &Path) -> Result<String, String> {
    let text = if path == Path::new("-") {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .map_err(|e| format!("stdin: {e}"))?;
        s
    } else {
        std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?
    };
    let names = super::names_cache::load().map_err(missing)?;
    Ok(resolve_text(&names, &text))
}
