//! Read-only evidence from a public notice and its supplied attachments.
//! No URL/path access. A complete row certifies extraction, never eligibility or availability.
use super::notices;
use crate::{
    domain::{get, has, hash, Res},
    feeds,
};
use serde_json::{json, Value};

mod parse;
mod pdf;
#[cfg(test)]
mod tests;

const LIMIT: &str = "公告或岗位表过长，请拆分后核对";
const INPUT: &str = "仅支持公告原文、公开链接及指定的附件内容";
const MAX_TEXT: usize = 1_500_000;
const MAX_FILES: usize = 8;
type Issues = Vec<&'static str>;

fn issue(issues: &mut Issues, why: &'static str) {
    if !issues.contains(&why) {
        issues.push(why);
    }
}

#[derive(Clone, Copy, Default)]
struct Position {
    attachment: usize,
    page: Option<usize>,
    sheet: Option<u16>,
    row: usize,
    end: usize,
    column: Option<usize>,
}
struct Fact {
    key: &'static str,
    label: String,
    text: String,
    // Only for prose. A continuation has no repeated heading in the original.
    original: Option<String>,
    at: Position,
}
#[derive(Default)]
struct Entry {
    fallback: String,
    facts: Vec<Fact>,
    issues: Issues,
}
impl Entry {
    fn get(&self, key: &str) -> &str {
        self.facts
            .iter()
            .find(|f| f.key == key)
            .map_or("", |f| &f.text)
    }
    fn add(&mut self, key: &'static str, label: &str, text: &str, at: Position) -> Res<()> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        if self.facts.len() >= 64 || text.len() > 24_000 || label.len() > 150 {
            return Err(LIMIT.into());
        }
        self.facts.push(Fact {
            key,
            label: label.trim().to_owned(),
            text: text.to_owned(),
            original: None,
            at,
        });
        Ok(())
    }
}
#[derive(Default)]
struct Parsed {
    common: Entry,
    rows: Vec<Entry>,
    issues: Issues,
}
impl Parsed {
    fn push(&mut self, row: Entry) -> Res<()> {
        if self.rows.len() >= 500 {
            return Err(LIMIT.into());
        }
        self.rows.push(row);
        Ok(())
    }
}

fn allowed(obj: &Value, keys: &[&str]) -> Res<()> {
    if obj
        .as_object()
        .is_none_or(|o| o.keys().any(|k| !keys.contains(&k.as_str())))
    {
        return Err(INPUT.into());
    }
    Ok(())
}
fn optional<'a>(v: &'a Value, key: &str) -> Res<&'a str> {
    if let Some(s) = v.get(key) {
        s.as_str().ok_or_else(|| INPUT.into())
    } else {
        Ok("")
    }
}
fn public(raw: &str) -> Res<&str> {
    let url = feeds::check_web_link(raw)?;
    if url.fragment().is_some() || raw.trim() != raw {
        return Err(INPUT.into());
    }
    Ok(raw)
}
fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default().trim()
}

struct Source<'a> {
    url: &'a str,
    kind: &'a str,
    pages: Vec<Value>,
    common: Entry,
    version: String,
    status: &'static str,
    issues: Issues,
}

fn check_size(text: &str, budget: &mut usize) -> Res<()> {
    *budget = budget.checked_sub(text.len()).ok_or(LIMIT)?;
    if text.contains('\0') {
        return Err(INPUT.into());
    }
    Ok(())
}
fn attachment<'a>(
    a: &'a Value,
    parent: &'a str,
    index: usize,
    parsed: &mut Parsed,
    budget: &mut usize,
) -> Res<Source<'a>> {
    allowed(
        a,
        &[
            "kind",
            "url",
            "data",
            "text",
            "pages",
            "expected_pages",
            "cells",
        ],
    )?;
    let url = match optional(a, "url")? {
        "" => parent,
        u => public(u)?,
    };
    let kind = get(a, "kind")?;
    for key in ["data", "text"] {
        optional(a, key)?;
    }
    if kind.is_empty() || kind.len() > 24 || !kind.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(INPUT.into());
    }
    let mut src = Source {
        url,
        kind,
        pages: vec![],
        common: Entry::default(),
        version: String::new(),
        status: "complete",
        issues: vec![],
    };
    let at = Position {
        attachment: index,
        ..Position::default()
    };
    let start = parsed.rows.len();
    let mut local = Parsed::default();
    match kind {
        "txt" | "csv" | "tsv" => {
            allowed(a, &["kind", "url", "text"])?;
            let text = optional(a, "text")?;
            check_size(text, budget)?;
            src.version = hash(text.as_bytes());
            if let Err(e) = parse::document(&mut local, text, kind, at, &[], "") {
                if e == LIMIT {
                    return Err(e);
                }
                src.status = "failed";
                src.issues.push("附件表格边界损坏，请核对原件");
                local = Parsed::default();
            }
        }
        "xlsx" | "docx" => {
            allowed(a, &["kind", "url", "data"])?;
            match notices::read_office(kind, optional(a, "data")?) {
                Ok(file) => {
                    check_size(&file.text, budget)?;
                    src.version = file.version;
                    if file.skipped || file.uncertain {
                        src.issues.push("存在跳过内容或无法确认的行列位置");
                    }
                    if file.merged {
                        src.issues.push("存在合并单元格，需逐行核对");
                    }
                    parse::document(&mut local, &file.text, kind, at, &file.positions, "")?;
                }
                Err(_) => {
                    src.status = "failed";
                    src.issues.push("附件无法完整读取，请核对原件");
                }
            }
        }
        "pdf" if a.get("pages").is_some() => pdf::read(a, &mut src, &mut local, at, budget)?,
        _ => {
            src.status = "unsupported";
            src.issues.push("暂不支持该附件格式，请人工核对原文");
        }
    }
    // Per-file terms stay with that file. Never spread one venue's conditions
    // to the other sheets of a different attachment.
    check_common(&mut local);
    src.common = local.common;
    for why in local.issues {
        issue(&mut src.issues, why);
    }
    if local.rows.is_empty() && src.status == "complete" {
        src.issues.push("附件未识别到可对应的岗位行");
    }
    if start + local.rows.len() > 500 {
        return Err(LIMIT.into());
    }
    parsed.rows.append(&mut local.rows);
    if src.status == "complete" && !src.issues.is_empty() {
        src.status = "review";
    }
    Ok(src)
}

fn check_common(parsed: &mut Parsed) {
    if parsed
        .common
        .facts
        .iter()
        .filter(|f| f.key == "company")
        .count()
        > 1
    {
        issue(&mut parsed.issues, "存在多家招聘单位，请逐岗核对");
        parsed.common.facts.retain(|f| f.key != "company");
    }
}

pub(crate) fn handle(v: &Value) -> Res<Value> {
    allowed(
        v,
        &[
            "op",
            "url",
            "text",
            "company",
            "captured_at",
            "attachments",
            "attachment_required",
        ],
    )?;
    if v.get("op").is_some() && v["op"] != "search_notice_evidence" {
        return Err(INPUT.into());
    }
    inspect(v, "")
}

fn inspect(v: &Value, fallback_title: &str) -> Res<Value> {
    let url = public(get(v, "url")?)?;
    let company = optional(v, "company")?.trim();
    let captured = optional(v, "captured_at")?;
    if company.len() > 600
        || company.contains(['\r', '\n', '\t', '\0'])
        || (!captured.is_empty()
            && chrono::NaiveDateTime::parse_from_str(captured, "%Y-%m-%d %H:%M:%S").is_err()
            && chrono::DateTime::parse_from_rfc3339(captured).is_err())
    {
        return Err(INPUT.into());
    }
    let body = optional(v, "text")?;
    let mut budget = MAX_TEXT;
    check_size(body, &mut budget)?;
    let mut parsed = Parsed::default();
    parse::document(
        &mut parsed,
        body,
        "txt",
        Position::default(),
        &[],
        fallback_title,
    )?;
    let mut docs = vec![Source {
        url,
        kind: "notice",
        pages: vec![],
        common: Entry::default(),
        version: hash(body.as_bytes()),
        status: "complete",
        issues: vec![],
    }];
    let files = match v.get("attachments") {
        None => &[][..],
        Some(a) => a.as_array().ok_or(INPUT)?.as_slice(),
    };
    if files.len() > MAX_FILES
        || files.iter().map(|f| field(f, "data").len()).sum::<usize>() > 12 * 1024 * 1024
    {
        return Err(LIMIT.into());
    }
    let required = match v.get("attachment_required") {
        None => false,
        Some(x) => x.as_bool().ok_or(INPUT)?,
    } || has(
        body,
        &[
            "附件",
            "附表",
            "附录",
            "另见岗位表",
            "详见岗位表",
            "见岗位表格",
        ],
    );
    let mut status = "complete";
    if required && (files.is_empty() || files.len() < attachment_count(body)) {
        issue(&mut parsed.issues, "未收到所需附件");
    }
    for (i, file) in files.iter().enumerate() {
        let doc = attachment(file, url, i + 1, &mut parsed, &mut budget)?;
        if doc.status == "failed" || doc.status == "unsupported" && status != "failed" {
            status = doc.status;
        }
        for why in &doc.issues {
            issue(&mut parsed.issues, why);
        }
        docs.push(doc);
    }
    if parsed.rows.is_empty() {
        issue(&mut parsed.issues, "未定位到岗位原文");
    }
    check_common(&mut parsed);
    let common = render(&parsed.common);
    // The common text and the source URL repeat per returned row.
    if common.len() > 12_000 || (common.len() + url.len()) * parsed.rows.len() > 2_000_000 {
        return Err(LIMIT.into());
    }
    let view = View {
        docs: &docs,
        captured,
        common: &parsed.common,
        common_text: &common,
        company,
        required,
        issues: &parsed.issues,
    };
    let common_evidence: Vec<_> = parsed
        .common
        .facts
        .iter()
        .map(|f| view.evidence(f, "common"))
        .collect();
    let mut rows = Vec::new();
    let mut bytes = 0;
    for entry in &parsed.rows {
        let row = view.row(entry);
        if row["evidence"].as_array().map_or(0, Vec::len) + common_evidence.len() > 128
            || field(&row, "jd").chars().count() > 18_000
            || field(&row, "common_requirements").chars().count() > 18_000
        {
            return Err(LIMIT.into());
        }
        bytes += serde_json::to_vec(&row).map_err(|_| LIMIT)?.len();
        if bytes > 10 * 1024 * 1024 {
            return Err(LIMIT.into());
        }
        rows.push(row);
    }
    let complete = parsed.issues.is_empty() && rows.iter().all(|r| r["complete"] == true);
    if !complete && status == "complete" {
        status = "review";
    }
    let attachments: Vec<_> = docs
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, d)| {
            let mut reasons: Vec<_> = d.issues.iter().map(|s| s.to_string()).collect();
            for page in d.pages.iter().filter(|p| p["rows"] == 0) {
                reasons.push(format!(
                    "第 {} 页（{}）",
                    page["page"],
                    page["reasons"][0].as_str().unwrap_or("无法定位")
                ));
            }
            json!({"attachment":i,"kind":d.kind,"source":d.url,"version":d.version,
               "status":d.status,"reasons":reasons,"pages":d.pages})
        })
        .collect();
    let mut reasons = parsed.issues;
    for e in &rows {
        if e["complete"] != true {
            issue(&mut reasons, "部分岗位需逐行复核");
            break;
        }
    }
    Ok(
        json!({"status":status,"complete":complete,"source":url,"version":docs[0].version,
        "reasons":reasons,"captured_at":captured,"common_requirements":common,"common_evidence":common_evidence,
        "attachments":attachments,"rows":rows}),
    )
}

fn render(entry: &Entry) -> String {
    let mut out = String::new();
    let mut previous: Option<&Fact> = None;
    for fact in &entry.facts {
        if matches!(
            fact.key,
            "company" | "code" | "title" | "city" | "serial" | "employer"
        ) {
            previous = None;
            continue;
        }
        let same_line = previous.is_some_and(|prev| {
            prev.original.is_some()
                && fact.original.is_some()
                && prev.at.column.is_none()
                && fact.at.column.is_none()
                && prev.at.attachment == fact.at.attachment
                && prev.at.page == fact.at.page
                && prev.at.sheet == fact.at.sheet
                && prev.at.end == fact.at.row
        });
        if !out.is_empty() && !same_line {
            out.push('\n');
        }
        if let Some(raw) = &fact.original {
            out.push_str(if same_line { raw } else { raw.trim_start() });
        } else {
            out.push_str(&fact.label);
            out.push('：');
            out.push_str(&fact.text);
        }
        previous = Some(fact);
    }
    out
}
fn missing(text: &str) -> bool {
    matches!(
        text.trim(),
        "" | "-"
            | "—"
            | "/"
            | "无"
            | "见上"
            | "同上"
            | "略"
            | "待定"
            | "详见公告"
            | "待补"
            | "不详"
            | "未写"
            | "未知"
            | "见官网"
            | "待核"
            | "未说明"
            | "未披露"
            | "未注明"
            | "暂无"
    ) || has(
        text,
        &[
            "见附件",
            "见附表",
            "见附录",
            "详见岗位表",
            "待核实",
            "点击查看",
            "详见官网",
            "详见公告",
            "暂未公布",
            "暂未披露",
        ],
    )
}
fn unrestricted(key: &str, text: &str) -> bool {
    let s = text.trim_matches(['。', '；', ' ']);
    matches!(s, "不限" | "无限制" | "不作限制" | "无要求")
        || matches!(
            (key, s),
            (
                "major",
                "专业不限" | "不限专业" | "不限制专业" | "无专业限制"
            ) | ("education", "学历不限" | "不限学历")
                | (
                    "experience",
                    "经验不限"
                        | "工作年限不限"
                        | "工作经验不限"
                        | "不限经验"
                        | "无经验要求"
                        | "无需经验"
                )
                | ("language", "语言不限" | "外语不限")
        )
}
fn state(f: &Fact) -> &'static str {
    if missing(&f.text) {
        "read_failed"
    } else if unrestricted(f.key, &f.text) {
        "unrestricted"
    } else {
        "extracted"
    }
}

// Read only explicit clauses. This does not infer eligibility or degrees from a title.
fn disclosures(entry: &Entry, common: &Entry, local: &Entry, fields: &mut Value, why: &mut Issues) {
    for (key, markers, free) in [
        (
            "major",
            &["专业", "学科"][..],
            &["专业不限", "不限专业", "无专业限制", "不限制专业"][..],
        ),
        (
            "education",
            &["学历", "本科", "专科", "大专", "硕士", "博士"][..],
            &["学历不限", "不限学历", "无学历限制"][..],
        ),
        (
            "experience",
            &["经验", "工作年限", "工作经历"][..],
            &[
                "经验不限",
                "工作经验不限",
                "工作年限不限",
                "不限经验",
                "无经验要求",
                "无需经验",
                "无需工作经验",
            ][..],
        ),
        (
            "graduation",
            &["届毕业", "应届", "毕业时间", "届别"][..],
            &["届别不限", "不限届别", "毕业时间不限"][..],
        ),
        (
            "language",
            &["英语", "语言要求", "外语", "四级", "六级", "雅思", "托福"][..],
            &["语言不限", "英语不限", "外语不限", "无外语要求"][..],
        ),
        (
            "skills",
            &["编程", "技能", "熟练使用", "熟练掌握", "Python", "代码"][..],
            &["技能不限", "无技能要求"][..],
        ),
    ] {
        let mut unrestricted_seen = fields[key] == "unrestricted";
        let mut stated = fields[key] == "extracted";
        let mut restricted = stated && !has(entry.get(key), &["优先", "加分", "更佳"]);
        for f in entry
            .facts
            .iter()
            .chain(common.facts.iter())
            .chain(local.facts.iter())
            .filter(|f| matches!(f.key, "requirements" | "common") || f.key == key)
        {
            for clause in f.text.split(['，', ',', '。', '；', ';', '\n', '、']) {
                let s = clause.trim().trim_start_matches(|c: char| {
                    c.is_ascii_digit() || matches!(c, '.' | ' ' | '）' | '(' | '（')
                });
                if free.contains(&s) {
                    unrestricted_seen = true;
                    continue;
                }
                if !has(s, markers) || has(s, &["是否", "尚未说明", "未说明", "详见", "未披露"])
                {
                    continue;
                }
                stated = true;
                if !has(s, &["优先", "加分", "更佳", "鼓励"]) {
                    restricted = true;
                }
            }
        }
        if fields[key] == "conflict" || fields[key] == "read_failed" {
            continue;
        }
        if unrestricted_seen && restricted {
            fields[key] = json!("conflict");
            issue(why, "公共条件与岗位条件或不同栏目相冲突");
        } else if unrestricted_seen {
            fields[key] = json!("unrestricted");
        } else if stated {
            fields[key] = json!("extracted");
        }
    }
}

fn attachment_count(text: &str) -> usize {
    static NUMBER: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?:附件|附表|附录)\s*[：:]?\s*([1-9]\d?)(?:[^\d]|$)").unwrap()
    });
    NUMBER
        .captures_iter(text)
        .filter_map(|c| c[1].parse().ok())
        .max()
        .unwrap_or_default()
}
struct View<'a> {
    docs: &'a [Source<'a>],
    common: &'a Entry,
    common_text: &'a str,
    company: &'a str,
    captured: &'a str,
    required: bool,
    issues: &'a Issues,
}
impl View<'_> {
    fn evidence(&self, f: &Fact, scope: &str) -> Value {
        let p = f.at;
        let d = &self.docs[p.attachment];
        json!({"field":f.key,"label":f.label,"text":f.text,"quote":f.text,"status":state(f),
               "source":d.url,"version":d.version,"scope":scope,"level":"notice","checkedAt":self.captured,
               "attachment":p.attachment,"page":p.page,"sheet":p.sheet.map(|n|format!("sheet{n}.xml")),"row":p.row,"row_end":p.end,"column":p.column})
    }
    fn row(&self, entry: &Entry) -> Value {
        let mut why = self.issues.clone();
        for reason in &entry.issues {
            issue(&mut why, reason);
        }
        let title = parse::title(if entry.get("title").is_empty() {
            &entry.fallback
        } else {
            entry.get("title")
        });
        // Preserve the actual line break and span in the original quote only.
        let title = title.replace(['\n', '\r'], "");
        let local = &self.docs[entry.facts[0].at.attachment].common;
        let common_text = [self.common_text, &render(local)]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let company = [
            entry.get("company"),
            local.get("company"),
            self.common.get("company"),
            self.company,
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("");
        let employer = local.get("employer");
        let combined;
        let company = if !employer.is_empty() && !company.contains(employer) {
            combined = format!("{employer} · {company}");
            &combined
        } else {
            company
        };
        if missing(company) || missing(&title) {
            issue(&mut why, "岗位名称或招聘主体待核");
        }
        if self.required && !entry.facts.iter().any(|f| f.at.attachment > 0) {
            issue(&mut why, "正文岗位尚未与所需附件行唯一对应");
        }
        let mut fields = json!({});
        let mut evidence = Vec::new();
        let mut qualification = false;
        let mut duties = false;
        for f in &entry.facts {
            let s = state(f);
            if s == "read_failed" {
                issue(&mut why, "字段为占位文字或引用未展开");
            }
            if fields.get(f.key).is_some()
                && !matches!(f.key, "other" | "metadata" | "requirements" | "duties")
            {
                fields[f.key] = json!("conflict");
                issue(&mut why, "同一字段出现多次，需核对原文");
            } else {
                fields[f.key] = json!(s);
            }
            if f.key == "duties" && s == "extracted" && f.text.chars().count() >= 4 {
                duties = true;
            }
            if matches!(
                f.key,
                "major"
                    | "education"
                    | "experience"
                    | "skills"
                    | "graduation"
                    | "language"
                    | "requirements"
                    | "certificate"
                    | "degree"
            ) && s != "read_failed"
                && (s == "unrestricted" || f.text.chars().count() >= 2)
            {
                qualification = true;
            }
            evidence.push(self.evidence(f, "job"));
        }
        for f in self.common.facts.iter().chain(local.facts.iter()) {
            if f.at.attachment != 0 {
                evidence.push(self.evidence(f, "common"));
            }
            if !matches!(f.key, "company" | "employer") && state(f) != "read_failed" {
                qualification = true;
            }
            if state(f) == "read_failed" {
                issue(&mut why, "公共条件缺失或指向未展开附件");
            }
        }
        let jd = render(entry);
        disclosures(entry, self.common, local, &mut fields, &mut why);
        for key in [
            "duties",
            "requirements",
            "major",
            "education",
            "degree",
            "experience",
            "graduation",
            "language",
            "skills",
            "certificate",
            "deadline",
        ] {
            if fields.get(key).is_none() {
                fields[key] = json!(if self.issues.is_empty() {
                    "not_stated"
                } else {
                    "read_failed"
                });
            }
        }
        if !duties {
            issue(&mut why, "缺少可定位的岗位职责");
        }
        if !qualification {
            issue(&mut why, "缺少可定位的资格原文");
        }
        let complete = why.is_empty();
        let uncertain_scope = entry.issues.iter().any(|why| {
            matches!(
                *why,
                "存在未分配文字，请核对段落边界"
                    | "未识别栏目，需核对原文适用范围"
                    | "无标识的岗位标题，请核对分段"
                    | "重复岗位栏目，需核对段落边界"
            )
        });
        if uncertain_scope {
            fields["scope"] = json!("conflict");
        }
        json!({"title":title,"conflict":uncertain_scope,"code":entry.get("code"),"company":company,"city":entry.get("city"),
          "source":self.docs[0].url,"version":self.docs[0].version,"captured_at":self.captured,"jd":jd,
          "common_requirements":common_text,"complete":complete,"status":if complete{"complete"}else{"review"},
          "reasons":why,"fields":fields,"evidence":evidence})
    }
}

fn unresolved(why: &str, failed: bool) -> Value {
    let s = if failed { "read_failed" } else { "conflict" };
    json!({"status":if failed{"failed"}else{"review"},"complete":false,"reasons":[why],"jd":"",
        "common_requirements":"","evidence":[],"fields":{"title":s,"major":s,"requirements":s}})
}

// Editing the preview must not drop a condition that the downstream evaluator
// would otherwise only see in the original. Ignore layout and terminal punctuation.
fn check_edit(row: &mut Value, draft: &str) {
    fn compact(s: &str) -> String {
        s.chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '。' | '；' | ';' | '：' | ':'))
            .collect()
    }
    let edited = compact(draft);
    let mut changed = vec![];
    for fact in row["evidence"].as_array().into_iter().flatten() {
        if fact["scope"] != "job" {
            continue;
        }
        let key = field(fact, "field");
        if !matches!(
            key,
            "duties"
                | "requirements"
                | "education"
                | "degree"
                | "major"
                | "language"
                | "graduation"
                | "experience"
                | "skills"
                | "certificate"
        ) {
            continue;
        }
        let original = compact(field(fact, "text"));
        if !edited.contains(&original) {
            changed.push(key.to_owned());
        }
    }
    if !changed.is_empty() {
        for key in changed {
            row["fields"][key] = json!("conflict");
        }
        row["complete"] = json!(false);
        row["status"] = json!("review");
        if let Some(reasons) = row["reasons"].as_array_mut() {
            reasons.push(json!("编辑稿未完整保留职责或资格原文，需对照原件核实"));
        }
    }
}

// report is the trusted result of handle, never a caller-provided object.
pub(crate) fn for_job_in(item: &Value, report: &Value) -> Value {
    let Some(rows) = report["rows"].as_array() else {
        return unresolved("公告原文读取失败", true);
    };
    let same = |a: &str, b: &str| {
        a.split_whitespace()
            .flat_map(str::chars)
            .eq(b.split_whitespace().flat_map(str::chars))
    };
    let title = field(item, "title");
    let company = field(item, "company");
    let code = field(item, "code");
    let city = field(item, "city");
    if title.is_empty() || company.is_empty() || field(item, "source") != field(report, "source") {
        return unresolved("所选岗位与来源不一致", false);
    }
    let mut matched = rows.iter().filter(|r| {
        same(field(r, "title"), parse::title(title))
            && same(field(r, "company"), company)
            && (code.is_empty() || field(r, "code") == code)
            && (city.is_empty() || field(r, "city").is_empty() || same(field(r, "city"), city))
    });
    let Some(selected) = matched.next() else {
        return unresolved(
            "未找到对应的公告岗位行",
            matches!(field(report, "status"), "failed" | "unsupported"),
        );
    };
    if matched.next().is_some() {
        return unresolved("存在同名岗位，请核对岗位编号或具体单位", false);
    }
    let mut row = selected.clone();
    row["title"] = json!(title);
    if let Some(common) = report["common_evidence"].as_array() {
        if let Some(e) = row["evidence"].as_array_mut() {
            e.extend(common.iter().cloned());
        }
    }
    if let Some(draft) = item["jd"].as_str() {
        check_edit(&mut row, draft);
    }
    if item["incomplete"] == true || item["summary_only"] == true || item["conflict"] == true {
        row["complete"] = json!(false);
        row["status"] = json!("review");
        if let Some(r) = row["reasons"].as_array_mut() {
            r.push(json!("原始记录标记不完整或冲突"));
        }
    }
    row
}

pub(crate) fn for_job(item: &Value) -> Value {
    let single = item.get("notice_text").is_none() && item.get("attachments").is_none();
    let text = if single {
        &item["jd"]
    } else {
        &item["notice_text"]
    };
    let mut spec = json!({"url":item["source"],"company":item["company"],
        "text":text.as_str().unwrap_or_default()});
    for key in ["captured_at", "attachments", "attachment_required"] {
        if let Some(v) = item.get(key) {
            spec[key] = v.clone();
        }
    }
    match inspect(&spec, if single { field(item, "title") } else { "" }) {
        Ok(report) => for_job_in(item, &report),
        Err(_) => unresolved("无法核对原始公告或附件", true),
    }
}
