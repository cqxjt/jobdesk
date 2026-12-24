use super::{check_size, read_reply, write_frame, Res};
use crate::core::process::Worker;

pub(super) fn exchange(op: u8, body: &[u8]) -> Res<Vec<u8>> {
    check_size(op, body.len())?;
    Worker::Document.run(
        || Ok(()),
        |input, output| {
            write_frame(input, op, body)?;
            read_reply(output, op)
        },
    )
}
