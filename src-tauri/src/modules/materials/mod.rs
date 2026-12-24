//! One in-memory DOCX task per process. The parent retains all vault and version decisions.
mod codec;
#[cfg(not(test))]
mod process;
#[cfg(test)]
mod tests;

use crate::{
    domain::{text_check, Res},
    vault::FILE_LIMIT,
};
use codec::Fault;
pub(crate) use codec::Style;
use std::io::{Read, Write};

pub const WORKER_FLAG: &str = "--document-v1";
const TEXT_LIMIT: usize = 12_000;
const PREVIEW_LIMIT: usize = 75_000;
const INVALID: &str = "文档进程通信格式无效";
const IO_ERROR: &str = "文档进程通信中断";

// One frame followed by EOF: versioned magic, operation, u32 LE size, then bytes.
// Use binary for DOCX to avoid making base64 copies of attachments up to FILE_LIMIT.
const MAGIC: &[u8; 4] = b"JD01";
const RENDER: u8 = 1;
const PREVIEW: u8 = 2;
const SAMPLE: u8 = 3;
const DOCX: u8 = 0x81;
const TEXT: u8 = 0x82;
const STYLE: u8 = 0x83;
const ERROR: u8 = 0xff;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    text: String,
    style: Style,
}

fn check_size(kind: u8, size: usize) -> Res<()> {
    let max = match kind {
        RENDER => 6 * TEXT_LIMIT + 1024, // JSON escape + validated style
        PREVIEW | SAMPLE => FILE_LIMIT,
        DOCX => 4 * 1024 * 1024,
        TEXT => PREVIEW_LIMIT,
        STYLE => 1024,
        ERROR => 128,
        _ => return Err(INVALID.into()),
    };
    if size > max {
        return Err("文档处理数据超过上限".into());
    }
    if size == 0 && kind != TEXT {
        return Err("文档处理数据为空".into());
    }
    Ok(())
}

fn write_frame(mut out: impl Write, kind: u8, body: &[u8]) -> Res<()> {
    check_size(kind, body.len())?;
    out.write_all(MAGIC)
        .and_then(|_| out.write_all(&[kind]))
        .and_then(|_| out.write_all(&(body.len() as u32).to_le_bytes()))
        .and_then(|_| out.write_all(body))
        .and_then(|_| out.flush())
        .map_err(|_| IO_ERROR.into())
}

fn read_frame(mut src: impl Read, reply_to: Option<u8>) -> Res<(u8, Vec<u8>)> {
    let mut header = [0u8; 9];
    src.read_exact(&mut header).map_err(|_| IO_ERROR)?;
    let kind = header[4];
    let expected = match reply_to {
        None => matches!(kind, RENDER | PREVIEW | SAMPLE),
        Some(op) => {
            kind == ERROR
                || matches!(
                    (op, kind),
                    (RENDER, DOCX) | (PREVIEW, TEXT) | (SAMPLE, STYLE)
                )
        }
    };
    if &header[..4] != MAGIC || !expected {
        return Err(INVALID.into());
    }
    let size = u32::from_le_bytes([header[5], header[6], header[7], header[8]]) as usize;
    check_size(kind, size)?;
    let mut bytes = Vec::with_capacity(size);
    src.take(size as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| IO_ERROR)?;
    if bytes.len() != size {
        return Err(INVALID.into());
    }
    Ok((kind, bytes))
}

fn read_reply(src: impl Read, op: u8) -> Res<Vec<u8>> {
    let (kind, bytes) = read_frame(src, Some(op))?;
    match kind {
        ERROR => Err(serde_json::from_slice::<Fault>(&bytes)
            .map_err(|_| INVALID)?
            .into()),
        DOCX if !bytes.starts_with(b"PK\x03\x04") => Err(INVALID.into()),
        _ => Ok(bytes),
    }
}

fn execute(op: u8, body: &[u8]) -> Result<(u8, Vec<u8>), Fault> {
    match op {
        RENDER => {
            let draft: Draft = serde_json::from_slice(body).map_err(|_| Fault::InvalidRequest)?;
            Ok((DOCX, codec::styled_docx(&draft.text, &draft.style)?))
        }
        PREVIEW => Ok((TEXT, codec::docx_text(body)?.into_bytes())),
        SAMPLE => {
            let style = codec::sample_style(body)?;
            Ok((
                STYLE,
                serde_json::to_vec(&style).map_err(|_| Fault::Internal)?,
            ))
        }
        _ => Err(Fault::InvalidRequest),
    }
}

fn serve(input: impl Read, output: impl Write) -> Res<()> {
    let (op, body) = read_frame(input, None)?;
    let result = std::panic::catch_unwind(|| execute(op, &body)).unwrap_or(Err(Fault::Internal));
    let (kind, data) = match result {
        Ok(reply) => reply,
        Err(code) => (ERROR, serde_json::to_vec(&code).map_err(|_| INVALID)?),
    };
    write_frame(output, kind, &data)
}

/// Dispatch before creating the UI, opening a vault or consuming any other stdin.
pub fn worker_stdio() -> crate::domain::Res<()> {
    serve(std::io::stdin().lock(), std::io::stdout().lock())
}

#[cfg(not(test))]
use process::exchange;

// The test harness cannot dispatch --document-v1. Exercise the same wire format and codec.
#[cfg(test)]
fn exchange(op: u8, body: &[u8]) -> Res<Vec<u8>> {
    let mut input = vec![];
    let mut output = vec![];
    write_frame(&mut input, op, body)?;
    serve(&input[..], &mut output)?;
    read_reply(&output[..], op)
}

pub(crate) fn styled_docx(text: &str, style: &Style) -> Res<Vec<u8>> {
    text_check(text, TEXT_LIMIT)?;
    style.validate()?;
    let draft = Draft {
        text: text.to_owned(),
        style: style.clone(),
    };
    exchange(RENDER, &serde_json::to_vec(&draft).map_err(|_| INVALID)?)
}

pub fn docx_text(raw: &[u8]) -> Res<String> {
    String::from_utf8(exchange(PREVIEW, raw)?).map_err(|_| INVALID.into())
}

pub(crate) fn sample_style(raw: &[u8]) -> Res<Style> {
    let style: Style = serde_json::from_slice(&exchange(SAMPLE, raw)?).map_err(|_| INVALID)?;
    style.validate()?;
    Ok(style)
}
