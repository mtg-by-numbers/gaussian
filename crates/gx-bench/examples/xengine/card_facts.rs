//! Card facts table (`--list-cards --facts-table`), format-aware deck check
//! (`--check [--format F] [--min-deck-size N]`), and name resolver (`--resolve FILE`).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use gx_bench::real::{Missing, RealBook, legalities, legality_of};
use gx_bench::real_cmdr::link::{self, Linked, Pool};
use gx_bench::real_cmdr::names::{self, Names};
use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, types};
use gx_core::act::{self, Acted};
use gx_core::control::{self, Ctx, Env, Outcome, StoreRng, game};
use gx_front::ir::card::Card;
use gx_front::{lower, ogram};
use gx_prog::card::{CardId, CopyLimit, DeckFacts};
use gx_prog::format::{DeckError, FORMATS, Format, Legality};
use gx_prog::spell::{FlexKind, FlexPip, GENERIC, Pips, Timing};
use gx_prog::table::NameId;
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Program, copy_val, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx};
use gx_view::sba_cand::{self, counter};

/// TSV header for `--list-cards --facts-table` (34 columns).
pub const FACTS_HEADER: &str = concat!(
    "oracle_id\tname\tfaces\tlayout\tmana_value\t",
    "pip_w\tpip_u\tpip_b\tpip_r\tpip_g\tpip_c\t",
    "generic\tsnow\thybrid\tphyrexian\tx\tno_cost\t",
    "colours\tidentity\tproduced\ttypes\tsupertypes\t",
    "power\ttoughness\tkeywords\ttiming\tlegality\tcopy_limit\t",
    "mana_cost\tsubtypes\tpower_str\ttoughness_str\tloyalty\tdefense"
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

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Characteristics read from `chars` (hand and battlefield of an empty game) and [`Program`].
/// `extra` holds `[mana_cost, subtypes, power_str, toughness_str, loyalty, defense]`.
#[derive(Clone, Debug, Default)]
pub struct ViewFacts {
    pub row: Row,
    pub identity: u8,
    pub extra: [String; 6],
}

/// Formats a face's mana cost strictly from its [`Program`] fields.
pub fn format_mana_cost(no_cost: bool, cost: Pips, x: u8, flex: &[FlexPip]) -> String {
    const C: [&str; 5] = ["W", "U", "B", "R", "G"];
    const P: [&str; 7] = ["{W}", "{U}", "{B}", "{R}", "{G}", "{C}", "{S}"];
    if no_cost {
        return String::new();
    }
    let mut s = "{X}".repeat(usize::from(x));
    if cost[GENERIC] > 0 {
        let _ = write!(s, "{{{}}}", cost[GENERIC]);
    }
    for i in 0..7 {
        s.push_str(&P[i].repeat(usize::from(cost[i])));
    }
    for &fp in flex {
        let (a, b) = (C[usize::from(fp.a).min(4)], C[usize::from(fp.b).min(4)]);
        let _ = match fp.kind {
            FlexKind::Hybrid => write!(s, "{{{a}/{b}}}"),
            FlexKind::TwoGeneric => write!(s, "{{2/{a}}}"),
            FlexKind::Phyrexian => write!(s, "{{{a}/P}}"),
            FlexKind::HybridPhyrexian => write!(s, "{{{a}/{b}/P}}"),
        };
    }
    if s.is_empty() { "{0}".into() } else { s }
}

fn pt_str(view: i16, base: i16, cda: bool, has: bool) -> String {
    match (has, cda, base) {
        (false, _, _) => String::new(),
        (true, true, 0) => "*".into(),
        (true, true, b) => format!("{b}+*"),
        (true, false, _) => view.to_string(),
    }
}

struct EmptyProbe {
    empty: Box<St>,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl EmptyProbe {
    fn new(book: &RealBook) -> Self {
        let (mut empty, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let mut x = Box::new(Scratch::ZERO);
        let (decks, mut src, mut log): ([&[u16]; 2], _, _) = ([&[], &[]], StoreRng, ());
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<J, (), St, _>::new(&mut *empty, &mut *d, &mut log, &mut env);
        let setup = game::Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        let _ = game::start(&mut cx, &setup);
        let g = Box::new(St::EMPTY);
        Self { empty, g, d, x }
    }

    fn inspect(&mut self, book: &RealBook, card_id: u16) -> Option<ViewFacts> {
        let (g, d, x) = (&mut *self.g, &mut *self.d, &mut *self.x);
        (*g, *d) = (*self.empty, Dv::ZERO);
        let dest = pack_dest(zone::hand(0), Pos::Bottom);
        let ev = Event::zone_move(1, 0, dest, Cause::Create).with_b(u32::from(card_id));
        emit::emit::<J, (), St>(g, d, &mut (), &ev, &[]).ok()?;
        g.slots[0].set_controller(0);
        chars::pull(&*g, d, book, x).ok()?;
        let eh = chars::get(&d.view(), 0)?;
        let (card, face) = (copy_val::card(eh.copy), copy_val::face(eh.copy));
        let (pf, sp) = (book.face(card, face), book.spell(card, face));
        let flex = book.flex_pips(card, face);
        let (cost, xc, timing) =
            sp.map_or(([0; 8], 0, Timing::Sorcery), |s| (s.cost, s.x, s.timing));
        let mut subs: Vec<&str> = chars::subtypes(book, &eh)
            .into_iter()
            .filter_map(|id| (id != 0).then(|| book.subtype_name(id)).flatten())
            .collect();
        subs.sort_unstable();
        let (mut cp, mut ct) = (false, false);
        for st in book.statics(card, face) {
            for pi in 0..st.parts {
                if let Some(p) = book.part(st.routine, pi)
                    && p.cda
                    && p.layer == layer::L7A
                {
                    (cp, ct) = (cp || p.p != 0, ct || p.t != 0);
                }
            }
        }
        let ty = chars::types(&eh);
        let has = ty & types::CREATURE != 0 || eh.power != 0 || eh.toughness != 0 || cp || ct;
        let (loy, def) = if ty & (types::INSTANT | types::SORCERY) == 0 {
            self.probe_bf(book).unwrap_or_default()
        } else {
            Default::default()
        };
        let mut row = Row::default();
        (row.cost, row.flex, row.x, row.no_cost, row.timing) =
            (cost, flex.to_vec(), xc, pf.no_cost, timing);
        (row.mana_value, row.colours, row.types) = (eh.mana_value, chars::colours(&eh) & 0x1F, ty);
        (row.supertypes, row.power, row.toughness) =
            (sba_cand::supertypes(&eh), eh.power, eh.toughness);
        row.keywords = chars::keywords(&eh);
        let extra = [
            format_mana_cost(pf.no_cost, cost, xc, flex),
            subs.join(","),
            pt_str(eh.power, pf.power, cp, has),
            pt_str(eh.toughness, pf.toughness, ct, has),
            loy,
            def,
        ];
        Some(ViewFacts {
            row,
            identity: book.identity(card),
            extra,
        })
    }

    fn probe_bf(&mut self, book: &RealBook) -> Option<(String, String)> {
        let (g, d, x) = (&mut *self.g, &mut *self.d, &mut *self.x);
        let bf = zone::battlefield(4);
        let inc = g.slots[0].incarnation;
        let obj = ObjRef {
            slot: 0,
            incarnation: inc,
        }
        .to_u32();
        let dest = pack_dest(bf, Pos::Bottom);
        let mv = [Event::zone_move(0, obj, dest, Cause::Effect)];
        let res = act::act::<J, (), St>(g, d, &mut (), &mut PullCx::new(book, x), &mv, &[], &[]);
        if matches!(res, Ok(Acted::Suspended { .. })) {
            for _ in 0..16 {
                if g.slots[0].zone == bf || g.control.depth <= 1 {
                    break;
                }
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, book, x);
                let Ok(Outcome::Decision(dec)) =
                    control::step::<J, (), St, _>(g, d, &mut (), &mut env)
                else {
                    break;
                };
                if control::apply::<J, (), St, _>(g, d, &mut (), &mut env, dec.tag, 0).is_err() {
                    break;
                }
            }
        }
        (g.slots[0].zone == bf).then_some(())?;
        chars::pull(&*g, d, book, x).ok()?;
        let bty = chars::types(&chars::get(&d.view(), 0)?);
        let cnt = |b, id| {
            let n = sba_cand::counters_in(&g.counter_spill, &g.slots[0], id);
            if bty & b != 0 || n > 0 {
                n.to_string()
            } else {
                String::new()
            }
        };
        Some((
            cnt(types::PLANESWALKER, counter::LOYALTY),
            cnt(types::BATTLE, counter::DEFENSE),
        ))
    }
}

/// Formats one card's 34-column TSV row for `--list-cards --facts-table`.
pub fn format_facts_row(
    l: &lower::Lowered,
    vf: &ViewFacts,
    df: &DeckFacts,
    leg: Legality,
    out: &mut String,
) {
    let row = &vf.row;
    let [w, u, b, r, g, c, snow, generic] = row.cost;
    let (hyb, phy) = flex_counts(&row.flex);
    let x = row.x;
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
    let (nc, col, cid) = (u8::from(row.no_cost), row.colours & 0x1F, vf.identity);
    let (ty, sup, pw, tg, kw, lw) = (
        row.types,
        row.supertypes,
        row.power,
        row.toughness,
        row.keywords,
        leg.0,
    );
    let [mc, sub, ps, ts, loy, def] = &vf.extra;
    let _ = writeln!(
        out,
        "{id}\t{nm}\t{fc}\t{layout}\t{mv}\t{w}\t{u}\t{b}\t{r}\t{g}\t{c}\t{generic}\t{snow}\t\
         {hyb}\t{phy}\t{x}\t{nc}\t{col}\t{cid}\t{prod}\t{ty}\t{sup}\t{pw}\t{tg}\t{kw}\t\
         {timing}\t{lw}\t{limit}\t{mc}\t{sub}\t{ps}\t{ts}\t{loy}\t{def}"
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

fn emit_chunk(
    batch: &[&lower::Lowered],
    legal: &BTreeMap<String, [u8; 7]>,
    probe: &mut Option<EmptyProbe>,
    out: &mut String,
) {
    match RealBook::of(batch) {
        Ok(book) => {
            let p = probe.get_or_insert_with(|| EmptyProbe::new(&book));
            for (i, &l) in batch.iter().enumerate() {
                let vf = p.inspect(&book, (i + 1) as u16).unwrap_or_default();
                let faces: Vec<&Card> = core::iter::once(&l.card).chain(&l.faces).collect();
                let df = gx_compile::layout::deck_facts(NameId(0), &faces);
                format_facts_row(l, &vf, &df, legality_of(legal.get(&l.oracle_id)), out);
            }
        }
        Err(_) if batch.len() > 1 => {
            let (a, b) = batch.split_at(batch.len() / 2);
            emit_chunk(a, legal, probe, out);
            emit_chunk(b, legal, probe, out);
        }
        Err(_) => {}
    }
}

/// Builds the `--list-cards --facts-table` TSV over `cards`, sorted by `oracle_id`.
pub fn facts_table_for(cards: &[lower::Lowered], legal: &BTreeMap<String, [u8; 7]>) -> String {
    let mut compiled: Vec<&lower::Lowered> = cards
        .iter()
        // CR 712.1, 701.42a: a melded card is no card of a deck.
        .filter(|l| !l.is_meld_result() && compile_for_facts(l).is_some())
        .collect();
    compiled.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut out = format!("{FACTS_HEADER}\n");
    let mut probe = None;
    for chunk in compiled.chunks(64) {
        emit_chunk(chunk, legal, &mut probe, &mut out);
    }
    out
}

/// `--list-cards --facts-table`: 34-column TSV for every card that compiles.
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
        DeckError::Attractions(n) => ("*", format!("format:attractions:{n}").into()),
        DeckError::StickerSheets(n) => ("*", format!("format:sticker_sheets:{n}").into()),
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
