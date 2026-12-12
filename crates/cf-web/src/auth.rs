//! Auth helpers — the real implementation lives in the `cf-auth` crate.
//!
//! Only a re-export here: web code used to use `crate::auth::…`; keep `cf-auth`
//! as the single source of truth.

pub use cf_auth::*;
