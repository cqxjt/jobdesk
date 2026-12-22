//! Desktop-only, read-only aggregate counts. No external job text or caller-supplied paths.
use crate::domain::Res;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File, Metadata},
    io::{ErrorKind, Read},
    path::Path,
};

const MAX_BYTES: u64 = 4096;
const INVALID: &str = "岗位对照进度无效";
const UNAVAILABLE: &str = "暂时无法读取岗位对照进度";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Counts {
    schema: u32,
    total: u32,
    local: u32,
    model: u32,
    batches: u32,
    done: u32,
    keep: u32,
    review: u32,
    reject: u32,
    missing: u32,
    intern: u32,
}

fn parse(bytes: &[u8]) -> Res<Value> {
    if bytes.len() > MAX_BYTES as usize
        || bytes.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{')
    {
        return Err(INVALID.into());
    }
    let c: Counts = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    let processed = u64::from(c.local) + u64::from(c.model);
    let classified = [c.keep, c.review, c.reject, c.missing, c.intern]
        .into_iter()
        .map(u64::from)
        .sum::<u64>();
    if c.schema != 1
        || !(1..=10_000_000).contains(&c.total)
        || processed > u64::from(c.total)
        || c.done > c.batches
        || c.batches > c.total
        || classified != processed
    {
        return Err(INVALID.into());
    }
    serde_json::to_value(c).map_err(|_| INVALID.into())
}

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Also reject directory junctions and other Windows reparse points.
        meta.file_attributes() & 0x0400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn read_local(base: &Path) -> Res<Value> {
    let dir = base.join("JobdeskBench");
    let file = dir.join("status.json");
    for path in [&dir, &file] {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Value::Null),
            Err(_) => return Err(UNAVAILABLE.into()),
        };
        if linked(&meta)
            || (path == &dir && !meta.is_dir())
            || (path == &file && (!meta.is_file() || meta.len() > MAX_BYTES))
        {
            return Err(INVALID.into());
        }
    }
    // Bound the read itself too, in case the producer replaces the file after metadata().
    let mut buf = Vec::new();
    File::open(file)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut buf))
        .map_err(|_| UNAVAILABLE)?;
    parse(&buf)
}

pub(super) fn status(request: &Value) -> Res<Value> {
    if request["op"] != "bench_status" || request.as_object().is_none_or(|m| m.len() != 1) {
        return Err(INVALID.into());
    }
    let base = std::env::var_os("LOCALAPPDATA").ok_or(UNAVAILABLE)?;
    let base = Path::new(&base);
    if !base.is_absolute() {
        return Err(UNAVAILABLE.into());
    }
    read_local(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({"schema":1,"total":5955,"local":5450,"model":50,"batches":11,"done":1,
            "keep":102,"review":150,"reject":3500,"missing":155,"intern":1593})
    }

    #[test]
    fn only_bounded_integer_aggregates_are_accepted() {
        let raw = sample();
        assert_eq!(parse(raw.to_string().as_bytes()).unwrap(), raw);
        for (field, value) in [
            ("schema", json!(2)),
            ("total", json!(0)),
            ("total", json!(10_000_001)),
            ("total", json!(5499)),
            ("done", json!(12)),
            ("batches", json!(5956)),
            ("model", json!(u32::MAX)),
            ("review", json!(151)),
            ("keep", json!(-1)),
            ("intern", json!(1593.0)),
            ("local", json!("5450")),
            ("path", json!("unknown")),
        ] {
            let mut bad = raw.clone();
            bad[field] = value;
            assert!(parse(bad.to_string().as_bytes()).is_err(), "{field}");
        }
        assert!(parse(b"{}").is_err());
        assert!(parse(b"[1,1,1,0,0,0,1,0,0,0,0]").is_err());
        assert!(status(&json!({"op":"bench_status","path":"other"})).is_err());
    }

    #[test]
    fn missing_file_is_optional_and_file_size_is_bounded() {
        let base = tempfile::tempdir().unwrap();
        assert_eq!(read_local(base.path()).unwrap(), Value::Null);
        let dir = base.path().join("JobdeskBench");
        fs::create_dir(&dir).unwrap();
        assert_eq!(read_local(base.path()).unwrap(), Value::Null);
        let path = dir.join("status.json");
        let mut raw = sample().to_string().into_bytes();
        raw.resize(MAX_BYTES as usize, b' ');
        fs::write(&path, &raw).unwrap();
        assert_eq!(read_local(base.path()).unwrap(), sample());
        raw.push(b' ');
        fs::write(&path, &raw).unwrap();
        assert!(read_local(base.path()).is_err());
        assert!(parse(&raw).is_err());
    }
}
