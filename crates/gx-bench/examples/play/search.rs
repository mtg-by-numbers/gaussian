//! A search seat's keys in a run file: `[[seat]]` beside `policy`,
//! `[seat.search]` and `[seat.eval]`, each read through the one key table
//! [`gx_search::seat::keys`] (see "Search settings" in `runs/README.md`).
//!
//! A key whose feature is built takes any value in its range. A key whose
//! feature is not built yet is reserved: it is read, and any value but its
//! default is refused, so a run file never asks for something it does not
//! get. A feature that lands flips its key to built in the table and in the
//! README.

use gx_search::seat::keys::{self, Section, Settings, Value};

pub use gx_search::seat::keys::{Settings as Search, Strategy, Walk, label};

/// A refused key: the key (to find its line) and the message.
pub type Refusal = (String, String);

/// The tables of one seat, as written: the keys beside `policy`, then
/// `[seat.search]` and `[seat.eval]`.
pub type Tables<'a> = [(Section, Option<&'a toml::Table>); 3];

/// A TOML value as the key table reads it; `None` for a table or a date.
fn value(v: &toml::Value) -> Option<Value> {
    Some(match v {
        toml::Value::Boolean(b) => Value::Bool(*b),
        toml::Value::Integer(n) => Value::Int(*n),
        toml::Value::Float(x) => Value::Decimal(*x),
        toml::Value::String(w) => Value::Word(w.clone()),
        toml::Value::Array(a) if a.iter().all(toml::Value::is_str) => Value::Words(
            a.iter()
                .filter_map(|w| w.as_str().map(str::to_owned))
                .collect(),
        ),
        toml::Value::Array(a) => Value::Row(
            a.iter()
                .map(toml::Value::as_integer)
                .collect::<Option<_>>()?,
        ),
        _ => return None,
    })
}

/// `k = v` of `section` written into `s`.
fn put(s: &mut Settings, section: Section, k: &str, v: &toml::Value) -> Result<(), Refusal> {
    match value(v) {
        Some(v) => keys::set(s, section, k, &v),
        None if keys::key(section, k).is_some() => {
            Err(format!("`{k}` has a value of the wrong type"))
        }
        None => Err(format!("`{k}` is not a key of {}", section.table())),
    }
    .map_err(|m| (k.to_owned(), m))
}

/// Every key of `tables` written over `base`, in table order, then the keys
/// together ([`keys::check`]), or the first refused key.
pub fn read(base: Settings, tables: &Tables) -> Result<Search, Refusal> {
    let mut s = base;
    for (section, t) in tables {
        for (k, v) in t.iter().copied().flatten() {
            put(&mut s, *section, k, v)?;
        }
    }
    keys::check(&s).map_err(|(k, m)| (k.to_owned(), m))?;
    Ok(s)
}

/// `[seat_defaults]` (with `.search` and `.eval`), the file's layer under
/// every seat: reserved, so each key is read and refused unless it leaves
/// the defaults as they are (`runs/README.md`, "Search seat roles and layers").
pub fn read_defaults(tables: &Tables) -> Result<(), Refusal> {
    for (section, t) in tables {
        for (k, v) in t.iter().copied().flatten() {
            let mut s = Settings::DEFAULT;
            put(&mut s, *section, k, v)?;
            if s != Settings::DEFAULT {
                let m = format!(
                    "`{k}` = {v} in [seat_defaults] is not built yet; only its default is accepted (runs/README.md, \"Search seat roles and layers\")"
                );
                return Err((k.clone(), m));
            }
        }
    }
    Ok(())
}

/// `[seat.search]` alone, over the defaults.
pub fn read_search(t: &toml::Table) -> Result<Search, Refusal> {
    read(
        Settings::DEFAULT,
        &[
            (Section::Seat, None),
            (Section::Search, Some(t)),
            (Section::Eval, None),
        ],
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::policies;
    use super::super::runfile::RunFile;
    use super::*;

    fn read(table: &str) -> Result<Search, Refusal> {
        read_search(&toml::from_str(table).expect("parses"))
    }

    /// D26 (SRCH-FLIP-runfile-seat-walk, #2426): a seat that leaves `walk` out
    /// walks with hbot like the pair arm; "heuristic" opts out and is labelled.
    #[test]
    fn search_seat_walks_with_hbot_by_default() {
        let d = read("").unwrap();
        assert_eq!(d.walk, Walk::Hbot);
        assert_eq!(label("search", &d), "search");
        assert_eq!(read("walk = \"hbot\"").unwrap(), d);
        let h = read("walk = \"heuristic\"").unwrap();
        assert_eq!(h.walk, Walk::Heuristic);
        assert_eq!(label("search", &h), "search[walk=heuristic]");
        assert!(read("walk = \"random\"").is_err());
    }

    /// C03: runs/README.md lists every key of the one key table.
    #[test]
    fn readme_lists_every_search_key() {
        let readme = include_str!("../../../../runs/README.md");
        for k in keys::KEYS {
            let row = format!("| `{}` |", k.name);
            assert!(readme.contains(&row), "README lacks `{}`", k.name);
        }
    }

    /// C03b: every suite's seats as main labelled them before the key table,
    /// and search-smoke's settings: the table reads each file as main did.
    #[test]
    fn suites_resolve_as_before() {
        const C: &str = "commander,commander,commander,commander";
        let suites = [
            (include_str!("../../../../runs/smoke.toml"), C),
            (
                include_str!("../../../../runs/search-smoke.toml"),
                "search[sims=8;max_steps=32;limit=4],commander,commander,commander",
            ),
            (
                include_str!("../../../../runs/pairs-smoke.toml"),
                "search[strategy=flat;sims=8;max_steps=32],uniform,uniform,uniform",
            ),
            (
                include_str!("../../../../runs/policy-smoke.toml"),
                "hbot,heuristic,heuristic,heuristic",
            ),
            (include_str!("../../../../runs/continuous.toml"), C),
            (include_str!("../../../../runs/m1-soak.toml"), C),
            (include_str!("../../../../runs/m1-soak-names.toml"), C),
            (include_str!("../../../../runs/stall-1994.toml"), C),
        ];
        for (text, want) in suites {
            let rf = RunFile::parse(Path::new("s.toml"), text, policies()).unwrap();
            let seats: Vec<String> = rf.seats.iter().map(|s| s.label()).collect();
            assert_eq!(seats.join(","), want);
        }
        let rf = RunFile::parse(Path::new("s.toml"), suites[1].0, policies()).unwrap();
        let mut want = Settings::DEFAULT;
        (
            want.config.sims,
            want.config.walk_cap,
            want.config.candidates,
        ) = (8, 32, 4);
        assert_eq!(rf.seats[0].search, Some(want));
    }

    fn file(tail: &str) -> String {
        format!(
            "[run]\nname = \"t\"\ndecks = [\"a\", \"b\", \"c\", \"d\"]\nseeds = [1, 2]\nout = \"o\"\n\n[[seat]]\npolicy = \"search\"\n{tail}"
        )
    }

    /// C03b: the seat's keys beside `policy`, `[seat.eval]` and
    /// `[seat_defaults]` are read through the key table: defaults accepted,
    /// anything else refused with its line; `preset = "fast"` is `sims = 25`.
    #[test]
    fn seat_eval_and_default_layers_are_read() {
        let parse = |t: &str| RunFile::parse(Path::new("f.toml"), t, policies());
        let ok = "base = \"engine\"\nfallback = \"walk\"\nsettle_policy = \"walk\"\nlists = \"exact\"\n\n[seat.eval]\nleaf = \"played\"\nmixer = \"fixed\"\n";
        let d = format!(
            "[seat_defaults]\nlists = \"exact\"\n[seat_defaults.search]\nsims = 100\n\n{}",
            file(ok)
        );
        let rf = parse(&d).unwrap();
        assert_eq!(rf.seats[0].search, Some(Settings::DEFAULT));
        assert_eq!(rf.seats[0].label(), "search");
        let rf = parse(&file("preset = \"fast\"\n")).unwrap();
        assert_eq!(rf.seats[0].label(), "search[sims=25]");
        let rf = parse(&file("preset = \"fast\"\n[seat.search]\nsims = 40\n")).unwrap();
        assert_eq!(
            rf.seats[0].label(),
            "search[sims=40]",
            "[seat.search] overrides the preset"
        );
        for (tail, line, needle) in [
            ("base = \"walk\"\n", 9, "`base` = walk is not built yet"),
            (
                "lists = \"inferred\"\n",
                9,
                "`lists` = inferred is not built yet",
            ),
            (
                "\n[seat.eval]\nmixer = \"phase\"\n",
                11,
                "`mixer` = phase is not built yet",
            ),
            (
                "\n[seat.eval]\nleef = \"played\"\n",
                11,
                "`leef` is not a key of [seat.eval]",
            ),
            ("bse = \"engine\"\n", 9, "`bse` is not a key of [[seat]]"),
            ("preset = \"slow\"\n", 9, "`preset` is one of \"fast\""),
        ] {
            let e = parse(&file(tail)).unwrap_err();
            assert!(
                e.starts_with(&format!("f.toml:{line}:")) && e.contains(needle),
                "{tail}: {e}"
            );
        }
        let e = parse(&format!("[seat_defaults.search]\nsims = 8\n\n{}", file(""))).unwrap_err();
        assert!(
            e.starts_with("f.toml:2:") && e.contains("in [seat_defaults] is not built yet"),
            "{e}"
        );
        let other = file("base = \"engine\"\n").replace("\"search\"", "\"commander\"");
        let e = parse(&other).unwrap_err();
        assert!(e.contains("`base` is for `policy = \"search\"`"), "{e}");
    }
}
