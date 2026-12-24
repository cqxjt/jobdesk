//! In-process M01 → M02 contract. Only M01 can attest to final coverage.
//! The worker cannot directly send a completed run, a Job or an approval.
use serde_json::Value;

pub(crate) enum Coverage {
    Observations,
    CompleteListing,
}

pub(crate) struct ObservedPage<'a> {
    pub source: &'a str,
    pub base: &'a str,
    pub run: &'a str,
    pub items: &'a [Value],
    pub coverage: Coverage,
}

#[derive(Default)]
pub(crate) struct Delta {
    pub added: i64,
    pub changed: i64,
    pub duplicate: i64,
}
