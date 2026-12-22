//! Batch preflight of a public catalog before queue handoff. No vault, network or application access.
use jobdesk::domain::{Job, Rules};
use std::io::{self, BufRead};
fn main() {
    let mut lines = io::stdin().lock().lines();
    let profile = lines
        .next()
        .expect("provide public screening rules")
        .expect("profile");
    let rules: Rules = serde_json::from_str(&profile).expect("invalid profile");
    for line in lines.map_while(Result::ok) {
        let mut job: Job = serde_json::from_str(&line).expect("invalid public position");
        job.refresh(&rules);
        println!("{}", serde_json::to_string(&job.check).unwrap());
    }
}
