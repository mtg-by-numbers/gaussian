use core::fmt;

use super::{MAX_DECK_CARDS, MAX_DECK_NAME, MAX_SEATS};

/// Error returned when parsing a start-file JSON line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartParseError {
    Syntax,
    MissingField,
    UnsupportedSchema,
    TooManySeats,
    TooManyCards,
    DeckNameTooLong,
    InvalidNumber,
    TrailingData,
}

impl fmt::Display for StartParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::Syntax => "invalid JSON syntax",
            Self::MissingField => "missing required field",
            Self::UnsupportedSchema => "unsupported schema version",
            Self::TooManySeats => "more than 8 seats",
            Self::TooManyCards => "more than 128 cards in seat",
            Self::DeckNameTooLong => "deck name exceeds 128 bytes",
            Self::InvalidNumber => "invalid integer",
            Self::TrailingData => "trailing data after JSON object",
        };
        f.write_str(msg)
    }
}

/// One seat's deal from a start-file line. Cards are stored contiguously as
/// `commanders ++ hand ++ library`, so a card's `pos` is its index in `cards`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartSeat {
    pub deck_buf: [u8; MAX_DECK_NAME],
    pub deck_len: u8,
    pub cards: [u16; MAX_DECK_CARDS],
    pub commanders_len: u8,
    pub hand_len: u8,
    pub library_len: u8,
}

impl Default for StartSeat {
    fn default() -> Self {
        Self::empty()
    }
}

impl StartSeat {
    /// An empty seat deal.
    pub const fn empty() -> Self {
        Self {
            deck_buf: [0; MAX_DECK_NAME],
            deck_len: 0,
            cards: [0; MAX_DECK_CARDS],
            commanders_len: 0,
            hand_len: 0,
            library_len: 0,
        }
    }

    /// The seat's deck file name.
    pub fn deck(&self) -> &str {
        core::str::from_utf8(&self.deck_buf[..usize::from(self.deck_len)]).unwrap_or("")
    }

    /// Commander deck indices (`pos` `0..commanders_len`).
    pub fn commanders(&self) -> &[u16] {
        &self.cards[..usize::from(self.commanders_len)]
    }

    /// Opening hand deck indices.
    pub fn hand(&self) -> &[u16] {
        let a = usize::from(self.commanders_len);
        let b = a + usize::from(self.hand_len);
        &self.cards[a..b]
    }

    /// Library deck indices, top first.
    pub fn library(&self) -> &[u16] {
        let a = usize::from(self.commanders_len) + usize::from(self.hand_len);
        let b = a + usize::from(self.library_len);
        &self.cards[a..b]
    }

    /// All dealt cards (`commanders ++ hand ++ library`).
    pub fn all_cards(&self) -> &[u16] {
        let n = usize::from(self.commanders_len)
            + usize::from(self.hand_len)
            + usize::from(self.library_len);
        &self.cards[..n]
    }
}

/// One game's deal parsed from a start-file JSON line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartGame {
    pub schema: u32,
    pub game: u32,
    pub seed: u64,
    pub first: u8,
    pub life: i32,
    pub seat_count: u8,
    pub seats: [StartSeat; MAX_SEATS],
}

impl StartGame {
    /// Active seats in this game.
    pub fn seats(&self) -> &[StartSeat] {
        &self.seats[..usize::from(self.seat_count)]
    }

    /// Parses one JSON Lines record into a [`StartGame`] without allocating.
    pub fn parse(line: &str) -> Result<Self, StartParseError> {
        let mut p = JsonCursor::new(line.as_bytes());
        p.expect(b'{')?;
        let mut schema = None;
        let mut game = None;
        let mut seed_val = None;
        let mut first = None;
        let mut life = None;
        let mut seats = [StartSeat::empty(); MAX_SEATS];
        let mut seat_count: u8 = 0;
        let mut has_seats = false;
        let mut need_comma = false;
        while !p.eat(b'}') {
            if need_comma {
                p.expect(b',')?;
            }
            need_comma = true;
            let key = p.read_str()?;
            p.expect(b':')?;
            match key {
                b"schema" => schema = Some(p.read_u64()? as u32),
                b"game" => game = Some(p.read_u64()? as u32),
                b"seed" => seed_val = Some(p.read_u64()?),
                b"first" => first = Some(p.read_u8()?),
                b"life" => life = Some(p.read_i32()?),
                b"seats" => {
                    seat_count = p.read_seats(&mut seats)?;
                    has_seats = true;
                }
                _ => p.skip_value()?,
            }
        }
        p.skip_ws();
        if !p.at_end() {
            return Err(StartParseError::TrailingData);
        }
        let schema = schema.ok_or(StartParseError::MissingField)?;
        if schema != 1 {
            return Err(StartParseError::UnsupportedSchema);
        }
        if !has_seats {
            return Err(StartParseError::MissingField);
        }
        Ok(Self {
            schema,
            game: game.ok_or(StartParseError::MissingField)?,
            seed: seed_val.ok_or(StartParseError::MissingField)?,
            first: first.ok_or(StartParseError::MissingField)?,
            life: life.ok_or(StartParseError::MissingField)?,
            seat_count,
            seats,
        })
    }

    /// Formats this game as one JSON Lines record (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(
            out,
            "{{\"schema\":{},\"game\":{},\"seed\":{},\"first\":{},\"life\":{},\"seats\":[",
            self.schema, self.game, self.seed, self.first, self.life
        )?;
        for (i, s) in self.seats().iter().enumerate() {
            if i > 0 {
                out.write_char(',')?;
            }
            write!(out, "{{\"deck\":\"{}\",\"commanders\":", s.deck())?;
            write_u16_json_array(out, s.commanders())?;
            out.write_str(",\"hand\":")?;
            write_u16_json_array(out, s.hand())?;
            out.write_str(",\"library\":")?;
            write_u16_json_array(out, s.library())?;
            out.write_char('}')?;
        }
        out.write_str("]}")
    }
}

fn write_u16_json_array<W: fmt::Write>(out: &mut W, items: &[u16]) -> fmt::Result {
    out.write_char('[')?;
    for (i, &v) in items.iter().enumerate() {
        if i > 0 {
            out.write_char(',')?;
        }
        write!(out, "{v}")?;
    }
    out.write_char(']')
}

struct JsonCursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.buf.len()
    }

    fn skip_ws(&mut self) {
        while self.pos < self.buf.len()
            && matches!(self.buf[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.buf.get(self.pos).copied()
    }

    fn eat(&mut self, ch: u8) -> bool {
        self.skip_ws();
        if self.buf.get(self.pos) == Some(&ch) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, ch: u8) -> Result<(), StartParseError> {
        if self.eat(ch) {
            Ok(())
        } else {
            Err(StartParseError::Syntax)
        }
    }

    fn read_str(&mut self) -> Result<&'a [u8], StartParseError> {
        self.expect(b'"')?;
        let start = self.pos;
        while self.pos < self.buf.len() {
            match self.buf[self.pos] {
                b'"' => {
                    let s = &self.buf[start..self.pos];
                    self.pos += 1;
                    return Ok(s);
                }
                b'\\' => return Err(StartParseError::Syntax),
                _ => self.pos += 1,
            }
        }
        Err(StartParseError::Syntax)
    }

    fn read_u64(&mut self) -> Result<u64, StartParseError> {
        self.skip_ws();
        let start = self.pos;
        let mut val: u64 = 0;
        while self.pos < self.buf.len() && self.buf[self.pos].is_ascii_digit() {
            let d = u64::from(self.buf[self.pos] - b'0');
            val = val
                .checked_mul(10)
                .and_then(|v| v.checked_add(d))
                .ok_or(StartParseError::InvalidNumber)?;
            self.pos += 1;
        }
        if self.pos == start {
            return Err(StartParseError::InvalidNumber);
        }
        Ok(val)
    }

    fn read_u8(&mut self) -> Result<u8, StartParseError> {
        u8::try_from(self.read_u64()?).map_err(|_| StartParseError::InvalidNumber)
    }

    fn read_i32(&mut self) -> Result<i32, StartParseError> {
        self.skip_ws();
        let neg = if self.buf.get(self.pos) == Some(&b'-') {
            self.pos += 1;
            true
        } else {
            false
        };
        let mag = self.read_u64()?;
        if neg {
            if mag == (i32::MAX as u64) + 1 {
                Ok(i32::MIN)
            } else {
                i32::try_from(mag)
                    .map(|v| -v)
                    .map_err(|_| StartParseError::InvalidNumber)
            }
        } else {
            i32::try_from(mag).map_err(|_| StartParseError::InvalidNumber)
        }
    }

    fn read_u16_array(&mut self, dst: &mut [u16; MAX_DECK_CARDS]) -> Result<u8, StartParseError> {
        self.expect(b'[')?;
        let mut n = 0usize;
        let mut need_comma = false;
        while !self.eat(b']') {
            if need_comma {
                self.expect(b',')?;
            }
            need_comma = true;
            if n >= MAX_DECK_CARDS {
                return Err(StartParseError::TooManyCards);
            }
            dst[n] = u16::try_from(self.read_u64()?).map_err(|_| StartParseError::InvalidNumber)?;
            n += 1;
        }
        Ok(n as u8)
    }

    fn read_seat(&mut self) -> Result<StartSeat, StartParseError> {
        self.expect(b'{')?;
        let mut seat = StartSeat::empty();
        let mut has_deck = false;
        let mut cmd = [0u16; MAX_DECK_CARDS];
        let mut cmd_n: u8 = 0;
        let mut hand = [0u16; MAX_DECK_CARDS];
        let mut hand_n: u8 = 0;
        let mut lib = [0u16; MAX_DECK_CARDS];
        let mut lib_n: u8 = 0;
        let mut need_comma = false;
        while !self.eat(b'}') {
            if need_comma {
                self.expect(b',')?;
            }
            need_comma = true;
            let key = self.read_str()?;
            self.expect(b':')?;
            match key {
                b"deck" => {
                    let s = self.read_str()?;
                    if s.len() > MAX_DECK_NAME {
                        return Err(StartParseError::DeckNameTooLong);
                    }
                    seat.deck_buf[..s.len()].copy_from_slice(s);
                    seat.deck_len = s.len() as u8;
                    has_deck = true;
                }
                b"commanders" => cmd_n = self.read_u16_array(&mut cmd)?,
                b"hand" => hand_n = self.read_u16_array(&mut hand)?,
                b"library" => lib_n = self.read_u16_array(&mut lib)?,
                _ => self.skip_value()?,
            }
        }
        if !has_deck {
            return Err(StartParseError::MissingField);
        }
        let (c, h, l) = (usize::from(cmd_n), usize::from(hand_n), usize::from(lib_n));
        if c + h + l > MAX_DECK_CARDS {
            return Err(StartParseError::TooManyCards);
        }
        seat.cards[..c].copy_from_slice(&cmd[..c]);
        seat.cards[c..c + h].copy_from_slice(&hand[..h]);
        seat.cards[c + h..c + h + l].copy_from_slice(&lib[..l]);
        seat.commanders_len = cmd_n;
        seat.hand_len = hand_n;
        seat.library_len = lib_n;
        Ok(seat)
    }

    fn read_seats(&mut self, dst: &mut [StartSeat; MAX_SEATS]) -> Result<u8, StartParseError> {
        self.expect(b'[')?;
        let mut n = 0usize;
        let mut need_comma = false;
        while !self.eat(b']') {
            if need_comma {
                self.expect(b',')?;
            }
            need_comma = true;
            if n >= MAX_SEATS {
                return Err(StartParseError::TooManySeats);
            }
            dst[n] = self.read_seat()?;
            n += 1;
        }
        Ok(n as u8)
    }

    fn skip_value(&mut self) -> Result<(), StartParseError> {
        match self.peek().ok_or(StartParseError::Syntax)? {
            b'"' => {
                self.read_str()?;
                Ok(())
            }
            b'{' => self.skip_delimited(b'}', true),
            b'[' => self.skip_delimited(b']', false),
            _ => {
                while self.pos < self.buf.len()
                    && !matches!(
                        self.buf[self.pos],
                        b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n'
                    )
                {
                    self.pos += 1;
                }
                Ok(())
            }
        }
    }

    fn skip_delimited(&mut self, close: u8, object: bool) -> Result<(), StartParseError> {
        self.pos += 1;
        let mut need_comma = false;
        while !self.eat(close) {
            if need_comma {
                self.expect(b',')?;
            }
            need_comma = true;
            if object {
                self.read_str()?;
                self.expect(b':')?;
            }
            self.skip_value()?;
        }
        Ok(())
    }
}
