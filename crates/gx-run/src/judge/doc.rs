//! `judge::doc`: the regret document (`gx-regret/1`), what the `regret` tool
//! writes and `regret reduce` reads (regret R1b).
//!
//! Design: module map row `gx-run` in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! One JSON document per run, as the census's (`pair::census_doc`): the run's
//! identity once at the top, then one row a line. A row is an array, not an
//! object: its columns are named once in `cols` (and a candidate's in
//! `cand`), so a point costs its numbers and not its keys again. Shares are
//! written to six places (as `leaf_screen` writes its truths), signals as
//! integers; a value with nothing to average is `null`.

use std::fmt::Write as _;

use super::Regret;
use super::walk::{Cand, Row};

/// The schema name.
pub const SCHEMA: &str = "gx-regret/1";

/// A row's columns, in order.
pub const COLS: [&str; 14] = [
    "seed",
    "rotation",
    "arm",
    "seat",
    "k",
    "turn",
    "class",
    "worlds",
    "reference",
    "proposals",
    "raw",
    "cross",
    "relative",
    "cands",
];

/// A candidate's columns, in order.
pub const CAND: [&str; 5] = ["index", "class", "v", "even", "odd"];

/// A regret document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    /// The commit the records replayed at.
    pub commit: String,
    /// The record files.
    pub files: Vec<String>,
    /// The judge, as the command line named it.
    pub judge: String,
    /// The selection, as the command line named it.
    pub select: String,
    /// Games judged, and stalled games left out.
    pub games: u64,
    pub stalled: u64,
    /// The arms' labels; a row's `arm` indexes this list.
    pub arms: Vec<String>,
    /// The registered signals' names when each candidate carries its
    /// signals (R2); empty, and not written, otherwise.
    pub signals: Vec<String>,
    pub rows: Vec<Row>,
}

/// An action class's name (`gx_core::legal::class`).
pub fn class_name(c: u8) -> &'static str {
    use gx_core::legal::class as k;
    match c {
        k::PASS => "pass",
        k::KEEP => "keep",
        k::MULLIGAN => "mulligan",
        k::SPECIAL => "special",
        k::MANA => "mana",
        k::CAST => "cast",
        k::ACTIVATE => "activate",
        k::CHOOSE => "choose",
        k::ORDER => "order",
        k::ATTACK => "attack",
        k::BLOCK => "block",
        k::DONE => "done",
        _ => "other",
    }
}

fn class_of_name(s: &str) -> u8 {
    (0..=255u8).find(|&c| class_name(c) == s).unwrap_or(u8::MAX)
}

/// `s` as a JSON string.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn num(v: Option<f64>) -> String {
    v.map_or_else(|| "null".to_owned(), |x| format!("{x:.6}"))
}

fn cand(c: &Cand) -> String {
    format!(
        "[{},\"{}\",{},{},{}{}]",
        c.index,
        class_name(c.class),
        num(c.v),
        num(c.even),
        num(c.odd),
        c.sig
            .as_ref()
            .map_or_else(String::new, |s| format!(",{}", super::signals::write(s)))
    )
}

fn row(r: &Row) -> String {
    let props: Vec<String> = r.proposals.iter().map(usize::to_string).collect();
    let cands: Vec<String> = r.cands.iter().map(cand).collect();
    let g = r.regret;
    format!(
        "[{},{},{},{},{},{},{},{},{},[{}],{},{},{},[{}]]",
        r.seed,
        r.rotation,
        r.arm,
        r.seat,
        r.k,
        r.turn,
        quote(&r.class),
        r.worlds,
        r.reference
            .map_or_else(|| "null".to_owned(), |x| x.to_string()),
        props.join(","),
        num(g.map(|g| g.raw)),
        num(g.and_then(|g| g.cross)),
        num(g.and_then(|g| g.relative)),
        cands.join(",")
    )
}

fn strings(v: &[String]) -> String {
    let q: Vec<String> = v.iter().map(|s| quote(s)).collect();
    format!("[{}]", q.join(", "))
}

/// The document as JSON, one row a line.
pub fn write(d: &Doc) -> String {
    let names = |v: &[&str]| strings(&v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    let mut out = format!(
        "{{\n  \"schema\": \"{SCHEMA}\",\n  \"commit\": {},\n  \"files\": {},\n  \
         \"judge\": {},\n  \"select\": {},\n  \"games\": {},\n  \"stalled\": {},\n  \
         \"arms\": {},\n  \"cols\": {},\n  \"cand\": {},{}\n  \"rows\": [",
        quote(&d.commit),
        strings(&d.files),
        quote(&d.judge),
        quote(&d.select),
        d.games,
        d.stalled,
        strings(&d.arms),
        names(&COLS),
        names(&CAND),
        if d.signals.is_empty() {
            String::new()
        } else {
            format!(
                "\n  \"signals\": {},\n  \"sig\": {},",
                strings(&d.signals),
                names(&super::signals::COLS)
            )
        }
    );
    for (i, r) in d.rows.iter().enumerate() {
        let sep = if i == 0 { "" } else { "," };
        let _ = write!(out, "{sep}\n    {}", row(r));
    }
    out.push_str("\n  ]\n}\n");
    out
}

/// A JSON value.
#[derive(Debug, PartialEq)]
pub enum J {
    Null,
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

struct P<'a>(&'a [u8], usize);

impl P<'_> {
    fn ws(&mut self) {
        while self.0.get(self.1).is_some_and(u8::is_ascii_whitespace) {
            self.1 += 1;
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.ws();
        if self.0.get(self.1) != Some(&b'"') {
            return Err(format!("byte {}: expected a string", self.1));
        }
        self.1 += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.0.get(self.1).ok_or("an unclosed string")?;
            self.1 += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = *self.0.get(self.1).ok_or("an unclosed string")?;
                    self.1 += 1;
                    if e == b'u' {
                        let hex = self.0.get(self.1..self.1 + 4).ok_or("a short \\u")?;
                        let hex = std::str::from_utf8(hex).unwrap_or("");
                        let v = u32::from_str_radix(hex, 16).map_err(|_| "a bad \\u")?;
                        let mut b = [0; 4];
                        out.extend(char::from_u32(v).unwrap_or('?').encode_utf8(&mut b).bytes());
                        self.1 += 4;
                    } else {
                        out.push(e);
                    }
                }
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|e| e.to_string())
    }
    /// Items up to `end`, each read by `item`.
    fn items(
        &mut self,
        end: u8,
        mut item: impl FnMut(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        self.1 += 1;
        loop {
            self.ws();
            match self.0.get(self.1) {
                Some(&c) if c == end => {
                    self.1 += 1;
                    return Ok(());
                }
                Some(b',') => self.1 += 1,
                None => return Err("an unclosed list".to_owned()),
                _ => item(self)?,
            }
        }
    }
    fn value(&mut self) -> Result<J, String> {
        self.ws();
        match self.0.get(self.1) {
            Some(b'"') => self.string().map(J::Str),
            Some(b'[') => {
                let mut v = Vec::new();
                self.items(b']', |p| {
                    v.push(p.value()?);
                    Ok(())
                })?;
                Ok(J::Arr(v))
            }
            Some(b'{') => {
                let mut v = Vec::new();
                self.items(b'}', |p| {
                    let k = p.string()?;
                    p.ws();
                    if p.0.get(p.1) != Some(&b':') {
                        return Err(format!("byte {}: expected ':'", p.1));
                    }
                    p.1 += 1;
                    v.push((k, p.value()?));
                    Ok(())
                })?;
                Ok(J::Obj(v))
            }
            _ if self.0[self.1..].starts_with(b"null") => {
                self.1 += 4;
                Ok(J::Null)
            }
            _ => {
                let start = self.1;
                let numeric = |c: &u8| c.is_ascii_digit() || b"+-.eE".contains(c);
                while self.0.get(self.1).is_some_and(numeric) {
                    self.1 += 1;
                }
                let s = std::str::from_utf8(&self.0[start..self.1]).unwrap_or("");
                s.parse()
                    .map(J::Num)
                    .map_err(|_| format!("byte {start}: expected a value"))
            }
        }
    }
}

/// Reads one JSON value.
pub fn parse(src: &str) -> Result<J, String> {
    P(src.as_bytes(), 0).value()
}

/// The field `k` of an object.
pub fn field<'j>(o: &'j J, k: &str) -> Result<&'j J, String> {
    match o {
        J::Obj(v) => v
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v)
            .ok_or_else(|| format!("no {k:?}")),
        _ => Err(format!("{k:?}: not in an object")),
    }
}

/// A list's items.
pub fn arr(j: &J) -> Result<&[J], String> {
    match j {
        J::Arr(v) => Ok(v),
        _ => Err(format!("{j:?}: not a list")),
    }
}

/// A number, or `None` for `null`.
pub fn opt(j: &J) -> Result<Option<f64>, String> {
    match j {
        J::Num(x) => Ok(Some(*x)),
        J::Null => Ok(None),
        _ => Err(format!("{j:?}: not a number")),
    }
}

/// A count.
pub fn count(j: &J) -> Result<u64, String> {
    match opt(j)? {
        Some(x) if x >= 0.0 && x.fract() == 0.0 => Ok(x as u64),
        _ => Err(format!("{j:?}: not a count")),
    }
}

/// A string.
pub fn text(j: &J) -> Result<String, String> {
    match j {
        J::Str(s) => Ok(s.clone()),
        _ => Err(format!("{j:?}: not a string")),
    }
}

/// Column `i` of an array row.
pub fn col(v: &[J], i: usize) -> Result<&J, String> {
    v.get(i).ok_or_else(|| format!("a row without column {i}"))
}

fn cand_of(j: &J) -> Result<Cand, String> {
    let v = arr(j)?;
    let c = Cand {
        index: count(col(v, 0)?)? as u16,
        class: class_of_name(&text(col(v, 1)?)?),
        v: opt(col(v, 2)?)?,
        even: opt(col(v, 3)?)?,
        odd: opt(col(v, 4)?)?,
        sig: v.get(5).map(super::signals::read).transpose()?,
    };
    Ok(c)
}

fn row_of(j: &J) -> Result<Row, String> {
    let v = arr(j)?;
    let n = |i| count(col(v, i)?);
    let raw = opt(col(v, 10)?)?;
    let regret = raw.map(|raw| -> Result<Regret, String> {
        Ok(Regret {
            raw,
            cross: opt(col(v, 11)?)?,
            relative: opt(col(v, 12)?)?,
        })
    });
    let proposals = arr(col(v, 9)?)?
        .iter()
        .map(|p| count(p).map(|x| x as usize));
    Ok(Row {
        seed: n(0)?,
        rotation: n(1)? as u8,
        arm: n(2)? as u8,
        seat: n(3)? as u8,
        k: n(4)?,
        turn: n(5)? as u32,
        class: text(col(v, 6)?)?,
        worlds: n(7)? as u32,
        reference: opt(col(v, 8)?)?.map(|x| x as usize),
        proposals: proposals.collect::<Result<_, _>>()?,
        regret: regret.transpose()?,
        cands: arr(col(v, 13)?)?
            .iter()
            .map(cand_of)
            .collect::<Result<_, _>>()?,
    })
}

/// Reads a document [`write`] wrote; refuses another schema by name.
pub fn read(src: &str) -> Result<Doc, String> {
    let top = parse(src)?;
    if text(field(&top, "schema")?)? != SCHEMA {
        return Err(format!("not a {SCHEMA} document"));
    }
    let strs = |k: &str| -> Result<Vec<String>, String> {
        arr(field(&top, k)?)?.iter().map(text).collect()
    };
    Ok(Doc {
        commit: text(field(&top, "commit")?)?,
        files: strs("files")?,
        judge: text(field(&top, "judge")?)?,
        select: text(field(&top, "select")?)?,
        games: count(field(&top, "games")?)?,
        stalled: count(field(&top, "stalled")?)?,
        arms: strs("arms")?,
        signals: match field(&top, "signals") {
            Ok(_) => strs("signals")?,
            Err(_) => Vec::new(),
        },
        rows: arr(field(&top, "rows")?)?
            .iter()
            .map(row_of)
            .collect::<Result<_, _>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(seed: u64, raw: Option<f64>) -> Row {
        let c = |index, class, v: Option<f64>| Cand {
            index,
            class,
            v,
            even: v.map(|v| v - 0.125),
            odd: None,
            sig: None,
        };
        Row {
            seed,
            rotation: 2,
            arm: 1,
            seat: 3,
            k: 4321,
            turn: 9,
            class: "attack.own.attackers.empty".to_owned(),
            worlds: 64,
            reference: Some(2),
            proposals: vec![0, 3],
            regret: raw.map(|raw| Regret {
                raw,
                cross: None,
                relative: Some(-0.03125),
            }),
            cands: vec![
                c(5, 0x70, Some(0.25)),
                c(0, 0xF0, None),
                c(7, 0x30, Some(0.5)),
            ],
        }
    }

    #[test]
    fn a_document_reads_back_to_its_rows_and_bytes() {
        let d = Doc {
            commit: "abc".to_owned(),
            files: vec!["target/a \"b\".gxgame".to_owned()],
            judge: "playouts:64:hbot".to_owned(),
            select: "all".to_owned(),
            games: 3,
            stalled: 1,
            arms: vec!["hbot".to_owned(), "search-tree-25".to_owned()],
            signals: Vec::new(),
            rows: vec![row(7, Some(0.25)), row(8, None)],
        };
        let text = write(&d);
        assert_eq!(read(&text), Ok(d.clone()));
        assert!(!text.contains("signals"), "off: not written");
        // With signals (R2): a candidate carries them, and the names are written.
        let mut s = d.clone();
        s.signals = super::super::signals::names().map(str::to_owned).to_vec();
        s.rows[0].cands[0].sig = Some(super::super::signals::Sig {
            over: false,
            live: 0b1011,
            settled: 3,
            x: core::array::from_fn(|k| core::array::from_fn(|i| (k * 10 + i) as i64 - 2)),
            leaf: 21_845,
        });
        assert_eq!(read(&write(&s)), Ok(s));
        assert_eq!(text.lines().filter(|l| l.starts_with("    [")).count(), 2);
        assert!(read(&text.replace(SCHEMA, "gx-census/1")).is_err());
        assert_eq!(read(&write(&Doc::default())), Ok(Doc::default()));
    }

    #[test]
    fn every_class_has_a_name_that_reads_back() {
        let named = (0..=255u8).filter(|&c| class_name(c) != "other");
        assert_eq!(named.clone().count(), 12);
        for c in named {
            assert_eq!(class_of_name(class_name(c)), c);
        }
    }
}
