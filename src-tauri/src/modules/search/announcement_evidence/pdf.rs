//! Match two views of the same PDF text layer. The page string supplies line numbers,
//! the original paint order supplies candidate rows. Neither alone proves column order.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

const LAYOUT: &str = "PDF 表头或列间空隙无法唯一定位";
const ORDER: &str = "PDF 岗位序号、行界或列顺序不连续";
const MISMATCH: &str = "PDF 坐标与逐页原文不一致";
const MANUAL: &str = "PDF 预览须逐页对照原件，不能自动确认完整";
const NO_LAYOUT: &str = "缺少逐页坐标，未发现可靠的表格行界";
type Check<T> = Result<T, &'static str>;

struct Cell<'a> {
    x: f64,
    y: f64,
    width: f64,
    text: &'a str,
    line: usize,
}
impl Cell<'_> {
    fn right(&self) -> f64 {
        self.x + self.width
    }
    fn center(&self) -> f64 {
        self.x + self.width / 2.
    }
}

fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn locate<'a>(raw: &'a [Value], text: &str) -> Check<Vec<Cell<'a>>> {
    let mut cells = Vec::with_capacity(raw.len());
    for v in raw {
        let number = |key: &str| {
            v[key]
                .as_f64()
                .filter(|n| n.is_finite() && n.abs() < 1_000_000.)
                .ok_or(MISMATCH)
        };
        let width = number("width")?;
        let s = v["text"].as_str().ok_or(MISMATCH)?;
        if width <= 0. || s.trim().is_empty() || s.contains(['\n', '\r', '\t', '\0', '\u{fffd}']) {
            return Err(MISMATCH);
        }
        cells.push(Cell {
            x: number("x")?,
            y: number("y")?,
            width,
            text: s,
            line: 0,
        });
    }
    // Use the same stable baseline grouping as pdfText(), retaining paint order.
    let mut order: Vec<_> = (0..cells.len()).collect();
    order.sort_by(|&i, &j| cells[j].y.total_cmp(&cells[i].y));
    let mut lines = text.lines();
    let (mut first, mut n) = (0, 0);
    while first < order.len() {
        let mut end = first + 1;
        while end < order.len() && cells[order[first]].y - cells[order[end]].y < 3. {
            end += 1;
        }
        order[first..end].sort_by(|&i, &j| cells[i].x.total_cmp(&cells[j].x));
        n += 1;
        let mut actual = String::new();
        for &i in &order[first..end] {
            cells[i].line = n;
            actual.push_str(cells[i].text);
        }
        if compact(&actual) != compact(lines.next().ok_or(MISMATCH)?) {
            return Err(MISMATCH);
        }
        first = end;
    }
    if lines.next().is_some() {
        return Err(MISMATCH);
    }
    Ok(cells)
}

struct Band {
    left: f64,
    right: f64,
    label: String,
    key: &'static str,
}
fn label_key(s: &str) -> &'static str {
    match s {
        "序号" | "编号" => "serial",
        "部门名称" | "部门" | "所属部门" | "院系名称" => "company",
        "岗位类型" | "招聘岗位名称" => "title",
        "招聘人数" | "招聘数量" | "人数" | "数量" | "名额" => "seats",
        "学科、专业" | "学科及专业" | "学科/专业" => "major",
        "其他" | "其它" | "其他资格要求" => "requirements",
        "年龄" | "年龄要求" => "age",
        "政治面貌" => "political",
        "考察比例" | "开考比例" | "面试比例" | "应聘链接" | "岗位应聘链接" | "报名链接"
        | "报名网址" => "ignore",
        _ => parse::key(s),
    }
}

fn columns(body: &[&Cell<'_>], heads: &[&Cell<'_>], font: f64) -> Check<Vec<Band>> {
    // A column boundary must be an empty vertical strip through *every* row.
    // Never split a text fragment or assign by the nearest header centre.
    let mut ranges: Vec<_> = body.iter().map(|c| (c.x, c.right())).collect();
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut bands: Vec<Band> = vec![];
    for (left, right) in ranges {
        if let Some(b) = bands.last_mut().filter(|b| left <= b.right + font * 0.05) {
            b.right = b.right.max(right);
        } else {
            if bands.len() >= 32 {
                return Err(LAYOUT);
            }
            bands.push(Band {
                left,
                right,
                key: "",
                label: String::new(),
            });
        }
    }
    for head in heads {
        let label = compact(head.text);
        let k = label_key(&label);
        if k == "other" {
            continue;
        }
        let Some(b) = bands
            .iter_mut()
            .find(|b| head.center() >= b.left && head.center() <= b.right)
        else {
            return Err(LAYOUT);
        };
        if !b.key.is_empty() {
            return Err(LAYOUT);
        }
        b.key = k;
        b.label = label;
    }
    if bands.first().is_none_or(|b| b.key != "serial") || bands.iter().any(|b| b.key.is_empty()) {
        return Err(LAYOUT);
    }
    for key in ["serial", "company", "title", "duties", "major"] {
        if bands.iter().filter(|b| b.key == key).count() != 1 {
            return Err(LAYOUT);
        }
    }
    Ok(bands)
}

fn numbered(cells: &[Cell<'_>], at: Position, next: &mut Option<usize>) -> Check<Vec<Entry>> {
    let mut markers = cells
        .iter()
        .filter(|c| matches!(compact(c.text).as_str(), "序号" | "编号"));
    let serial = markers.next().ok_or(LAYOUT)?;
    if markers.next().is_some() {
        return Err(LAYOUT);
    }
    let font = serial.width / 2.;
    let heads: Vec<_> = cells
        .iter()
        .filter(|c| (c.y - serial.y).abs() <= font * 1.3)
        .collect();
    let body: Vec<_> = cells
        .iter()
        .filter(|c| c.y < serial.y - font * 1.3)
        .collect();
    let bands = columns(&body, &heads, font)?;
    let column = |c: &Cell<'_>| {
        bands
            .iter()
            .position(|b| c.x >= b.left && c.right() <= b.right)
            .ok_or(LAYOUT)
    };
    let mut anchors = vec![];
    for (i, c) in body.iter().enumerate() {
        if column(c)? == 0 {
            anchors.push(i);
        }
    }
    if anchors.first() != Some(&0) || anchors.len() > 500 {
        return Err(ORDER);
    }
    anchors.push(body.len());
    let mut rows = vec![];
    let mut prior_end = 0;
    let mut expected = *next;
    for range in anchors.windows(2) {
        let cells = &body[range[0]..range[1]];
        let n = cells[0].text.trim().parse::<usize>().map_err(|_| ORDER)?;
        if n == 0 || n > 99999 || expected.is_some_and(|x| x != n) {
            return Err(ORDER);
        }
        expected = Some(n + 1);
        // Centred serial numbers are not vertical boundaries. Verify that even
        // the longest wrapped paragraphs of adjacent rows do not overlap.
        let first = cells.iter().map(|c| c.line).min().ok_or(ORDER)?;
        if first <= prior_end {
            return Err(ORDER);
        }
        prior_end = cells.iter().map(|c| c.line).max().ok_or(ORDER)?;
        let mut entry = Entry::default();
        let mut start = 0;
        for (i, band) in bands.iter().enumerate() {
            let mut end = start;
            let mut value = String::new();
            while end < cells.len() && column(cells[end])? == i {
                let c = cells[end];
                if end > start {
                    let prev = cells[end - 1];
                    if c.line < prev.line || c.line == prev.line && c.x < prev.x {
                        return Err(ORDER);
                    }
                }
                value.push_str(c.text.trim());
                end += 1;
            }
            if start == end {
                return Err(ORDER);
            }
            if band.key == "seats" && value.trim_end_matches('人').parse::<u32>().is_err() {
                return Err(ORDER);
            }
            if band.key != "ignore" {
                let p = Position {
                    row: cells[start].line,
                    end: cells[end - 1].line,
                    column: Some(i + 1),
                    ..at
                };
                entry
                    .add(band.key, &band.label, &value, p)
                    .map_err(|_| LIMIT)?;
            }
            start = end;
        }
        if start != cells.len() {
            return Err(ORDER);
        }
        rows.push(entry);
    }
    *next = expected;
    Ok(rows)
}

// Old clients supplied only page strings. Accept explicit tab-separated records
// for review but never interpret a stream of broken lines as separate vacancies.
fn delimited(text: &str, at: Position) -> Check<Vec<Entry>> {
    if !text.lines().any(|line| {
        line.contains('\t') && line.split('\t').any(|h| parse::key(h.trim()) == "title")
    }) {
        return Err(NO_LAYOUT);
    }
    let mut page = Parsed::default();
    parse::document(&mut page, text, "pdf", at, &[], "").map_err(|_| NO_LAYOUT)?;
    if !page.issues.is_empty()
        || page.rows.is_empty()
        || page
            .rows
            .iter()
            .any(|row| row.facts.iter().any(|f| f.at.column.is_none()))
    {
        return Err(NO_LAYOUT);
    }
    Ok(page.rows)
}

pub(super) fn read(
    a: &Value,
    src: &mut Source<'_>,
    parsed: &mut Parsed,
    at: Position,
    budget: &mut usize,
) -> Res<()> {
    allowed(a, &["kind", "url", "pages", "expected_pages", "cells"])?;
    let pages = a["pages"].as_array().ok_or(INPUT)?;
    let expected = a["expected_pages"].as_u64().unwrap_or_default();
    if pages.len() > 100 || expected > 100 {
        return Err(LIMIT.into());
    }
    let geometry = if let Some(raw) = a.get("cells") {
        let all = raw.as_array().ok_or(INPUT)?;
        if all.len() > 100 {
            return Err(LIMIT.into());
        }
        let mut fragments = 100_000usize;
        let mut bytes = MAX_TEXT;
        for page in all {
            let cells = page.as_array().ok_or(INPUT)?;
            fragments = fragments.checked_sub(cells.len()).ok_or(LIMIT)?;
            for v in cells {
                allowed(v, &["x", "y", "width", "text"])?;
                check_size(get(v, "text")?, &mut bytes)?;
                if ["x", "y", "width"].iter().any(|k| !v[*k].is_number()) {
                    return Err(INPUT.into());
                }
            }
        }
        if all.len() != pages.len() {
            issue(&mut src.issues, MISMATCH);
        }
        Some(all)
    } else {
        None
    };
    if pages.is_empty() || expected != pages.len() as u64 {
        issue(&mut src.issues, "PDF 页数未知或缺页");
    }
    issue(&mut src.issues, MANUAL);
    let mut digests = String::new();
    let mut next = Some(1usize);
    for i in 0..pages.len().max(expected as usize) {
        let pos = Position {
            page: Some(i + 1),
            ..at
        };
        let text = match pages.get(i) {
            Some(v) => v.as_str().ok_or(INPUT)?,
            None => "",
        };
        check_size(text, budget)?;
        digests.push_str(&hash(text.as_bytes()));
        let result = if i >= pages.len() {
            Err("PDF 未收到该页")
        } else if text.trim().is_empty() {
            Err("PDF 该页为空白或扫描件")
        } else if let Some(all) = geometry {
            if let Some(raw) = all.get(i).and_then(Value::as_array) {
                digests.push_str(&hash(&serde_json::to_vec(raw).map_err(|_| INPUT)?));
                locate(raw, text).and_then(|cells| numbered(&cells, pos, &mut next))
            } else {
                Err(MISMATCH)
            }
        } else {
            delimited(text, pos)
        };
        let (rows, reason) = match result {
            Ok(mut entries) => {
                let count = entries.len();
                if parsed.rows.len() + count > 500 {
                    return Err(LIMIT.into());
                }
                parsed.rows.append(&mut entries);
                (count, MANUAL)
            }
            Err(why) => {
                issue(&mut src.issues, why);
                next = None;
                (0, why)
            }
        };
        src.pages
            .push(json!({"page":i+1,"status":"review","rows":rows,"reasons":[reason]}));
    }
    src.version = hash(digests.as_bytes());
    // An explicit heading identifies a parent, while the unit remains separately
    // quoted in each row. Never infer an employer from the attachment URL.
    static ORG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([^\s，。]{2,60}?(?:大学|学院|公司|集团|研究院))\s*(?:20\d\d|公开招聘|招聘)")
            .unwrap()
    });
    if geometry.is_some() && !parsed.rows.is_empty() {
        let heading = pages
            .first()
            .and_then(Value::as_str)
            .and_then(|s| s.lines().next())
            .unwrap_or_default();
        if let Some(caps) = ORG.captures(heading.trim()) {
            parsed.common.add(
                "employer",
                "公告抬头",
                &caps[1],
                Position {
                    page: Some(1),
                    row: 1,
                    end: 1,
                    ..at
                },
            )?;
        }
    }
    Ok(())
}
