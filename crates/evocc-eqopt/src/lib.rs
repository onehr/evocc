//! Equality optimization over EvoIR.
//!
//! This crate owns the e-graph dependency. The EvoIR crate remains the
//! optimizer-independent authority for IR types, validation, text and
//! interpretation.

mod chain;
mod eligibility;
mod evp1;
mod guard_attribution;
pub mod known_bits;
mod persistent;
pub mod policy;
pub mod registry;
mod registry_table;
mod scalar_eq;
mod seed_facts;

pub use chain::*;
pub use evp1::*;
pub use guard_attribution::{guard_size_attribution, GuardSizeAttribution};
pub use persistent::*;
pub use policy::{
    policy_by_name, shipped_policies, CostAxis, CostFunction, CostModel, ExtractionPolicy,
    OperatorWeights, RegistryCeiling, SchedulePolicy,
};
pub use scalar_eq::*;
pub use seed_facts::{seed_fact_agreement, SeedFactAgreement};
