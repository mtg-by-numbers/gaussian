//! Deck lists as players paste them, by card name, resolved to Oracle ids
//! from the release's faces (CR 201.2: a card is known by its name).
//!
//! A list is text, one card per line, `<count> <name>` (count optional,
//! default 1, an `x` after it allowed). A section header line `Commander`
//! (case-insensitive, an optional trailing colon) marks the lines that
//! follow as commanders until the next header (`Deck`, `Main`, `Mainboard`
//! or `Sideboard`; sideboard lines are ignored). Blank lines and lines
//! starting with `#` are skipped; a set code or collector number in
//! parentheses or brackets after the name is dropped.
//!
//! [`Names`] resolves a name to the Oracle id of the release card that has
//! it: the exact face name, then case-folded (and with curly apostrophes and
//! common accents folded), a two-faced card by either face or as `A // B`.
//! A pool card wins a name over a card outside the pool. A name that does
//! not resolve is reported with up to three nearest names by edit distance,
//! never guessed. A list may also come with its Oracle ids, in any order
//! ([`ids_tsv`]); a line takes an id of the file only when its name
//! resolves to it, and a line that matches none while the file has an id
//! left over is reported unresolved, never paired by position.
//!
//! Names stay in memory and on the player's own screen: the repository
//! holds no card names.
//!
//! The `gx-bench --decks` command ([`run`]) reads list files (a directory
//! stands for its `*.txt`), reports each ([`super::playable`]), and plays
//! the first four at one table; its JSON report is refused inside the
//! repository ([`write_outside`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod cache;

use super::link::{List, Pool};
use super::playable::{DeckReport, Reporter, SeedRun, Summary, json, play, render, unfit};
use super::standins;
use crate::real::Missing;

/// Where a list line belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// A commander (CR 903.3).
    Commander,
    /// The main deck.
    Main,
}

/// One parsed list line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Copies.
    pub count: u32,
    /// The name as written, set code and collector number dropped.
    pub name: String,
    /// Its section.
    pub section: Section,
    /// Its line number in the list text (from 1).
    pub at: u32,
}

/// The section a header line opens: `Some(None)` for a sideboard (its
/// lines are ignored), `None` when the line is no header.
fn header(line: &str) -> Option<Option<Section>> {
    let h = line.trim_end_matches(':').trim().to_ascii_lowercase();
    match h.as_str() {
        "commander" | "commanders" => Some(Some(Section::Commander)),
        "deck" | "main" | "mainboard" | "main deck" => Some(Some(Section::Main)),
        "sideboard" | "maybeboard" | "considering" => Some(None),
        _ => None,
    }
}

/// Parses a pasted list. Lines before any header are main-deck lines.
pub fn parse(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut section = Some(Section::Main);
    for (at, raw) in (1u32..).zip(text.lines()) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(s) = header(line) {
            section = s;
            continue;
        }
        let Some(section) = section else { continue };
        let (count, rest) = match line.split_once(char::is_whitespace) {
            Some((n, rest)) => match n.trim_end_matches(['x', 'X']).parse::<u32>() {
                Ok(c) => (c, rest.trim()),
                Err(_) => (1, line),
            },
            None => (1, line),
        };
        let cut = [" (", " ["]
            .iter()
            .filter_map(|p| rest.find(p))
            .min()
            .unwrap_or(rest.len());
        let name = rest[..cut].trim().to_owned();
        if !name.is_empty() && count > 0 {
            out.push(Line {
                count,
                name,
                section,
                at,
            });
        }
    }
    out
}

/// Parses an Oracle-id file beside a list: `<count>\t<oracle id>\t<section>`
/// per line, `commander` or anything else (the main deck).
pub fn ids_tsv(text: &str) -> Vec<(u32, String, Section)> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let n = f.next()?.trim().parse::<u32>().ok()?;
            let id = f.next()?.trim().to_owned();
            let s = match f.next().map(str::trim) {
                Some("commander") => Section::Commander,
                _ => Section::Main,
            };
            (!id.is_empty()).then_some((n, id, s))
        })
        .collect()
}

/// Case and punctuation folding for names: lower case, curly apostrophes
/// and quotes straight, common accented letters plain, runs of white space
/// one space.
pub fn fold(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut space = false;
    for c in name.chars().flat_map(char::to_lowercase) {
        let c = match c {
            '\u{2018}' | '\u{2019}' | '\u{02bc}' => '\'',
            '\u{201c}' | '\u{201d}' => '"',
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        };
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

/// The release's card names: face names and `A // B` names to Oracle ids.
pub struct Names {
    exact: BTreeMap<String, String>,
    folded: BTreeMap<String, String>,
    /// (folded name, name as printed) for the nearest-name search.
    all: Vec<(String, String)>,
}

/// How one list line resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The line.
    pub line: Line,
    /// Its Oracle id, `None` when the name did not resolve.
    pub oracle: Option<String>,
    /// It resolved by name (no Oracle id came with the list for it).
    pub by_name: bool,
    /// The name resolved, but to no id of the id file while the file had
    /// an id left over in the section: the line is unresolved.
    pub disagree: bool,
    /// Up to three nearest names, for a name that did not resolve.
    pub nearest: Vec<String>,
}

impl Names {
    /// Every face of the release (pool cards and the rest), read from the
    /// sealed `names-<key>.tsv` cache beside the release when available.
    pub fn load() -> Result<Names, Missing> {
        cache::load()
    }

    /// The names of `faces`: (Oracle id, face index, face name, in pool).
    pub fn of(faces: impl IntoIterator<Item = (String, i64, String, bool)>) -> Names {
        let mut cards: BTreeMap<String, (bool, Vec<(i64, String)>)> = BTreeMap::new();
        for (id, k, name, pool) in faces {
            let e = cards.entry(id).or_default();
            e.0 |= pool;
            if !name.is_empty() && !e.1.iter().any(|(j, _)| *j == k) {
                e.1.push((k, name));
            }
        }
        let mut n = Names {
            exact: BTreeMap::new(),
            folded: BTreeMap::new(),
            all: Vec::new(),
        };
        // A pool card wins a shared name, and a card's whole name (a
        // one-face card's name, or "A // B") wins over a face of another.
        for pool in [true, false] {
            for whole in [true, false] {
                for (id, (_, faces)) in cards.iter_mut().filter(|(_, (p, _))| *p == pool) {
                    faces.sort();
                    for k in keys(faces, whole) {
                        n.insert(k, id);
                    }
                }
            }
        }
        n
    }

    fn insert(&mut self, k: String, id: &str) {
        let f = fold(&k);
        if !self.folded.contains_key(&f) {
            self.all.push((f.clone(), k.clone()));
        }
        self.folded.entry(f).or_insert_with(|| id.to_owned());
        self.exact.entry(k).or_insert_with(|| id.to_owned());
    }

    /// The Oracle id `name` names, else up to three nearest names.
    pub fn resolve(&self, name: &str) -> Result<&str, Vec<String>> {
        if let Some(id) = self.exact.get(name) {
            return Ok(id);
        }
        let f = fold(name);
        if let Some(id) = self.folded.get(&f) {
            return Ok(id);
        }
        // A "A // B" line whose front face alone is a name.
        if let Some((front, _)) = f.split_once(" // ")
            && let Some(id) = self.folded.get(front.trim())
        {
            return Ok(id);
        }
        Err(self.nearest(&f))
    }

    /// Up to three names nearest `folded` by edit distance (ties in name
    /// order), each at most a third of its length away.
    fn nearest(&self, folded: &str) -> Vec<String> {
        let want: Vec<char> = folded.chars().collect();
        let limit = (want.len() / 3).max(2);
        let mut best: Vec<(usize, &str)> = Vec::new();
        for (f, shown) in &self.all {
            let n = f.chars().count();
            if n.abs_diff(want.len()) > limit {
                continue;
            }
            let d = distance(&want, f);
            if d <= limit {
                best.push((d, shown.as_str()));
            }
        }
        best.sort();
        best.into_iter()
            .take(3)
            .map(|(_, s)| s.to_owned())
            .collect()
    }

    /// Resolves a parsed list by name; with `ids` (from [`ids_tsv`], in
    /// any order), a line is matched to an id of the file only by an exact
    /// key: its name resolves to that id, in the same section. A line
    /// whose name matches no id of the file while the file still holds an
    /// id in its section that no line took is `unresolved` (`oracle` is
    /// `None`, `disagree` when its name did resolve): ids are never paired
    /// with lines by count, section or position. Lines the file does not
    /// cover (it holds no spare id in their section) resolve by name.
    pub fn resolve_lines(
        &self,
        lines: &[Line],
        ids: Option<&[(u32, String, Section)]>,
    ) -> Vec<Resolved> {
        let mut out: Vec<Resolved> = lines.iter().map(|l| self.by_name(l)).collect();
        let Some(ids) = ids else { return out };
        let mut left: Vec<Option<&(u32, String, Section)>> = ids.iter().map(Some).collect();
        for r in &mut out {
            let hit = left.iter_mut().find(|x| {
                x.is_some_and(|(_, id, s)| Some(id) == r.oracle.as_ref() && *s == r.line.section)
            });
            if let Some(x) = hit {
                *x = None;
                r.by_name = false;
            }
        }
        for r in out.iter_mut().filter(|r| r.by_name) {
            let spare = left.iter().flatten().any(|(_, _, s)| *s == r.line.section);
            if spare {
                r.disagree = r.oracle.take().is_some();
            }
        }
        out
    }

    fn by_name(&self, l: &Line) -> Resolved {
        let (oracle, nearest) = match self.resolve(&l.name) {
            Ok(id) => (Some(id.to_owned()), Vec::new()),
            Err(n) => (None, n),
        };
        Resolved {
            line: l.clone(),
            oracle,
            by_name: true,
            disagree: false,
            nearest,
        }
    }
}

/// The list [`super::link::link`] takes: each line by its Oracle id (an
/// unresolved line by its name, which `link` refuses as `pool:absent`).
pub fn list_of(lines: &[Resolved]) -> List {
    let key = |r: &Resolved| r.oracle.clone().unwrap_or_else(|| r.line.name.clone());
    let mut list = List::default();
    for r in lines {
        match r.line.section {
            Section::Commander => {
                // Copies past the largest deck add nothing: the list is
                // refused by size either way, and no count allocates.
                let copies = r.line.count.min(super::link::MAX_DECK + 1);
                list.commanders
                    .extend(core::iter::repeat_n(key(r), copies as usize));
            }
            Section::Main => list.main.push((key(r), r.line.count)),
        }
    }
    list
}

/// A card's whole names (`whole`: its one face's name, or its faces
/// joined " // ") or its face names (a card of two or more faces).
fn keys(faces: &[(i64, String)], whole: bool) -> Vec<String> {
    match (faces, whole) {
        ([(_, one)], true) => vec![one.clone()],
        ([_], false) | ([], _) => Vec::new(),
        (_, true) => vec![
            faces
                .iter()
                .map(|(_, f)| f.as_str())
                .collect::<Vec<_>>()
                .join(" // "),
        ],
        (_, false) => faces.iter().map(|(_, f)| f.clone()).collect(),
    }
}

/// Levenshtein distance between `a` and `b`.
fn distance(a: &[char], b: &str) -> usize {
    let mut prev: Vec<usize> = (0..=a.len()).collect();
    let mut cur = vec![0; a.len() + 1];
    for (j, cb) in b.chars().enumerate() {
        cur[0] = j + 1;
        for (i, &ca) in a.iter().enumerate() {
            let sub = prev[i] + usize::from(ca != cb);
            cur[i + 1] = sub.min(prev[i + 1] + 1).min(cur[i] + 1);
        }
        core::mem::swap(&mut prev, &mut cur);
    }
    prev[a.len()]
}

/// Options of the `--decks` command.
#[derive(Clone, Debug, Default)]
pub struct Cli {
    /// List files (a directory stands for its `*.txt`, sorted).
    pub files: Vec<PathBuf>,
    /// Seeds to play (1 to N) at the four-seat table of the first lists.
    pub play: u64,
    /// Turn cap per game.
    pub turns: u32,
    /// JSON report path (outside the repository).
    pub json: Option<PathBuf>,
    /// Counts only: no card names on screen.
    pub counts: bool,
    /// Summary rows printed.
    pub top: usize,
    /// Play only the lines that compile (not the real decks: a smoke test
    /// of the cards that do compile; a blocked commander leaves its seat
    /// without one).
    pub strip: bool,
    /// Stand in for every card that does not compile, per list
    /// ([`super::standins`]); refused with `--strip`.
    pub standins: bool,
}

impl Cli {
    /// Parses `<list>... [--play N] [--turns T] [--json PATH] [--counts]
    /// [--top K] [--strip | --standins]`.
    pub fn parse(args: &[String]) -> Result<Cli, String> {
        let mut c = Cli {
            turns: 240,
            top: 25,
            ..Cli::default()
        };
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut num = |what: &str| -> Result<u64, String> {
                it.next()
                    .and_then(|v| v.parse().ok())
                    .ok_or(format!("{what} wants a number"))
            };
            match a.as_str() {
                "--play" => c.play = num("--play")?,
                "--turns" => c.turns = u32::try_from(num("--turns")?).unwrap_or(u32::MAX),
                "--top" => c.top = usize::try_from(num("--top")?).unwrap_or(usize::MAX),
                "--counts" => c.counts = true,
                "--strip" => c.strip = true,
                "--standins" => c.standins = true,
                "--json" => c.json = Some(it.next().ok_or("--json wants a path")?.into()),
                f => c.files.extend(expand(Path::new(f))?),
            }
        }
        if c.strip && c.standins {
            return Err("--standins and --strip together are refused".into());
        }
        if c.files.is_empty() {
            return Err("no deck list given".into());
        }
        Ok(c)
    }
}

fn expand(p: &Path) -> Result<Vec<PathBuf>, String> {
    if !p.is_dir() {
        return Ok(vec![p.to_path_buf()]);
    }
    let mut v: Vec<_> = std::fs::read_dir(p)
        .map_err(|e| format!("{}: {e}", p.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|f| f.extension().is_some_and(|x| x == "txt"))
        .collect();
    v.sort();
    Ok(v)
}

/// One list file resolved: its stem and lines, by the Oracle ids in a
/// `<stem>.ids.tsv` beside it where those match, else by name.
pub fn read_list(names: &Names, f: &Path) -> Result<(String, Vec<Resolved>), String> {
    let text = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
    let stem = f
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ids = std::fs::read_to_string(f.with_file_name(format!("{stem}.ids.tsv")))
        .ok()
        .map(|t| ids_tsv(&t));
    let lines = parse(&text);
    Ok((stem, names.resolve_lines(&lines, ids.as_deref())))
}

/// Runs the `--decks` command; the exit code (0 fine, 1 a failure line, 2 usage).
pub fn run(args: &[String]) -> u8 {
    let cli = match Cli::parse(args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("gx-bench --decks: {e}");
            return 2;
        }
    };
    match run_with(&cli) {
        Ok(fails) => u8::from(fails),
        Err(e) => {
            eprintln!("gx-bench --decks: {e}");
            1
        }
    }
}

fn run_with(cli: &Cli) -> Result<bool, String> {
    let missing = |e: crate::real::Missing| match e {
        crate::real::Missing::Absent => gx_front::ogram::ABSENT.to_owned(),
        crate::real::Missing::Broken(b) => b,
    };
    let pool = Pool::load().map_err(missing)?;
    let names = Names::load().map_err(missing)?;
    let stock = if cli.standins {
        Some(standins::Stock::load(&pool).map_err(missing)?)
    } else {
        None
    };
    let mut rep = Reporter::new(&pool);
    let mut decks = Vec::new();
    let mut table: Vec<(String, List)> = Vec::new();
    let mut stood = Vec::new();
    for f in &cli.files {
        let (stem, lines) = read_list(&names, f)?;
        let d = rep.report(&stem, &lines);
        print!("{}", render(&d, !cli.counts));
        let (played, head, kept, s) = seat_of(cli, &pool, &mut rep, stock.as_ref(), &d, &lines);
        stood.push(s);
        // The count judges the list a game would start: after stand-ins, the
        // same deck check (CR 903.5b: one copy of a nonbasic card).
        let mut d = d;
        if cli.standins {
            d.link = played.link.clone();
            d.check = played.check.clone();
        }
        if let Some(r) = d.refused() {
            println!("{r} (list {})", d.name);
        }
        match unfit(&played, cli.strip).filter(|_| cli.play > 0) {
            Some(why) => println!("not played: list {}: {why}", d.name),
            None => table.push((head, list_of(&kept))),
        }
        decks.push(d);
    }
    let by_deck: Vec<_> = stood.iter().map(Option::as_ref).collect();
    println!(
        "stand-in stamp: {}",
        super::stamp::Stamp::of(&by_deck).json()
    );
    let s = Summary::of(&decks);
    if decks.len() > 1 {
        print!("{}", render_summary(&s, decks.len(), cli.top));
    }
    let mut runs = Vec::new();
    let mut fail = false;
    if cli.play > 0 {
        let lists: Vec<List> = table.iter().map(|(_, l)| l.clone()).collect();
        let seeds: Vec<u64> = (1..=cli.play).collect();
        let strip = if cli.strip {
            " (stripped: compiling lines only)"
        } else {
            ""
        };
        if lists.is_empty() {
            println!("FAIL play: no list is fit to play");
            fail = true;
        } else {
            let names: Vec<&str> = (0..4)
                .filter_map(|i| table.get(i % table.len()))
                .map(|(n, _)| n.as_str())
                .collect();
            println!("table: {}{strip}", names.join(" "));
            match play(&pool, &lists, &seeds, cli.turns) {
                Ok(r) => runs = r,
                Err(e) => {
                    println!("FAIL play: {e}");
                    fail = true;
                }
            }
        }
        for r in &runs {
            print!("{}", render_run(r));
            fail |= r.stalls > 0;
        }
    }
    if let Some(p) = &cli.json {
        write_outside(p, &json(&decks, &s, &runs))?;
    }
    Ok(fail)
}

/// One list's seat: the report to judge fitness by, its table name and the
/// lines seated. With stand-ins, the list is stood in and re-reported (the
/// stand-in line and its Oracle id pairs print); with `--strip`, only the
/// compiling lines stay. The stand-ins come back for the run's stamp.
fn seat_of(
    cli: &Cli,
    pool: &Pool,
    rep: &mut Reporter<'_>,
    stock: Option<&standins::Stock>,
    d: &DeckReport,
    lines: &[Resolved],
) -> (DeckReport, String, Vec<Resolved>, Option<standins::StoodIn>) {
    let Some(st) = stock else {
        let kept = lines
            .iter()
            .zip(&d.cards)
            .filter(|(_, c)| !cli.strip || c.reasons.is_empty())
            .map(|(l, _)| l.clone())
            .collect();
        return (d.clone(), d.name.clone(), kept, None);
    };
    let s = standins::stand_in(lines, pool, st);
    let after = rep.report(&d.name, &s.lines);
    let ok = s.complete() && after.playable();
    println!("{}", s.line(ok));
    print!("{}", s.render_pairs());
    for f in &s.failures {
        println!("  {f}");
    }
    if !ok {
        println!("  after stand-ins: {}", after.why().join("; "));
    }
    let head = format!("{} ({})", d.name, s.headline());
    let kept = s.lines.clone();
    (after, head, kept, Some(s))
}

/// Refuses a path inside the repository; else writes `text` there.
pub fn write_outside(path: &Path, text: &str) -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .map_err(|e| format!("repository root: {e}"))?;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    let dir = parent
        .canonicalize()
        .map_err(|e| format!("{}: {e}", parent.display()))?;
    if dir.starts_with(&root) {
        return Err(format!(
            "{}: inside the repository, refused",
            path.display()
        ));
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The summary as text: the top `top` reasons and the greedy order.
pub fn render_summary(s: &Summary, decks: usize, top: usize) -> String {
    let mut o = format!(
        "summary: decks={decks} clear={} blocked_cards={} reasons={}\n",
        s.clear,
        s.blocked,
        s.rows.len()
    );
    o += "reason\tcards\tcards_alone\tdecks\tdecks_alone\n";
    for r in s.rows.iter().take(top) {
        o += &format!(
            "{}\t{}\t{}\t{}\t{}\n",
            r.reason, r.cards, r.cards_alone, r.decks, r.alone
        );
    }
    o += "greedy\treason\tcards_compiling\tdecks_clear\n";
    for (i, st) in s.greedy.iter().take(top).enumerate() {
        o += &format!("{}\t{}\t{}\t{}\n", i + 1, st.reason, st.cards, st.decks);
    }
    o
}

/// One seed's line.
pub fn render_run(r: &SeedRun) -> String {
    let losses: Vec<String> = r.losses.iter().map(|(k, h)| format!("{k}:{h}")).collect();
    let mut o = format!(
        "seed {}: turns={} decisions={} casts={} commander_casts={} over={} winners={:#06b} losses={} stalls={} approx={} allocs={} families={}\n",
        r.seed,
        r.turns,
        r.decisions,
        r.casts,
        r.commander_casts,
        r.over,
        r.winners,
        losses.join(","),
        r.stalls,
        r.mana_approx,
        r.allocs,
        r.families.len()
    );
    if r.stalls > 0 {
        o += &format!("FAIL seed {}: {} capacity stalls\n", r.seed, r.stalls);
    }
    o += &format!("  families: {}\n", r.families.join(" "));
    o
}
