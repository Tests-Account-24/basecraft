//! Clean-room storage layer for `.fmp12` files.
//!
//! Each module implements one storage specification:
//! - [`header`]: STO-01, the header page (page 0);
//! - [`pages`]: STO-02, the page header, page 1 and the page chain.

pub mod header;
pub mod pages;
