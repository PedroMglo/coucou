//! Ports and pure kernel pieces of the pet runtime.
//!
//! Rule: this crate depends on nothing graphical, no Tauri and no audio (see
//! `docs/adr/0004-pets-core-ports-first.md`). Time, processes and durable
//! storage enter the runtime through the traits here so crash/recovery tests can
//! run without real time or real processes.

pub mod clock;
pub mod process;
pub mod provider;
pub mod store;
pub mod system_access;
