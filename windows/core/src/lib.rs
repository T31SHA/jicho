//! Event and approval rules shared by the Windows, Linux, and Android clients.
//!
//! Nothing here talks to a socket, a phone, or a disk. The island and the
//! Android app call in once they speak hook protocol v2. Until then this crate
//! is the tested core those clients will use.

pub mod approvals;
pub mod events;
pub mod ingest;
pub mod store;
pub mod pairing_v2;
pub mod frames;
pub mod policy;
pub mod providers;
pub mod routing;
pub mod spend;
pub mod push;
pub mod taint;

pub use approvals::{ApprovalEngine, ApprovalReq, RejectReason, Resolution, Risk, Scope};
pub use events::{decay, reduce, Kind, Phase};
