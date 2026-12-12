//! `gx-web::book`: a table's program, either the process's Commander
//! program (the pre-made table) or one linked for the table alone
//! ([`crate::pool::Pool::link`]), behind one type so every table of the
//! server is the same `Table<Book>`.
//!
//! Design: [docs/hld/21-web-client.md](../../../docs/hld/21-web-client.md), "Tables".

use std::sync::Arc;

use gx_server::real::RealBook;
use gx_view::ce::part::Program;

/// A table's program. It forwards every `Program` method to its `RealBook`
/// through `gx_view::forward_program!`, defaulted ones included: a method
/// left out answered its default on web tables (landwalk and flex mana
/// were once never applied; `tests/web_book.rs`).
#[derive(Clone)]
pub enum Book {
    /// The process's Commander program, shared by the tables that use it.
    Shared(&'static RealBook),
    /// A program linked for one table, dropped with its last table (a past view shares it).
    Own(Arc<RealBook>),
}

impl Book {
    fn p(&self) -> &RealBook {
        match self {
            Self::Shared(b) => b,
            Self::Own(b) => b,
        }
    }
}

impl Program for Book {
    gx_view::forward_program!(self => self.p());
}
