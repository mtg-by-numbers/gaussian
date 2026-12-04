//! One game's output row: a flat JSON object per line, no wall time, a fixed
//! key order, so a file is byte-identical at any worker count.

/// One finished game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub commit: String,
    pub order: String,
    pub seed: u64,
    /// The four seat policies, comma-joined.
    pub seats: String,
    /// `ended`, `deccap`, `turncap`, `panic` or `error`.
    pub outcome: String,
    /// The winning seat positions.
    pub winners: Vec<u8>,
    pub turns: u32,
    pub decisions: u64,
    pub hash: u64,
    pub casts: u32,
    pub commander_casts: u32,
    pub stalls: u32,
    /// Allocations the play loop made outside a signed-off scope (emitted
    /// only when nonzero).
    pub allocs: u32,
    /// The panic or error text.
    pub message: Option<String>,
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o
}

/// A JSON string literal.
pub fn quote(s: &str) -> String {
    format!("\"{}\"", esc(s))
}

impl Row {
    pub fn to_json(&self) -> String {
        let winners: Vec<String> = self.winners.iter().map(u8::to_string).collect();
        let mut o = format!(
            "{{\"commit\":{},\"order\":{},\"seed\":{},\"seats\":{},\"outcome\":{},\"winners\":[{}],\"turns\":{},\"decisions\":{},\"hash\":\"{:016x}\",\"casts\":{},\"commander_casts\":{},\"stalls\":{}",
            quote(&self.commit),
            quote(&self.order),
            self.seed,
            quote(&self.seats),
            quote(&self.outcome),
            winners.join(","),
            self.turns,
            self.decisions,
            self.hash,
            self.casts,
            self.commander_casts,
            self.stalls,
        );
        if self.allocs > 0 {
            o += &format!(",\"allocs\":{}", self.allocs);
        }
        if let Some(m) = &self.message {
            o += &format!(",\"message\":{}", quote(m));
        }
        o.push('}');
        o
    }

    /// Reads a row this module wrote.
    pub fn parse(line: &str) -> Result<Row, String> {
        let mut p = Scan {
            s: line.as_bytes(),
            i: 0,
        };
        p.eat(b'{')?;
        let mut f: Vec<(String, Val)> = Vec::new();
        loop {
            let k = p.string()?;
            p.eat(b':')?;
            f.push((k, p.val()?));
            match p.next()? {
                b',' => {}
                b'}' => break,
                c => return Err(format!("unexpected `{}`", char::from(c))),
            }
        }
        let get = |k: &str| f.iter().find(|(n, _)| n == k).map(|(_, v)| v);
        let s = |k: &str| match get(k) {
            Some(Val::S(v)) => Ok(v.clone()),
            _ => Err(format!("row has no string `{k}`")),
        };
        let n = |k: &str| match get(k) {
            Some(Val::N(v)) => Ok(*v),
            _ => Err(format!("row has no number `{k}`")),
        };
        let winners = match get("winners") {
            Some(Val::A(v)) => v.iter().map(|&x| x as u8).collect(),
            _ => return Err("row has no `winners`".into()),
        };
        Ok(Row {
            commit: s("commit")?,
            order: s("order")?,
            seed: n("seed")?,
            seats: s("seats")?,
            outcome: s("outcome")?,
            winners,
            turns: n("turns")? as u32,
            decisions: n("decisions")?,
            hash: u64::from_str_radix(&s("hash")?, 16).map_err(|e| e.to_string())?,
            casts: n("casts")? as u32,
            commander_casts: n("commander_casts")? as u32,
            stalls: n("stalls")? as u32,
            allocs: n("allocs").unwrap_or(0) as u32,
            message: s("message").ok(),
        })
    }
}

enum Val {
    S(String),
    N(u64),
    A(Vec<u64>),
}

struct Scan<'a> {
    s: &'a [u8],
    i: usize,
}

impl Scan<'_> {
    fn next(&mut self) -> Result<u8, String> {
        let c = *self.s.get(self.i).ok_or("row ends early")?;
        self.i += 1;
        Ok(c)
    }

    fn eat(&mut self, want: u8) -> Result<(), String> {
        match self.next()? {
            c if c == want => Ok(()),
            c => Err(format!(
                "expected `{}`, found `{}`",
                char::from(want),
                char::from(c)
            )),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.eat(b'"')?;
        let mut out = Vec::new();
        loop {
            match self.next()? {
                b'"' => break,
                b'\\' => out.push(match self.next()? {
                    b'n' => b'\n',
                    b't' => b'\t',
                    c => c,
                }),
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|e| e.to_string())
    }

    fn num(&mut self) -> Result<u64, String> {
        let from = self.i;
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[from..self.i])
            .map_err(|e| e.to_string())?
            .parse()
            .map_err(|_| "expected a number".to_owned())
    }

    fn val(&mut self) -> Result<Val, String> {
        match self.s.get(self.i) {
            Some(b'"') => self.string().map(Val::S),
            Some(b'[') => {
                self.i += 1;
                let mut v = Vec::new();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Val::A(v));
                }
                loop {
                    v.push(self.num()?);
                    match self.next()? {
                        b',' => {}
                        b']' => return Ok(Val::A(v)),
                        c => return Err(format!("unexpected `{}`", char::from(c))),
                    }
                }
            }
            _ => self.num().map(Val::N),
        }
    }
}
