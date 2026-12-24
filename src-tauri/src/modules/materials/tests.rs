use super::*;
use std::io::{Cursor, Write};
use zip::{write::SimpleFileOptions, ZipWriter};

fn frame(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, kind, data).unwrap();
    bytes
}

fn synthetic_docx(xml: &str) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("word/document.xml", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn one_request_per_worker_rejects_wrong_version_truncation_and_trailing_bytes() {
    let good = frame(PREVIEW, b"synthetic");
    assert_eq!(WORKER_FLAG, "--document-v1");
    assert_eq!(&good[..5], b"JD01\x02");
    let mut wrong = good.clone();
    wrong[3] ^= 1;
    let mut oversized = good.clone();
    oversized[5..9].copy_from_slice(&u32::MAX.to_le_bytes());
    for raw in [
        wrong,
        oversized,
        good[..good.len() - 1].to_vec(),
        good.repeat(2),
    ] {
        assert!(serve(&raw[..], Vec::new()).is_err());
    }
    assert!(read_reply(&frame(TEXT, b"sample")[..], RENDER).is_err());
    assert!(!read_reply(&frame(ERROR, b"PRIVATE_MARKER")[..], PREVIEW)
        .unwrap_err()
        .contains("PRIVATE_MARKER"));
}

#[test]
fn render_only_accepts_the_selected_text_and_style() {
    let style = Style::presets()[0].clone();
    let extra = serde_json::json!({"text":"示例","style":style,"owner":"PRIVATE_MARKER"});
    let error = exchange(RENDER, extra.to_string().as_bytes()).unwrap_err();
    assert!(!error.contains("PRIVATE_MARKER"));
    assert!(styled_docx(&"字".repeat(12_001), &style).is_err());
    assert!(styled_docx(" \n", &style).is_err());
    let bytes = styled_docx("虚构同学\n【项目】\nA&B <复核> 🦀", &style).unwrap();
    assert!(docx_text(&bytes).unwrap().contains("A&B <复核> 🦀"));
    assert_eq!(sample_style(&bytes).unwrap().font, style.font);
}

#[test]
fn document_errors_never_echo_input_and_preview_stays_utf8_bounded() {
    let bad = synthetic_docx(r#"<!DOCTYPE x [<!ENTITY y "PRIVATE_MARKER">]><x/>"#);
    for kind in [SAMPLE, PREVIEW] {
        assert!(!exchange(kind, &bad).unwrap_err().contains("PRIVATE_MARKER"));
        assert!(!exchange(kind, b"PRIVATE_MARKER")
            .unwrap_err()
            .contains("PRIVATE_MARKER"));
    }
    let long = synthetic_docx(&format!("<p><t>a{}</t></p>", "字".repeat(30_000)));
    let text = docx_text(&long).unwrap();
    assert!(text.starts_with('a') && text.ends_with('字'));
    assert!((PREVIEW_LIMIT - 3..=PREVIEW_LIMIT).contains(&text.len()));
}

#[test]
fn worker_rechecks_limits_and_style_even_if_parent_validation_is_skipped() {
    assert!(check_size(SAMPLE, FILE_LIMIT).is_ok());
    assert!(check_size(PREVIEW, FILE_LIMIT + 1).is_err());
    assert!(check_size(TEXT, PREVIEW_LIMIT + 1).is_err());
    assert!(check_size(DOCX, 0).is_err());
    assert!(read_reply(&frame(DOCX, b"not a zip")[..], RENDER).is_err());
    let mut draft = Draft {
        text: "字".repeat(TEXT_LIMIT + 1),
        style: Style::presets()[0].clone(),
    };
    assert!(exchange(RENDER, &serde_json::to_vec(&draft).unwrap()).is_err());
    draft.text = "示例".into();
    draft.style.font = "\"/><w:object/>".into();
    assert_eq!(
        exchange(RENDER, &serde_json::to_vec(&draft).unwrap()).unwrap_err(),
        "版式信息不可用，请重新选择"
    );
}
