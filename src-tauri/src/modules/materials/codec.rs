//! In-memory DOCX implementation. Only the document worker calls this codec.
use super::{PREVIEW_LIMIT, TEXT_LIMIT};
use crate::domain::text_check;
use std::io::{Cursor, Read, Write};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

type CodecResult<T> = Result<T, Fault>;

// Only closed error codes cross the pipe. Never forward library errors, paths or document text.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) enum Fault {
    InvalidRequest,
    Internal,
    Style,
    Archive,
    TooManyEntries,
    MissingBody,
    Encoding,
    XmlTooLarge,
    Layout,
    External,
    NoStyle,
    Empty,
    Create,
    Write,
    Finish,
    Body,
    Character,
    Embedded,
    TextLimit,
}

impl From<Fault> for String {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::InvalidRequest => "文档请求格式无效",
            Fault::Internal => "文档处理失败，请重试",
            Fault::Style => "版式信息不可用，请重新选择",
            Fault::Archive => "无法读取 DOCX 文件",
            Fault::TooManyEntries => "文档内容过多，请改用 PDF",
            Fault::MissingBody => "DOCX 缺少正文",
            Fault::Encoding => "文档编码错误",
            Fault::XmlTooLarge => "文档超过预览上限，请改用 PDF",
            Fault::Layout => "Word 排版不可解析",
            Fault::External => "不支持外部定义",
            Fault::NoStyle => "这份 Word 没有可直接借用的样式，请换一份或选内置版式",
            Fault::Empty => "简历内容不能为空",
            Fault::Create => "无法创建 Word 文档",
            Fault::Write => "写入 Word 文件失败",
            Fault::Finish => "无法结束 Word 文件",
            Fault::Body => "文档正文不可解析",
            Fault::Character => "文档字符编码异常",
            Fault::Embedded => "不支持嵌入外部定义的文档",
            Fault::TextLimit => "文本超出允许范围（最多 12000 字）",
        }
        .into()
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Style {
    pub name: String,
    pub font: String,
    pub accent: String,
    pub size: u16,
    pub margin: u16,
}
const FONTS: &[&str] = &[
    "微软雅黑",
    "Microsoft YaHei",
    "宋体",
    "SimSun",
    "黑体",
    "SimHei",
    "仿宋",
    "FangSong",
    "等线",
    "DengXian",
    "楷体",
    "KaiTi",
    "思源黑体",
    "思源宋体",
];
fn dark_ink(value: &str) -> bool {
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let code = u32::from_str_radix(value, 16).unwrap_or(0xffffff);
    let (r, g, b) = (code >> 16, (code >> 8) & 255, code & 255);
    299 * r + 587 * g + 114 * b < 136000
}
impl Style {
    pub(crate) fn presets() -> [Self; 3] {
        [
            ("深蓝", "微软雅黑", "214F86", 21, 995),
            ("墨色", "宋体", "313B4B", 23, 1080),
            ("紧凑", "等线", "763739", 20, 840),
        ]
        .map(|(name, font, accent, size, margin)| Self {
            name: name.into(),
            font: font.into(),
            accent: accent.into(),
            size,
            margin,
        })
    }
    pub(super) fn validate(&self) -> CodecResult<()> {
        if !(self.name == "沿用样式" || Self::presets().iter().any(|p| p.name == self.name))
            || !FONTS.contains(&self.font.as_str())
            || !dark_ink(&self.accent)
            || !(19..=26).contains(&self.size)
            || !(720..=1440).contains(&self.margin)
        {
            return Err(Fault::Style);
        }
        Ok(())
    }
}

fn xml_body(raw: &[u8]) -> CodecResult<String> {
    let mut zip = ZipArchive::new(Cursor::new(raw)).map_err(|_| Fault::Archive)?;
    if zip.len() > 2400 {
        return Err(Fault::TooManyEntries);
    }
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|_| Fault::MissingBody)?
        .take(3_000_001)
        .read_to_string(&mut xml)
        .map_err(|_| Fault::Encoding)?;
    if xml.len() > 3_000_000 {
        return Err(Fault::XmlTooLarge);
    }
    Ok(xml)
}

/// Only copy whitelisted visual values. Never transplant text, embeds, macros or links.
pub(super) fn sample_style(bytes: &[u8]) -> CodecResult<Style> {
    use quick_xml::{events::Event, Reader};
    use std::collections::BTreeMap;
    let src = xml_body(bytes)?;
    let mut r = Reader::from_str(&src);
    let mut fonts = BTreeMap::<String, usize>::new();
    let mut sizes = BTreeMap::<u16, usize>::new();
    let mut color = None;
    let mut margin = None;
    loop {
        match r.read_event().map_err(|_| Fault::Layout)? {
            Event::Empty(e) | Event::Start(e) => {
                let attr = |name: &str| -> Option<String> {
                    let a = e
                        .attributes()
                        .flatten()
                        .find(|x| x.key.local_name().as_ref() == name)?;
                    Some(a.value.into_owned())
                };
                let number = |name: &str| attr(name).and_then(|x| x.parse::<u16>().ok());
                match e.local_name().as_ref() {
                    "rFonts" => {
                        if let Some(f) = attr("eastAsia").filter(|f| FONTS.contains(&f.as_str())) {
                            *fonts.entry(f).or_default() += 1
                        }
                    }
                    "sz" => {
                        if let Some(n) = number("val").filter(|v| (19..=26).contains(v)) {
                            *sizes.entry(n).or_default() += 1
                        }
                    }
                    "color" if color.is_none() => color = attr("val").filter(|s| dark_ink(s)),
                    "pgMar" => margin = number("left").map(|v| v.clamp(720, 1440)),
                    _ => (),
                }
            }
            Event::DocType(_) => return Err(Fault::External),
            Event::Eof => break,
            _ => (),
        }
    }
    if fonts.is_empty() && sizes.is_empty() && color.is_none() && margin.is_none() {
        return Err(Fault::NoStyle);
    }
    let mut s = Style::presets()[0].clone();
    s.name = "沿用样式".into();
    if let Some((font, _)) = fonts.into_iter().max_by_key(|(_, n)| *n) {
        s.font = font;
    }
    // A tie favours the smaller body size, as headings are usually larger.
    if let Some((size, _)) = sizes.into_iter().rev().max_by_key(|(_, n)| *n) {
        s.size = size;
    }
    if let Some(v) = margin {
        s.margin = v
    }
    if let Some(v) = color {
        s.accent = v
    }
    s.validate()?;
    Ok(s)
}

fn xml(s: &str) -> String {
    quick_xml::escape::escape(
        s.chars()
            .filter(|c| !c.is_control() || *c == '\t')
            .collect::<String>(),
    )
    .into_owned()
}
fn para(text: &str, style: &Style, title: bool, rule: bool) -> String {
    let bold = title || rule;
    let color = if bold {
        style.accent.as_str()
    } else {
        "263846"
    };
    let font = &style.font;
    let sz = style.size
        + if title {
            14
        } else if rule {
            3
        } else {
            0
        };
    let before = if title {
        0
    } else if rule {
        112
    } else {
        25
    };
    let line = if style.name == "紧凑" { 265 } else { 300 };
    let b = if bold { "<w:b/><w:bCs/>" } else { "" };
    let border = if rule {
        format!(
            r#"<w:pBdr><w:bottom w:val="single" w:sz="5" w:space="3" w:color="{color}"/></w:pBdr>"#
        )
    } else {
        String::new()
    };
    let keep = if bold { "<w:keepNext/>" } else { "" };
    format!(
        r#"<w:p><w:pPr>{keep}{border}<w:spacing w:before="{before}" w:after="65" w:line="{line}" w:lineRule="auto"/><w:jc w:val="left"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="{font}"/>{b}<w:color w:val="{color}"/><w:sz w:val="{sz}"/><w:szCs w:val="{sz}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        xml(text)
    )
}
pub(super) fn styled_docx(text: &str, style: &Style) -> CodecResult<Vec<u8>> {
    style.validate()?;
    text_check(text, TEXT_LIMIT).map_err(|_| Fault::TextLimit)?;
    if text.trim().is_empty() {
        return Err(Fault::Empty);
    }
    let mut body = String::new();
    for (n, line) in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
    {
        let title = n == 0 && line.chars().count() < 26;
        let heading =
            !title && line.starts_with('【') && line.ends_with('】') && line.chars().count() < 35;
        let content = if heading {
            line.trim_matches(['【', '】'])
        } else {
            line
        };
        body.push_str(&para(content, style, title, heading));
    }
    let margin = style.margin;
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="850" w:right="{margin}" w:bottom="860" w:left="{margin}" w:header="450" w:footer="430" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, buf) in [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
        ),
        ("word/document.xml", document.as_str()),
    ] {
        zip.start_file(name, opts).map_err(|_| Fault::Create)?;
        zip.write_all(buf.as_bytes()).map_err(|_| Fault::Write)?;
    }
    Ok(zip.finish().map_err(|_| Fault::Finish)?.into_inner())
}
pub(super) fn docx_text(raw: &[u8]) -> CodecResult<String> {
    use quick_xml::{events::Event, Reader};
    let xml = xml_body(raw)?;
    let mut r = Reader::from_str(&xml);
    let mut lines = String::new();
    let mut include = false;
    loop {
        match r.read_event().map_err(|_| Fault::Body)? {
            Event::Start(e) if e.local_name().as_ref() == "t" => include = true,
            Event::End(e) if e.local_name().as_ref() == "t" => include = false,
            Event::Text(t) if include => {
                let s: &str = t.as_ref();
                lines.push_str(s);
            }
            Event::End(e) if e.local_name().as_ref() == "p" => lines.push('\n'),
            Event::Empty(e) if e.local_name().as_ref() == "br" => lines.push('\n'),
            Event::GeneralRef(e) if include => {
                if let Some(ch) = e.resolve_char_ref().map_err(|_| Fault::Character)? {
                    lines.push(ch)
                } else {
                    let s: &str = &e;
                    lines.push_str(match s {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "apos" => "'",
                        "quot" => "\"",
                        _ => "",
                    })
                }
            }
            Event::DocType(_) => return Err(Fault::Embedded),
            Event::Eof => break,
            _ => (),
        }
        if lines.len() > PREVIEW_LIMIT {
            // One XML text event can contain almost the entire document.
            let mut end = PREVIEW_LIMIT;
            while !lines.is_char_boundary(end) {
                end -= 1;
            }
            lines.truncate(end);
            break;
        }
    }
    Ok(lines.trim().to_owned())
}
