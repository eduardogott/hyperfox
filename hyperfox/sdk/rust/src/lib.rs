/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! SDK for Hyperfox native plugins. The wire format is documented in
//! `hyperfox/docs/protocol.md`; plugins in other languages implement that.

pub mod protocol;
mod session;
#[cfg(unix)]
mod surface;

pub use session::{HostEvent, Session};
#[cfg(unix)]
pub use surface::Surface;
