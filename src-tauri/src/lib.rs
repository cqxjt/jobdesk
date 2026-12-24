mod bench;
#[path = "modules/jobs/catalog.rs"]
mod catalog;
mod contracts;
mod core;
pub mod documents;
pub mod domain;
pub mod feeds;
pub mod handoff;
pub mod lab;
pub mod learning;
pub mod mailbox;
mod mcp;
pub mod mcp_transport;
pub mod model;
mod modules;
mod policy;
pub mod providers;
pub mod public_search;
pub mod queue;
pub mod research;
pub mod risk;
pub mod service;
pub mod tailoring;
mod task;
pub mod tracking;
pub mod vault;

/// Called before any GUI, workspace, network client or single-instance lock.
pub fn run_local_worker() -> Option<domain::Res<()>> {
    let flag = std::env::args_os().nth(1)?;
    match flag.to_str()? {
        "--analysis-v1" => Some(modules::analysis::worker_stdio()),
        "--browser-observation-v1" => Some(core::observation::stdio()),
        modules::materials::WORKER_FLAG => Some(modules::materials::worker_stdio()),
        _ => None,
    }
}
#[cfg(test)]
use domain::*;
#[cfg(test)]
mod task_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod workflow_tests;
