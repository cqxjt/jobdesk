//! One short lived child per page. Only the typed public request crosses stdin.
use super::extensions::Manifest;
use crate::{
    contracts::source_v1::{self, Output, Request},
    domain::Res,
};
use std::{
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) fn read_page(manifest: &Manifest, request: &Request, stop: &AtomicBool) -> Res<Output> {
    super::process::Worker::Search(manifest.page_timeout()?).run(
        || {
            if stop.load(Ordering::Acquire) {
                Err("采集已暂停".into())
            } else {
                Ok(())
            }
        },
        |input, output| {
            serde_json::to_writer(input, request).map_err(|_| "发送采集请求失败")?;
            let mut raw = vec![];
            output
                .take(source_v1::REPLY_LIMIT + 1)
                .read_to_end(&mut raw)
                .map_err(|_| "采集进程中断，保留上页断点")?;
            if raw.len() as u64 > source_v1::REPLY_LIMIT {
                return Err("本页数据过大，已停止该来源".into());
            }
            source_v1::decode(&raw)
        },
    )
}
