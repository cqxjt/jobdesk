use super::{read_limited, Res, BAD_REPLY};
use crate::core::process::Worker;
use std::io::Write;

pub(super) fn exchange(request: Vec<u8>) -> Res<Vec<u8>> {
    Worker::Analysis.run(
        || Ok(()),
        move |mut input, output| {
            input.write_all(&request).map_err(|_| BAD_REPLY)?;
            drop(input);
            read_limited(output)
        },
    )
}
