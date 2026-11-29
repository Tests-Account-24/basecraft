//! Clean-room storage layer for `.fmp12` files.
//!
//! Each module implements one storage specification:
//! - [`header`]: STO-01, the header page (page 0).

pub mod header;
