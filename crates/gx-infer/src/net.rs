//! `gx-infer::net`: what a net file's header says about its encoder, and
//! the check loading it makes.
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("Net
//! header"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Types only: no net is loaded here. A net is trained under one encoder;
//! its header names that encoder and carries its schema hash
//! (`gx_encode::Schema::hash`). Before a net evaluates anything, its header
//! is resolved against the registry the caller was handed: an unknown
//! encoder, another hash (the encoder changed since the net was trained)
//! or a hidden encoder asked for by a seat is refused.

use gx_encode::{Registry, ResolveError, Resolved, SeatEncoder};

/// The net file major this crate reads (`gxnet/2`, [`crate::file`]).
pub const NET_FORMAT: u32 = 2;

/// A net file's header: the encoder it was trained under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetHeader {
    /// The header format ([`NET_FORMAT`]).
    pub format: u32,
    /// The encoder's registry name.
    pub encoder: String,
    /// The encoder's schema hash when the net was trained.
    pub encoder_hash: u64,
}

/// Why a net header was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeaderError {
    /// A header format this crate does not read.
    Format(u32),
    /// The registry refused the encoder.
    Encoder(ResolveError),
}

impl NetHeader {
    /// A current-format header for encoder `name` at schema hash `hash`.
    pub fn new(name: &str, hash: u64) -> Self {
        NetHeader {
            format: NET_FORMAT,
            encoder: name.to_owned(),
            encoder_hash: hash,
        }
    }

    /// The encoder this header names, from `reg`; a hidden encoder only
    /// when not `for_seat`.
    pub fn resolve<'r>(
        &self,
        reg: &'r Registry,
        for_seat: bool,
    ) -> Result<Resolved<'r>, HeaderError> {
        if self.format != NET_FORMAT {
            return Err(HeaderError::Format(self.format));
        }
        reg.resolve(&self.encoder, self.encoder_hash, for_seat)
            .map_err(HeaderError::Encoder)
    }

    /// The seat encoder this header names: what a seated net's evaluator
    /// encodes its views with.
    pub fn resolve_seat<'r>(
        &self,
        reg: &'r Registry,
    ) -> Result<&'r (dyn SeatEncoder + Send + Sync), HeaderError> {
        match self.resolve(reg, true)? {
            Resolved::Seat(e) => Ok(e),
            Resolved::Hidden(_) => Err(HeaderError::Encoder(ResolveError::HiddenForSeat)),
        }
    }
}
