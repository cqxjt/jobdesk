//! Local, read-only Office attachments. No paths, relationships, embedded files or macros.
use crate::domain::{get, Res};
use base64::{engine::general_purpose::STANDARD, Engine};
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
use serde_json::{json, Value};
use std::io::{Cursor, Read};
use zip::ZipArchive;

const FILE: usize = 8 * 1024 * 1024;
const MAX_TEXT: usize = 1_500_000;
const LARGE: &str = "附件内容过多，请拆分岗位表后重试";
const INVALID: &str = "无法读取附件，请另存为普通 DOCX 或 XLSX，也可粘贴岗位表";
const UNSAFE: &str = "附件含不支持的压缩或嵌入内容，请另存为 CSV 或粘贴纯文本";

pub(super) fn handle(v: &Value) -> Res<Value> {
    if get(v, "op")? != "search_notice_parse"
        || !v.as_object().is_some_and(|m| m.len() == 3)
        || !matches!(get(v, "kind")?, "docx" | "xlsx")
    {
        return Err("公告附件仅接受文件类型和内容".into());
    }
    let output = read_office(get(v, "kind")?, get(v, "data")?)?;
    Ok(json!({"text":output.text,"skipped":output.skipped}))
}

// Keep the preview response stable. Evidence consumers also need the coordinates
// before empty rows/sheets are flattened, plus a digest of the original bytes.
pub(super) fn read_office(kind: &str, data: &str) -> Res<Output> {
    if !matches!(kind, "docx" | "xlsx") {
        return Err(INVALID.into());
    }
    if data.is_empty() || data.len() > FILE.div_ceil(3) * 4 {
        return Err("请选择 8 MB 以内的附件".into());
    }
    let bytes = STANDARD.decode(data).map_err(|_| INVALID)?;
    if bytes.len() > FILE || !bytes.starts_with(b"PK\x03\x04") {
        return Err(INVALID.into());
    }
    std::panic::catch_unwind(|| parse(&bytes, kind)).map_err(|_| INVALID)?
}

fn parse(bytes: &[u8], kind: &str) -> Res<Output> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
    if archive.len() > 1024 {
        return Err(LARGE.into());
    }
    let mut sheets = vec![];
    for name in archive.file_names() {
        let name = name.map_err(|_| INVALID)?;
        if name.to_ascii_lowercase().ends_with("vbaproject.bin") {
            return Err(UNSAFE.into());
        }
        if let Some(number) = name
            .strip_prefix("xl/worksheets/sheet")
            .and_then(|s| s.strip_suffix(".xml"))
        {
            if let Ok(n) = number.parse::<u16>() {
                sheets.push((n, name.into_owned()));
            }
        }
    }
    let has_strings = archive.index_for_name("xl/sharedStrings.xml").is_some();
    let has_book = archive.index_for_name("xl/workbook.xml").is_some();
    let mut budget = 12 * 1024 * 1024u64;
    let mut xml = |name: &str| -> Res<String> {
        let file = archive.by_name(name).map_err(|_| INVALID)?;
        let size = file.size();
        if file.encrypted()
            || size > budget
            || size > FILE as u64
            || size > file.compressed_size().saturating_mul(200).max(128 * 1024)
        {
            return Err(UNSAFE.into());
        }
        budget -= size;
        // Do not trust the declared uncompressed size, even after checking the ratio.
        let mut buf = String::new();
        file.take(size + 1)
            .read_to_string(&mut buf)
            .map_err(|_| INVALID)?;
        if buf.len() as u64 != size {
            return Err(INVALID.into());
        }
        Ok(buf)
    };
    let mut output = Output {
        version: crate::domain::hash(bytes),
        ..Output::default()
    };
    if kind == "docx" {
        output.read(&xml("word/document.xml")?, Part::Word)?;
    } else {
        if sheets.is_empty() || sheets.len() > 16 {
            return Err("未找到常规工作表或工作表超过 16 张，请改用 CSV".into());
        }
        if has_book {
            // The UI converts numeric deadlines using Excel's standard 1900 epoch.
            let book = xml("xl/workbook.xml")?;
            let mut reader = Reader::from_str(&book);
            loop {
                match reader.read_event().map_err(|_| INVALID)? {
                    Event::Start(e) | Event::Empty(e) => {
                        if e.local_name().as_ref() == "workbookPr"
                            && matches!(attr(&e, "date1904").as_deref(), Some("1" | "true"))
                        {
                            return Err(
                                "该表使用 1904 日期系统，请将日期转成文字后另存为 CSV".into()
                            );
                        }
                        if e.local_name().as_ref() == "sheet"
                            && matches!(attr(&e, "state").as_deref(), Some("hidden" | "veryHidden"))
                        {
                            return Err(
                                "该文件含隐藏工作表，请单独复制公开岗位表或另存为 CSV".into()
                            );
                        }
                    }
                    Event::DocType(_) => return Err(UNSAFE.into()),
                    Event::Eof => break,
                    _ => (),
                }
            }
        }
        if has_strings {
            output.read(&xml("xl/sharedStrings.xml")?, Part::Strings)?;
        }
        sheets.sort_unstable();
        for (id, name) in sheets {
            output.uncertain |= id == 0 || id == output.sheet;
            output.sheet = id;
            if !output.text.is_empty() {
                output.text.push('\n');
                output.positions.push((0, 0));
            }
            output.read(&xml(&name)?, Part::Sheet)?;
        }
    }
    if output.text.trim().is_empty() {
        return Err("未读到岗位文字。图片或扫描附件请人工核对并粘贴文字".into());
    }
    Ok(output)
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Part {
    Word,
    Strings,
    Sheet,
}

fn attr(e: &BytesStart<'_>, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == key)
        .map(|a| a.value.into_owned())
}

fn column(reference: &str) -> Res<usize> {
    let mut n = 0;
    for c in reference.bytes().take_while(u8::is_ascii_alphabetic) {
        n = n * 26 + usize::from(c.to_ascii_uppercase() - b'A' + 1);
        if n > 128 {
            return Err(LARGE.into());
        }
    }
    n.checked_sub(1).ok_or_else(|| INVALID.into())
}

#[derive(Default)]
pub(super) struct Output {
    strings: Vec<String>,
    sheet: u16,
    pub(super) text: String,
    pub(super) skipped: bool,
    pub(super) merged: bool,
    pub(super) uncertain: bool,
    pub(super) positions: Vec<(u16, usize)>,
    pub(super) version: String,
}

impl Output {
    fn read(&mut self, xml: &str, part: Part) -> Res<()> {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().expand_empty_elements = true;
        let mut depth = 0usize;
        let mut capture = false;
        let mut cell = String::new();
        let mut in_cell = false;
        let mut ty = String::new();
        let mut formula = false;
        let mut hidden = false;
        let mut next = 0usize;
        let mut col = 0usize;
        let mut row = 0usize;
        loop {
            let event = reader.read_event().map_err(|_| INVALID)?;
            match event {
                Event::Start(e) => {
                    depth += 1;
                    if depth > 96 {
                        return Err(LARGE.into());
                    }
                    match (part, e.local_name().as_ref()) {
                        (
                            Part::Word,
                            "vMerge" | "hMerge" | "gridSpan" | "gridBefore" | "gridAfter",
                        )
                        | (Part::Sheet, "mergeCell") => self.merged = true,
                        (Part::Sheet, "col") => {
                            self.uncertain |=
                                matches!(attr(&e, "hidden").as_deref(), Some("1" | "true"))
                        }
                        (Part::Sheet, "drawing" | "legacyDrawing" | "oleObject")
                        | (
                            Part::Word,
                            "altChunk" | "object" | "del" | "ins" | "vanish" | "fldSimple",
                        ) => self.uncertain = true,
                        (Part::Word, "tc") => {
                            self.uncertain |= in_cell;
                            in_cell = true;
                            cell.clear();
                        }
                        (Part::Word, "tab" | "br") => {
                            if in_cell {
                                cell.push(' ');
                            } else {
                                self.text.push('\t');
                            }
                        }
                        (Part::Word, "drawing" | "pict") => self.skipped = true,
                        (Part::Strings, "si") => cell.clear(),
                        (Part::Sheet, "row") => {
                            let index = attr(&e, "r").and_then(|s| s.parse::<usize>().ok());
                            self.uncertain |= index.is_none_or(|n| n <= row || n > 1_048_576);
                            row = index.unwrap_or_else(|| row.saturating_add(1));
                            next = 0;
                            hidden = matches!(attr(&e, "hidden").as_deref(), Some("1" | "true"));
                            self.skipped |= hidden;
                        }
                        (Part::Sheet, "c") => {
                            cell.clear();
                            formula = false;
                            let reference = attr(&e, "r");
                            self.uncertain |= reference.as_deref().is_some_and(|r| {
                                r.trim_start_matches(|c: char| c.is_ascii_alphabetic())
                                    .parse::<usize>()
                                    .ok()
                                    != Some(row)
                            });
                            col = reference
                                .as_deref()
                                .map(column)
                                .transpose()?
                                .unwrap_or(next);
                            if col >= 128 {
                                return Err(LARGE.into());
                            }
                            ty = attr(&e, "t").unwrap_or_default();
                            self.uncertain |= ty == "e";
                        }
                        (Part::Sheet, "f") => {
                            formula = true;
                            self.skipped = true;
                        }
                        (_, "t") | (Part::Sheet, "v") => capture = true,
                        _ => (),
                    }
                }
                Event::Text(t) if capture => {
                    let s: &str = t.as_ref();
                    if part == Part::Word && !in_cell {
                        self.text.push_str(s);
                    } else {
                        cell.push_str(s);
                    }
                }
                Event::GeneralRef(e) if capture => {
                    let ch = if let Some(c) = e.resolve_char_ref().map_err(|_| INVALID)? {
                        c
                    } else {
                        let name: &str = &e;
                        match name {
                            "amp" => '&',
                            "lt" => '<',
                            "gt" => '>',
                            "quot" => '"',
                            "apos" => '\'',
                            _ => return Err(UNSAFE.into()),
                        }
                    };
                    if part == Part::Word && !in_cell {
                        self.text.push(ch);
                    } else {
                        cell.push(ch);
                    }
                }
                Event::End(e) => {
                    depth = depth.checked_sub(1).ok_or(INVALID)?;
                    match (part, e.local_name().as_ref()) {
                        (_, "t" | "v") => capture = false,
                        (Part::Word, "p") if in_cell => cell.push(' '),
                        (Part::Word, "p" | "tr") => self.text.push('\n'),
                        (Part::Sheet, "row") => {
                            if self.positions.len() >= 50_000 {
                                return Err(LARGE.into());
                            }
                            self.positions.push((self.sheet, row));
                            self.text.push('\n');
                        }
                        (Part::Word, "tc") => {
                            self.text.push_str(&plain(&cell));
                            self.text.push('\t');
                            in_cell = false;
                        }
                        (Part::Strings, "si") => {
                            if self.strings.len() >= 50_000 {
                                return Err(LARGE.into());
                            }
                            self.strings.push(plain(&cell));
                        }
                        (Part::Sheet, "c") if !hidden => {
                            if col < next {
                                return Err(INVALID.into());
                            }
                            let tabs = if next == 0 { col } else { col - next + 1 };
                            for _ in 0..tabs {
                                self.text.push('\t');
                            }
                            next = col + 1;
                            if !formula {
                                if ty == "s" && !cell.trim().is_empty() {
                                    let i = cell.trim().parse::<usize>().map_err(|_| INVALID)?;
                                    let value = self.strings.get(i).ok_or(INVALID)?;
                                    if self.text.len() + value.len() > MAX_TEXT {
                                        return Err(LARGE.into());
                                    }
                                    self.text.push_str(value);
                                } else {
                                    self.text.push_str(&plain(&cell));
                                }
                            }
                        }
                        _ => (),
                    }
                }
                Event::CData(_) => self.uncertain = true,
                Event::DocType(_) => return Err(UNSAFE.into()),
                Event::Eof if depth == 0 => break,
                Event::Eof => return Err(INVALID.into()),
                _ => (),
            }
            if self.text.len() > MAX_TEXT || cell.len() > 100_000 {
                return Err(LARGE.into());
            }
        }
        Ok(())
    }
}

fn plain(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn request(kind: &str, parts: &[(&str, &str)]) -> Value {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, xml) in parts {
            z.start_file(
                *name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
            z.write_all(xml.as_bytes()).unwrap();
        }
        json!({"op":"search_notice_parse","kind":kind,"data":STANDARD.encode(z.finish().unwrap().into_inner())})
    }

    #[test]
    fn office_keeps_cells_and_drops_formulas() {
        let v = request(
            "xlsx",
            &[
                ("xl/sharedStrings.xml", "<sst><si><t>甲公司</t></si></sst>"),
                (
                    "xl/worksheets/sheet1.xml",
                    r#"<worksheet><row><c r="A1" t="s"><v>0</v></c><c r="C1" t="inlineStr"><is><t>运营</t></is></c><c r="D1"><f>1+1</f><v>2</v></c></row></worksheet>"#,
                ),
            ],
        );
        let result = handle(&v).unwrap();
        assert_eq!(result["text"], "甲公司\t\t运营\t\n");
        assert_eq!(result["skipped"], true);
        let word = request(
            "docx",
            &[(
                "word/document.xml",
                "<tr><tc><p><t>A&amp;B</t></p></tc><tc><p><t>岗位</t></p></tc></tr>",
            )],
        );
        assert_eq!(handle(&word).unwrap()["text"], "A&B\t岗位\t\n");
    }

    #[test]
    fn rejects_paths_dtd_and_excessive_expansion() {
        let mut v = request("docx", &[("word/document.xml", "<p><t>示例</t></p>")]);
        v["path"] = json!("example.docx");
        assert!(handle(&v).is_err());
        let dtd = request(
            "docx",
            &[("word/document.xml", "<!DOCTYPE d><p><t>示例</t></p>")],
        );
        assert!(handle(&dtd).is_err());
        let large = request("docx", &[("word/document.xml", &"a".repeat(300_000))]);
        assert_eq!(handle(&large).unwrap_err(), UNSAFE);
    }
}
