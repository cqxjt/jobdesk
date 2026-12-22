use crate::{domain::*, vault::Blobs};
use std::io::{Cursor, Read, Write};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

pub fn draft_text(p: &Owner, j: &Job) -> String {
    crate::tailoring::draft(p, j)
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
    fn validate(&self) -> Res<()> {
        if !(self.name == "沿用样式" || Self::presets().iter().any(|p| p.name == self.name))
            || !FONTS.contains(&self.font.as_str())
            || !dark_ink(&self.accent)
            || !(19..=26).contains(&self.size)
            || !(720..=1440).contains(&self.margin)
        {
            return Err("版式信息不可用，请重新选择".into());
        }
        Ok(())
    }
}

fn xml_body(raw: &[u8]) -> Res<String> {
    let mut zip = ZipArchive::new(Cursor::new(raw)).map_err(|_| "无法读取 DOCX 文件")?;
    if zip.len() > 2400 {
        return Err("文档内容过多，请改用 PDF".into());
    }
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|_| "DOCX 缺少正文")?
        .take(3_000_001)
        .read_to_string(&mut xml)
        .map_err(|_| "文档编码错误")?;
    if xml.len() > 3_000_000 {
        return Err("文档超过预览上限，请改用 PDF".into());
    }
    Ok(xml)
}

/// Only copy whitelisted visual values. Never transplant text, embeds, macros or links.
pub(crate) fn sample_style(bytes: &[u8]) -> Res<Style> {
    use quick_xml::{events::Event, Reader};
    use std::collections::BTreeMap;
    let src = xml_body(bytes)?;
    let mut r = Reader::from_str(&src);
    let mut fonts = BTreeMap::<String, usize>::new();
    let mut sizes = BTreeMap::<u16, usize>::new();
    let mut color = None;
    let mut margin = None;
    loop {
        match r.read_event().map_err(|_| "Word 排版不可解析")? {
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
            Event::DocType(_) => return Err("不支持外部定义".into()),
            Event::Eof => break,
            _ => (),
        }
    }
    if fonts.is_empty() && sizes.is_empty() && color.is_none() && margin.is_none() {
        return Err("这份 Word 没有可直接借用的样式，请换一份或选内置版式".into());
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
pub fn docx(text: &str) -> Res<Vec<u8>> {
    styled_docx(text, &Style::presets()[0])
}
pub(crate) fn styled_docx(text: &str, style: &Style) -> Res<Vec<u8>> {
    style.validate()?;
    text_check(text, 12000)?;
    if text.trim().is_empty() {
        return Err("简历内容不能为空".into());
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
        zip.start_file(name, opts)
            .map_err(|_| "无法创建 Word 文档")?;
        zip.write_all(buf.as_bytes())
            .map_err(|_| "写入 Word 文件失败")?;
    }
    Ok(zip.finish().map_err(|_| "无法结束 Word 文件")?.into_inner())
}
pub fn docx_text(raw: &[u8]) -> Res<String> {
    use quick_xml::{events::Event, Reader};
    let xml = xml_body(raw)?;
    let mut r = Reader::from_str(&xml);
    let mut lines = String::new();
    let mut include = false;
    loop {
        match r.read_event().map_err(|_| "文档正文不可解析")? {
            Event::Start(e) if e.local_name().as_ref() == "t" => include = true,
            Event::End(e) if e.local_name().as_ref() == "t" => include = false,
            Event::Text(t) if include => {
                let s: &str = t.as_ref();
                lines.push_str(s);
            }
            Event::End(e) if e.local_name().as_ref() == "p" => lines.push('\n'),
            Event::Empty(e) if e.local_name().as_ref() == "br" => lines.push('\n'),
            Event::GeneralRef(e) if include => {
                if let Some(ch) = e.resolve_char_ref().map_err(|_| "文档字符编码异常")? {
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
            Event::DocType(_) => return Err("不支持嵌入外部定义的文档".into()),
            Event::Eof => break,
            _ => (),
        }
        if lines.len() > 75000 {
            break;
        }
    }
    Ok(lines.trim().to_owned())
}
pub fn safe_name(name: &str) -> String {
    name.chars()
        .take(88)
        .filter(|c| !c.is_control() && !"\\/:*?\"<>|".contains(*c))
        .collect::<String>()
        .trim_matches(['.', ' '])
        .to_string()
}
pub fn save_draft(
    s: &mut Workspace,
    b: &mut Blobs,
    job: &str,
    text: &str,
    label: &str,
) -> Res<String> {
    if crate::risk::suspended(s, s.job(job)?) {
        return Err("风险待核，暂缓备稿".into());
    }
    save_styled(s, b, job, text, label, &Style::presets()[0])
}
pub(crate) fn save_styled(
    s: &mut Workspace,
    b: &mut Blobs,
    job: &str,
    text: &str,
    label: &str,
    style: &Style,
) -> Res<String> {
    let j = s.job(job)?;
    if text.trim().chars().count() < 16 {
        return Err("内容过少，请先填写个人资料或导入可编辑的简历正文".into());
    }
    let name = format!(
        "{}-V{}.docx",
        safe_name(&format!("{}-{}", j.company, j.title)),
        1 + s.files.iter().filter(|d| d.job_id == job).count()
    );
    let can_bind = j.confirmed.is_empty() && j.pending.is_empty() && !j.archived;
    let data = styled_docx(text, style)?;
    let id = s.stage_file(b, &name, data, label, job, text)?;
    if can_bind {
        s.bind(job, &id)?;
    }
    s.event(
        job,
        "保存 Word 草稿",
        if can_bind {
            "选中当前版本，待本人审阅"
        } else {
            "单独留存，不覆盖历史附件"
        },
        "",
    );
    Ok(id)
}
