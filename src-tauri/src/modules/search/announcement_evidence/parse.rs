//! Column mapping is per table/sheet/page. Never fill down or reuse labels across jobs.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

const LABELS: &[(&str, &[&str])] = &[
    (
        "title",
        &[
            "岗位名称",
            "岗位标题",
            "职位标题",
            "招聘岗位",
            "招聘岗位及人数",
            "招聘岗位及数量",
            "岗位名称及人数",
            "招聘职位",
            "职位名称",
            "岗位",
            "职位",
            "岗位名",
            "招聘岗位名称",
            "招考职位",
        ],
    ),
    (
        "code",
        &[
            "岗位代码",
            "岗位编号",
            "职位编号",
            "职位代码",
            "招聘岗位代码",
            "岗位编码",
        ],
    ),
    (
        "company",
        &[
            "单位名称",
            "招聘单位",
            "公司名称",
            "用人单位",
            "企业名称",
            "公司",
            "单位",
            "实际用人单位",
        ],
    ),
    (
        "city",
        &[
            "工作城市",
            "工作地点",
            "工作地",
            "所在城市",
            "城市",
            "工作地区",
        ],
    ),
    (
        "metadata",
        &[
            "工作性质",
            "岗位性质",
            "职位性质",
            "用工性质",
            "工作类型",
            "用工类型",
            "用工方式",
            "职位类型",
            "岗位类别",
            "职位类别",
            "招聘类型",
            "招聘类别",
            "所属部门",
            "用人部门",
            "招聘部门",
            "所属机构",
            "发布时间",
            "发布日期",
            "更新时间",
            "薪资范围",
            "薪酬范围",
            "薪资待遇",
            "薪酬待遇",
            "薪资",
        ],
    ),
    (
        "duties",
        &[
            "岗位职责",
            "工作职责",
            "职位职责",
            "主要职责",
            "岗位描述",
            "职位描述",
            "岗位工作内容",
            "职责",
            "工作内容",
            "主要工作内容",
            "工作任务",
        ],
    ),
    (
        "requirements",
        &[
            "任职要求",
            "任职资格",
            "任职条件",
            "资格要求",
            "岗位要求",
            "职位要求",
            "资格条件",
            "招聘条件",
            "招聘要求",
            "其他资格条件",
            "其他条件",
            "其它条件",
            "其他要求",
            "应聘条件",
            "岗位条件",
            "报考条件",
        ],
    ),
    (
        "education",
        &[
            "最低学历",
            "学历要求",
            "官网学历要求",
            "学历",
            "学历学位",
            "学历及学位",
            "学历层次",
            "学历（学位）",
            "学历(学位)",
        ],
    ),
    ("degree", &["学位", "学位要求"]),
    (
        "major",
        &[
            "专业",
            "专业要求",
            "所学专业",
            "专业名称",
            "所需专业",
            "专业限制",
            "学科专业",
            "要求专业",
            "专业类别",
            "专业方向",
        ],
    ),
    (
        "experience",
        &[
            "工作经验",
            "工作经历",
            "经验要求",
            "工作年限",
            "官网工作年限",
            "官网经验要求",
            "官网经验门槛",
            "工作经验要求",
            "经验",
            "工作经历要求",
        ],
    ),
    (
        "graduation",
        &[
            "毕业时间",
            "毕业年份",
            "毕业届别",
            "届别",
            "招聘对象",
            "毕业时间要求",
        ],
    ),
    (
        "language",
        &["外语要求", "语言要求", "外语水平", "英语要求", "语言能力"],
    ),
    (
        "skills",
        &[
            "技能要求",
            "专业技能",
            "技能",
            "能力要求",
            "技术要求",
            "编程要求",
        ],
    ),
    ("certificate", &["资格证书", "证书要求", "证书", "职业资格"]),
    (
        "deadline",
        &[
            "截止日期",
            "报名截止时间",
            "截止提示",
            "应聘截止时间",
            "招聘截止时间",
            "报名截止",
            "投递截止时间",
            "截止时间",
            "报名截止日期",
            "报名时间",
        ],
    ),
    (
        "common",
        &[
            "统一要求",
            "统一条件",
            "公共要求",
            "公共条件",
            "基本条件",
            "基本要求",
            "通用要求",
            "共同要求",
            "所有岗位要求",
            "各岗位统一要求",
        ],
    ),
    (
        "ignore",
        &[
            "序号",
            "编号",
            "联系人",
            "联系电话",
            "电子邮箱",
            "联系方式",
            "邮箱",
            "电话",
            "联系地址",
            "招聘人数",
            "所需人数",
            "招聘数量",
        ],
    ),
];
pub(super) fn key(label: &str) -> &'static str {
    LABELS
        .iter()
        .find_map(|(k, labels)| labels.contains(&label).then_some(*k))
        .unwrap_or("other")
}
static MARKER: LazyLock<Regex> = LazyLock::new(|| {
    let labels = LABELS
        .iter()
        .flat_map(|(_, v)| v.iter().map(|s| regex::escape(s)))
        .collect::<Vec<_>>()
        .join("|");
    Regex::new(&format!(
        r"(?:^|[\s。；;，,！!？?｜|])(?:[（(]?[一二三四五六七八九十0-9０-９]+[、.．）)]\s*|[·•●▪◆*－\-]\s*)?(?:【\s*)?({labels})\s*(?:】\s*[：:]?|[：:])"
    ))
    .expect("fixed labels")
});

fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}'
    )
}

fn marker_start(m: &regex::Captures<'_>) -> usize {
    let full = m.get(0).unwrap();
    let first = full.as_str().chars().next().unwrap();
    full.start()
        + if full.start() > 0 && "。；;，,！!？?｜|".contains(first) {
            first.len_utf8()
        } else {
            0
        }
}

fn unknown_heading(text: &str) -> bool {
    text.split_once(['：', ':']).is_some_and(|(label, _)| {
        let s = label.trim();
        (2..=12).contains(&s.chars().count())
            && s.chars().all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
            && key(s) == "other"
    })
}

struct Record {
    cells: Vec<String>,
    first: usize,
    last: usize,
}
fn records(text: &str, csv: bool) -> Res<Vec<Record>> {
    let mut result = vec![];
    let mut record = Record {
        cells: vec![],
        first: 1,
        last: 1,
    };
    let mut cell = String::new();
    let mut quoted = false;
    let mut closed = false;
    let separator = if csv { ',' } else { '\t' };
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut count = 0;
    while let Some(mut ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            ch = '\n';
        }
        if ch == '"' && csv {
            if quoted && chars.peek() == Some(&'"') {
                chars.next();
                cell.push('"');
            } else if quoted {
                quoted = false;
                closed = true;
            } else if cell.is_empty() && !closed {
                quoted = true;
            } else {
                return Err("CSV 引号与列边界不符".into());
            }
        } else if !quoted && (ch == separator || ch == '\n') {
            closed = false;
            record.cells.push(std::mem::take(&mut cell));
            count += 1;
            if count > 60_000 || record.cells.len() > 128 {
                return Err(LIMIT.into());
            }
            if ch == '\n' {
                let next = record.last + 1;
                if record.cells.iter().any(|c| !c.trim().is_empty()) {
                    result.push(record);
                }
                record = Record {
                    cells: vec![],
                    first: next,
                    last: next,
                };
            }
        } else if closed {
            return Err("CSV 引号后存在不明确的列内容".into());
        } else {
            cell.push(ch);
            if ch == '\n' {
                record.last += 1;
            }
        }
    }
    if quoted {
        return Err("CSV 单元格未结束".into());
    }
    if !record.cells.is_empty() || !cell.trim().is_empty() {
        if record.cells.len() >= 128 {
            return Err(LIMIT.into());
        }
        record.cells.push(cell);
        result.push(record);
    }
    Ok(result)
}

struct Column {
    label: String,
    key: &'static str,
}
fn header(cells: &[String]) -> Option<Vec<Column>> {
    let mut columns = vec![];
    for value in cells {
        if value.len() > 150 {
            return None;
        }
        let label: String = value
            .chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '：' | ':'))
            .collect();
        let key = if has(
            &label,
            &[
                "联系人",
                "联系电话",
                "咨询电话",
                "联系邮箱",
                "联系方式",
                "电子邮箱",
            ],
        ) {
            "ignore"
        } else {
            key(&label)
        };
        columns.push(Column { key, label });
    }
    columns.iter().any(|c| c.key == "title").then_some(columns)
}
fn table_row(parsed: &mut Parsed, columns: &[Column], cells: &[String], at: Position) -> Res<()> {
    if cells.len() != columns.len() {
        issue(&mut parsed.issues, "岗位表列数不一致，已停止使用错列行");
        return Ok(());
    }
    let mut row = Entry::default();
    for (i, (col, value)) in columns.iter().zip(cells).enumerate() {
        if col.key == "ignore" {
            continue;
        }
        if value.trim().is_empty() {
            if !matches!(col.key, "other" | "city" | "deadline" | "code") {
                issue(&mut row.issues, "岗位表中存在空白条件或主体，未沿用相邻行");
            }
            continue;
        }
        if col.label.is_empty() || col.key == "common" {
            issue(&mut row.issues, "存在未识别或跨栏列名");
            continue;
        }
        if matches!(col.key, "title" | "company" | "code") && value.contains(['\n', '\r']) {
            issue(&mut row.issues, "岗位标识含多行，可能对应多个岗位");
        }
        row.add(
            col.key,
            &col.label,
            value,
            Position {
                column: Some(i + 1),
                ..at
            },
        )?;
    }
    if row.get("title").is_empty() || TOTAL.is_match(row.get("title")) {
        issue(&mut parsed.issues, "有未对应到岗位的表格内容");
        return Ok(());
    }
    parsed.push(row)
}

static NUMBERED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[一二三四五六七八九十]+[、.]|[（(][一二三四五六七八九十]+[）)])\s*").unwrap()
});
static BULLET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[（(]?[一二三四五六七八九十0-9]{1,4}[、.．）)]|[•●▪◆\-])\s*").unwrap()
});
static ROLE_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:岗位|职位)\s*[一二三四五六七八九十0-9]{1,4}\s*[：:]\s*(.+)$").unwrap()
});
static ROLE_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"^[\p{Han}A-Za-z0-9（）() /·\-]{1,32}(?:岗|岗位|工程师|经理|专员|顾问|助理|人员|实习生|设计师|研究员|分析师|主管|总监|教师|运营|编辑|技术员)$"
).unwrap()
});
// A short parenthetical specialisation can wrap after a title. Section
// numbers and eligibility clauses are never part of the identity.
fn title_suffix(line: &str) -> bool {
    let Some(inner) = line
        .strip_prefix('（')
        .and_then(|s| s.strip_suffix('）'))
        .or_else(|| line.strip_prefix('(').and_then(|s| s.strip_suffix(')')))
    else {
        return false;
    };
    let inner = inner.trim();
    (2..=48).contains(&inner.chars().count())
        && !inner
            .chars()
            .all(|c| c.is_numeric() || "一二三四五六七八九十".contains(c))
        && !inner.contains(['：', ':', '。', '；', ';', '（', '）', '(', ')', '，', ','])
        && !has(
            inner,
            &[
                "仅限",
                "须为",
                "不限",
                "必须",
                "专业",
                "学历",
                "学位",
                "硕士",
                "本科",
                "博士",
                "年经验",
                "岗位职责",
                "任职",
                "要求",
                "条件",
                "截止",
                "招聘人数",
                "见附件",
                "已结束",
            ],
        )
}
static HEADCOUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:[，,、\s]+|[（(])\s*(?:招聘)?\d+\s*[名人][）)]?\s*$").unwrap()
});
static TOTAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?:岗位|职位|工种)\s*(?:共|计|约)?\s*[0-9一二三四五六七八九十]+\s*[个类种]|(?:共|计)\s*\d+\s*个(?:岗位|职位)|岗位汇总|岗位总数|招聘计划表|岗位一览表|详见附"
).unwrap()
});
pub(super) fn title(raw: &str) -> &str {
    HEADCOUNT
        .find(raw)
        .map_or(raw, |m| raw[..m.start()].trim_end())
}

#[derive(Default)]
struct Prose {
    row: Entry,
    section: Option<(&'static str, String, bool)>,
    pending_heading: Option<String>,
    administrative: bool,
}
impl Prose {
    fn end_section(&mut self, parsed: &mut Parsed) {
        self.pending_heading = None;
        if matches!(self.section.take(),Some((k,_,false)) if k!="title") {
            let issues = if self.row.facts.is_empty() {
                &mut parsed.issues
            } else {
                &mut self.row.issues
            };
            issue(issues, "栏目只有标题，内容未可靠解析");
        }
    }
    fn finish(&mut self, parsed: &mut Parsed) -> Res<()> {
        self.end_section(parsed);
        let row = std::mem::take(&mut self.row);
        if row.facts.is_empty() {
            return Ok(());
        }
        if row.get("title").is_empty() && row.fallback.is_empty() {
            issue(&mut parsed.issues, "未能把文字条件对应到具体岗位");
            return Ok(());
        }
        parsed.push(row)
    }
    fn add(
        &mut self,
        parsed: &mut Parsed,
        label: &str,
        text: &str,
        at: Position,
        fallback: &str,
        continuation: bool,
    ) -> Res<()> {
        let mut k = key(label);
        if k == "title" && TOTAL.is_match(text) {
            self.finish(parsed)?;
            issue(&mut parsed.issues, "招聘数量汇总未作为单个岗位");
            return Ok(());
        }
        // A generic "basic conditions" heading inside a job cannot become a
        // notice-wide constraint on every subsequent job.
        if k == "common" && !self.row.facts.is_empty() {
            k = "requirements";
        }
        if k == "common" && !parsed.rows.is_empty() {
            issue(&mut parsed.issues, "公共条件出现于岗位之后，适用范围待核");
            return Ok(());
        }
        if k == "ignore" {
            return Ok(());
        }
        // Metadata is local to this vacancy. Blank labels may not become a
        // continuation section that consumes the next duty, heading or job.
        if matches!(k, "metadata" | "deadline") {
            if text.is_empty() || (self.row.facts.is_empty() && fallback.is_empty()) {
                return Ok(());
            }
            if k == "metadata"
                && self
                    .row
                    .facts
                    .iter()
                    .any(|f| f.label == label && f.text != text)
            {
                issue(&mut self.row.issues, "岗位元数据存在冲突");
            }
            if k == "deadline" && has(text, &["已截止", "已结束", "已停止", "已关闭"]) {
                issue(&mut self.row.issues, "原文提示截止，请复核");
            }
        }
        self.administrative = false;
        if k == "company"
            && !self.row.get("title").is_empty()
            && self.row.get("duties").is_empty()
            && !text.is_empty()
        {
            return self.row.add(k, label, text, at);
        }
        if matches!(k, "company" | "common" | "title") {
            self.finish(parsed)?;
        }
        if text.is_empty() {
            self.section = Some((k, label.to_owned(), false));
            return Ok(());
        }
        if k == "company" || k == "common" {
            return parsed.common.add(k, label, text, at);
        }
        if k != "title" && self.row.facts.is_empty() {
            if fallback.is_empty() {
                issue(&mut parsed.issues, "未能把文字条件对应到具体岗位");
                return Ok(());
            }
            self.row.fallback = fallback.to_owned();
        }
        if !continuation
            && !self.row.get(k).is_empty()
            && matches!(k, "duties" | "requirements" | "code")
        {
            issue(&mut self.row.issues, "重复岗位栏目，需核对段落边界");
        }
        self.row.add(k, label, text, at)?;
        if matches!(k, "duties" | "requirements") {
            self.section = Some((k, label.to_owned(), true));
        } else if matches!(
            k,
            "skills"
                | "language"
                | "certificate"
                | "major"
                | "education"
                | "degree"
                | "experience"
                | "graduation"
        ) {
            // A following free-form requirement need not describe the same
            // attribute as this explicitly labelled sentence.
            self.section = Some(("requirements", "任职要求".into(), true));
        }
        Ok(())
    }
    fn unassigned(&mut self, text: &str, at: Position) -> Res<()> {
        issue(&mut self.row.issues, "存在未分配文字，请核对段落边界");
        self.row.add("other", "待核原文", text, at)?;
        if let Some(f) = self.row.facts.last_mut() {
            f.original = Some(text.to_owned());
        }
        Ok(())
    }
    // Continue the currently open prose field until a real heading, metadata,
    // table or role boundary. A number is optional and cannot establish scope.
    fn prose_text(
        &mut self,
        parsed: &mut Parsed,
        line: &str,
        at: Position,
        fallback: &str,
    ) -> Res<()> {
        let text = line.trim();
        if text.is_empty() {
            return Ok(());
        }
        if let Some((k, label, seen)) = self.section.take() {
            let heading = self.pending_heading.take();
            if text.len() < 100 && has(text, &["岗位名称", "招聘职位", "招聘岗位", "职位名称"])
            {
                issue(&mut parsed.issues, "存在未分配的岗位，请核对段落边界");
                return self.finish(parsed);
            }
            if unknown_heading(text) || k == "other" {
                // Hold an unknown heading for review. Do not drop hard conditions
                // following it, nor let it end the rest of this job.
                issue(&mut self.row.issues, "未识别栏目，需核对原文适用范围");
                self.row.add("other", "未识别栏目", text, at)?;
                if let Some(f) = self.row.facts.last_mut() {
                    f.original = Some(text.to_owned());
                }
                self.section = Some(("other", "未识别栏目".into(), true));
                return Ok(());
            }
            self.add(parsed, &label, text, at, fallback, true)?;
            if let Some(f) = self
                .row
                .facts
                .last_mut()
                .filter(|f| f.at.row == at.row && f.key == k)
            {
                if let Some(header) = heading {
                    f.original = Some(format!("{header}\n{text}"));
                } else if seen {
                    f.original = Some(text.to_owned());
                }
            }
            if k == "common" {
                self.section = Some((k, label, true));
            }
        } else if !self.row.facts.is_empty() {
            // A condition after metadata has no reliable column. Keep its
            // wording under review without silently inheriting the old label.
            if self
                .row
                .facts
                .last()
                .is_some_and(|f| matches!(f.key, "metadata" | "deadline" | "city" | "other"))
                && !ROLE_NAME.is_match(text)
                && !has(text, &["岗位名称", "招聘职位", "招聘岗位", "职位名称"])
            {
                self.unassigned(text, at)?;
            } else {
                issue(&mut self.row.issues, "存在未分配文字，请核对段落边界");
            }
        } else if has(
            text,
            &[
                "专业", "学历", "毕业", "资格", "应届", "经验", "职责", "必须", "须为", "仅限",
                "编程", "外语",
            ],
        ) {
            issue(&mut parsed.issues, "存在无法定位适用范围的条件");
        }
        Ok(())
    }
    fn line(
        &mut self,
        parsed: &mut Parsed,
        line: &str,
        at: Position,
        fallback: &str,
        next: &str,
    ) -> Res<()> {
        let raw = line;
        let line = raw.trim_start_matches(invisible).trim_start();
        if line.is_empty() {
            return Ok(());
        }
        if self.section.is_none() && title_suffix(line) {
            if let Some(previous) = self.row.facts.last_mut().filter(|f| {
                f.key == "title"
                    && f.at.row == f.at.end
                    && f.at.row.checked_add(1) == Some(at.row)
                    && f.at.page == at.page
                    && f.at.sheet == at.sheet
                    && f.at.attachment == at.attachment
            }) {
                previous.text.push('\n');
                previous.text.push_str(line);
                previous.at.end = at.row;
                return Ok(());
            }
        }
        if let Some(c) = ROLE_MARKER.captures(line) {
            return self.add(parsed, "岗位名称", &c[1], at, fallback, false);
        }
        let rest = NUMBERED.replace(line, "");
        let heading = rest.trim_end_matches(['：', ':']).trim();
        let k = key(heading);
        let numbered = rest.len() != line.len();
        if numbered
            && !heading.contains(['。', '；', '：', ':'])
            && heading.chars().count() <= 24
            && has(
                heading,
                &[
                    "薪酬",
                    "待遇",
                    "报名",
                    "联系方式",
                    "招聘程序",
                    "招聘流程",
                    "其他事项",
                    "考核程序",
                    "聘用程序",
                ],
            )
        {
            self.finish(parsed)?;
            self.administrative = true;
            return Ok(());
        }
        if self.administrative && !matches!(k, "title" | "duties" | "requirements" | "common") {
            if has(line, &["仅限", "仅招", "须具备", "不得报名"]) {
                issue(&mut parsed.issues, "其他栏目含待核资格条件");
            }
            if !["岗位名称", "职位名称", "招聘岗位"]
                .iter()
                .any(|p| BULLET.replace(line, "").starts_with(p))
            {
                return Ok(());
            }
        }
        if matches!(k, "title" | "duties" | "requirements" | "common") {
            self.end_section(parsed);
            self.add(parsed, heading, "", at, fallback, false)?;
            self.pending_heading = Some(raw.to_owned());
            return Ok(());
        }
        let mut markers = MARKER.captures_iter(line).peekable();
        if let Some(first) = markers.peek() {
            let prefix = line[..marker_start(first)].trim();
            // e.g. "复核项目。任职要求：…" contains both the preceding
            // field's final sentence and a new field on this physical line.
            if !BULLET.replace(prefix, "").trim().is_empty() {
                let original_prefix =
                    raw[..raw.len() - line.len() + marker_start(first)].trim_end();
                if self.section.is_some() {
                    self.prose_text(parsed, original_prefix, at, fallback)?;
                } else if !self.row.facts.is_empty()
                    || (!fallback.is_empty() && key(&first[1]) != "title")
                {
                    // A label later on the line cannot erase a leading clause,
                    // even when a preceding metadata field closed the section.
                    if self.row.facts.is_empty() {
                        self.row.fallback = fallback.to_owned();
                    }
                    self.unassigned(original_prefix, at)?;
                }
            }
            self.end_section(parsed);
            while let Some(m) = markers.next() {
                let end = markers.peek().map_or(line.len(), marker_start);
                let value = line[m.get(0).unwrap().end()..end].trim();
                let label = &m[1];
                self.add(parsed, label, value, at, fallback, false)?;
                let start = marker_start(&m);
                let source = if start == 0 {
                    raw[..raw.len() - line.len() + end].trim_end()
                } else {
                    line[start..end].trim_end()
                };
                if value.is_empty() && self.section.is_some() {
                    self.pending_heading = Some(source.to_owned());
                } else if let Some(f) = self
                    .row
                    .facts
                    .last_mut()
                    .filter(|f| f.at.row == at.row && f.label == label && f.text == value)
                {
                    f.original = Some(source.to_owned());
                }
            }
            return Ok(());
        }
        let prefix = BULLET.find(line);
        let rest = line[prefix.as_ref().map_or(0, |m| m.end())..].trim();
        let name = rest
            .strip_prefix('【')
            .and_then(|s| s.strip_suffix('】'))
            .unwrap_or(rest);
        let next_label = next
            .trim_start_matches(invisible)
            .trim_start_matches('【')
            .split(['：', ':', '】'])
            .next()
            .unwrap_or_default()
            .trim();
        let ambiguous_heading = name.len() < 100
            && (name.starts_with("岗位")
                || name.starts_with("职位")
                || (rest.starts_with('【')
                    && rest.ends_with('】')
                    && !self.row.get("duties").is_empty()
                    && key(next_label) == "duties"));
        if (ROLE_NAME.is_match(title(name)) || ambiguous_heading)
            && matches!(
                key(next_label),
                "metadata"
                    | "duties"
                    | "code"
                    | "city"
                    | "company"
                    | "requirements"
                    | "major"
                    | "education"
            )
            && ![
                "协助", "配合", "参与", "支持", "负责", "对接", "跟进", "跟踪", "指导", "协调",
                "服务", "管理", "带领",
            ]
            .iter()
            .any(|p| name.starts_with(p))
            && !matches!(self.section, Some(("title", _, _)))
        {
            self.add(parsed, "岗位名称", name, at, fallback, false)?;
            if prefix.is_none() || ambiguous_heading {
                issue(&mut self.row.issues, "无标识的岗位标题，请核对分段");
            }
            return Ok(());
        }
        self.prose_text(parsed, raw, at, fallback)
    }
}
pub(super) fn document(
    parsed: &mut Parsed,
    text: &str,
    kind: &str,
    base: Position,
    positions: &[(u16, usize)],
    fallback: &str,
) -> Res<()> {
    if text.contains(['\u{fffd}', '\u{000c}']) {
        issue(&mut parsed.issues, "原文有缺字或未标注的分页");
    }
    let mut prose = Prose::default();
    let mut columns: Option<Vec<Column>> = None;
    let mut sheet = None;
    let mut lines = records(text, kind == "csv")?.into_iter().peekable();
    while let Some(mut rec) = lines.next() {
        let mut at = Position {
            row: rec.first,
            end: rec.last,
            ..base
        };
        if kind == "xlsx" {
            let Some(&(id, row)) = positions.get(rec.first - 1) else {
                issue(&mut parsed.issues, "工作表定位缺失");
                continue;
            };
            if sheet != Some(id) {
                columns = None;
                sheet = Some(id);
            }
            at.sheet = Some(id);
            at.row = row;
            at.end = row;
        }
        // A Word table cell is terminated by a tab, including the last cell.
        if kind == "docx" && rec.cells.last().is_some_and(String::is_empty) {
            rec.cells.pop();
        }
        if rec.cells.len() >= 2 {
            prose.finish(parsed)?;
            if let Some(mapped) = header(&rec.cells) {
                columns = Some(mapped);
            } else if let Some(ref mut cols) = columns {
                if kind == "xlsx" && rec.cells.len() < cols.len() {
                    // The XML omits trailing blanks. Cell references already fixed the other columns.
                    rec.cells.resize(cols.len(), String::new());
                }
                if cols.len() == rec.cells.len()
                    && cols
                        .iter()
                        .zip(&rec.cells)
                        .any(|(c, v)| c.key == "title" && v.trim().is_empty())
                {
                    let labels: Vec<String> = rec
                        .cells
                        .iter()
                        .map(|s| s.split_whitespace().collect())
                        .collect();
                    if labels.iter().filter(|s| key(s) != "other").count() >= 2 {
                        for (col, label) in cols.iter_mut().zip(labels) {
                            if !label.is_empty() && !matches!(col.key, "title" | "company" | "code")
                            {
                                *col = Column {
                                    key: key(&label),
                                    label,
                                };
                            }
                        }
                        issue(&mut parsed.issues, "多层表头，需逐列核对");
                        continue;
                    }
                }
                table_row(parsed, cols, &rec.cells, at)?;
            } else {
                issue(&mut parsed.issues, "岗位表缺少可识别表头或发生跨页断行");
            }
        } else if let Some(cell) = rec.cells.first() {
            if columns.take().is_some() && !NUMBERED.is_match(cell.trim()) {
                issue(&mut parsed.issues, "表格存在跨行或附注，需核对列对应");
            }
            let next = lines
                .peek()
                .filter(|rec| rec.cells.len() == 1)
                .and_then(|r| r.cells.first())
                .map_or("", String::as_str);
            prose.line(parsed, cell.trim(), at, fallback, next)?;
        }
    }
    prose.finish(parsed)
}
