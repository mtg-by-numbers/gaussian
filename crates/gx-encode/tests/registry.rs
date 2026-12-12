//! The registry (22 "Registry and resolve"): a value, not a global;
//! refusals are errors, never panics; `list` is sorted; `resolve` refuses
//! an unknown name, a hash mismatch and a hidden encoder for a seat, each
//! with its own error.

gx_alloc::install!();

use gx_encode::rows::{ROWS_1, Rows1};
use gx_encode::schema::{Block, Col, Elem, Rows, Schema};
use gx_encode::view::{Board, Pending, SeatView};
use gx_encode::{
    EncodeError, HiddenEncoder, Out, RegisterError, Registry, ResolveError, Resolved, SeatEncoder,
};

/// A seat encoder whose schema is chosen per test.
struct Named(Schema);

impl SeatEncoder for Named {
    fn schema(&self) -> &Schema {
        &self.0
    }
    fn encode(&self, _v: &SeatView<'_>, out: &mut Out<'_>) -> Result<(), EncodeError> {
        out.check(&self.0)
    }
    fn encode_options(
        &self,
        _v: &SeatView<'_>,
        p: &Pending<'_>,
        _out: &mut [i32],
    ) -> Result<usize, EncodeError> {
        Ok(p.codes.len())
    }
}

/// A hidden encoder whose schema is chosen per test.
struct Hidden(Schema);

impl HiddenEncoder for Hidden {
    fn schema(&self) -> &Schema {
        &self.0
    }
    fn encode(&self, _b: &Board<'_>, _seat: u8, out: &mut Out<'_>) -> Result<(), EncodeError> {
        out.check(&self.0)
    }
    fn encode_options(
        &self,
        _b: &Board<'_>,
        p: &Pending<'_>,
        _out: &mut [i32],
    ) -> Result<usize, EncodeError> {
        Ok(p.codes.len())
    }
}

const ONE_COL: [Col; 1] = [Col::new("v", Elem::Num)];
const OPT_COL: [Col; 1] = [Col::new("c", Elem::Id)];

const ONE: [Block; 1] = [Block {
    name: "x",
    cols: &ONE_COL,
    rows: Rows::Fixed(1),
}];

const fn schema(name: &'static str, hidden: bool) -> Schema {
    Schema {
        name,
        version: 1,
        blocks: &ONE,
        options: Block {
            name: "o",
            cols: &OPT_COL,
            rows: Rows::Max(8),
        },
        hidden,
    }
}

#[test]
fn builtin_holds_the_reference_encoders() {
    let r = Registry::builtin();
    let names: Vec<&str> = r.list().iter().map(|e| e.schema().name).collect();
    assert_eq!(names, ["rows/1", "rows/2", "rows/4"]);
    let e = r.resolve_seat("rows/1", ROWS_1.hash()).expect("resolves");
    assert_eq!(e.schema(), &ROWS_1);
    assert_eq!(Rows1.schema().hash(), ROWS_1.hash());
}

#[test]
fn register_refuses_with_errors() {
    let mut r = Registry::new();
    assert_eq!(
        r.register_seat(Box::new(Named(schema("", false)))),
        Err(RegisterError::EmptyName)
    );
    r.register_seat(Box::new(Named(schema("a", false))))
        .expect("first");
    assert_eq!(
        r.register_seat(Box::new(Named(schema("a", false)))),
        Err(RegisterError::Duplicate("a"))
    );
    assert_eq!(
        r.register_hidden(Box::new(Hidden(schema("a", true)))),
        Err(RegisterError::Duplicate("a")),
        "one name space for both kinds"
    );
    assert_eq!(
        r.register_seat(Box::new(Named(schema("b", true)))),
        Err(RegisterError::HiddenFlag("b")),
        "a hidden schema through the seat trait"
    );
    assert_eq!(
        r.register_hidden(Box::new(Hidden(schema("c", false)))),
        Err(RegisterError::HiddenFlag("c"))
    );
    static BAD: [Block; 1] = [Block {
        cols: &[],
        ..ONE[0]
    }];
    let bad = Schema {
        blocks: &BAD,
        ..schema("d", false)
    };
    assert!(matches!(
        r.register_seat(Box::new(Named(bad))),
        Err(RegisterError::Malformed("d", _))
    ));
    assert_eq!(r.list().len(), 1, "refusals register nothing");
}

#[test]
fn list_is_sorted_and_lookup_finds() {
    let mut r = Registry::new();
    for n in ["m", "c", "x", "a"] {
        r.register_seat(Box::new(Named(schema(n, false))))
            .expect("registers");
    }
    r.register_hidden(Box::new(Hidden(schema("h", true))))
        .expect("registers");
    let names: Vec<&str> = r.list().iter().map(|e| e.schema().name).collect();
    assert_eq!(names, ["a", "c", "h", "m", "x"]);
    assert_eq!(r.lookup("c").map(|e| e.schema().name), Some("c"));
    assert!(r.lookup("q").is_none());
}

#[test]
fn resolve_refuses_unknown_mismatch_and_hidden_for_seat() {
    let mut r = Registry::new();
    let s = schema("s", false);
    let h = schema("h", true);
    r.register_seat(Box::new(Named(s))).expect("registers");
    r.register_hidden(Box::new(Hidden(h))).expect("registers");
    assert_eq!(
        r.resolve("nope", s.hash(), true).err(),
        Some(ResolveError::Unknown)
    );
    assert_eq!(
        r.resolve("s", s.hash() ^ 1, true).err(),
        Some(ResolveError::HashMismatch {
            want: s.hash() ^ 1,
            have: s.hash()
        })
    );
    assert_eq!(
        r.resolve("h", h.hash(), true).err(),
        Some(ResolveError::HiddenForSeat)
    );
    assert_eq!(
        r.resolve_seat("h", h.hash()).err(),
        Some(ResolveError::HiddenForSeat)
    );
    assert!(matches!(
        r.resolve("s", s.hash(), true),
        Ok(Resolved::Seat(_))
    ));
    assert!(matches!(
        r.resolve("s", s.hash(), false),
        Ok(Resolved::Seat(_))
    ));
    assert!(matches!(
        r.resolve("h", h.hash(), false),
        Ok(Resolved::Hidden(_))
    ));
}
