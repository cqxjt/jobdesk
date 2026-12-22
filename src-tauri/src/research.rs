//! Public hiring leads and independently supplied evidence. Never grants approval.
use crate::{domain::*, feeds::check_web_link};
use chrono::{Local, NaiveDate};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Evidence {
    pub id: String,
    pub job: String,
    pub company: String,
    pub kind: String,
    pub topic: String,
    pub text: String,
    pub url: String,
    pub published: String,
    pub at: String,
    pub via: String,
}

// Derive excerpts on read. Imported, edited and legacy jobs all use the same
// current JD. Superseded requirements cannot survive as active evidence.
pub fn overview(s: &Workspace) -> Vec<Evidence> {
    let mut rows = s.research.clone();
    for j in &s.jobs {
        let parts =
            j.jd.split(['。', '；', ';', '\r', '\n'])
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>();
        for (topic, marks) in [
            (
                "hiring",
                &[
                    "招聘人数",
                    "岗位数量",
                    "名额",
                    "扩招",
                    "招聘规模",
                    "招录",
                    "招募",
                    "招聘计划",
                    "需求人数",
                    "计划招聘",
                    "计划招",
                    "校招人数",
                ][..],
            ),
            (
                "education",
                &[
                    "985",
                    "211",
                    "双一流",
                    "普通本科",
                    "本科",
                    "硕士",
                    "博士",
                    "大专",
                    "院校",
                    "学校",
                    "学历",
                    "专业",
                    "一本",
                    "二本",
                    "第一学历",
                ],
            ),
            (
                "experience",
                &[
                    "届",
                    "工作年限",
                    "经验",
                    "实习经历",
                    "从业",
                    "年工作",
                    "校招",
                    "校园招聘",
                ],
            ),
            (
                "pay",
                &[
                    "薪酬",
                    "月薪",
                    "底薪",
                    "基本工资",
                    "年薪",
                    "综合收入",
                    "提成",
                    "薪资",
                    "补贴",
                    "绩效",
                    "待遇",
                ],
            ),
        ] {
            static QUOTA: OnceLock<Regex> = OnceLock::new();
            let quota = QUOTA.get_or_init(|| {
                Regex::new(
                    r"(?:招聘?|招收|招用|录用|新增|需求)\s*[:：约]?\s*[0-9,.万百千余多]+\s*[人名]",
                )
                .unwrap()
            });
            let limit = if topic == "pay" && !j.pay.is_empty() {
                2
            } else {
                3
            };
            let mut facts = parts
                .iter()
                .copied()
                .filter(|t| has(t, marks) || (topic == "hiring" && quota.is_match(t)))
                .take(limit)
                .collect::<Vec<_>>();
            if topic == "pay" && !j.pay.trim().is_empty() {
                facts.insert(0, &j.pay)
            }
            if facts.is_empty() {
                continue;
            }
            let mut text = facts.join("。").chars().take(400).collect::<String>();
            if text.chars().count() == 400 {
                text.push('…')
            }
            rows.push(Evidence {
                id: format!("posting:{topic}:{}", j.id),
                job: j.id.clone(),
                company: j.company.clone(),
                kind: if j.source_ok && matches!(j.source_kind.as_str(), "企业岗位" | "公司官网")
                {
                    "official"
                } else {
                    "other"
                }
                .into(),
                topic: topic.into(),
                text,
                url: j.source.clone(),
                published: j.source_date.clone(),
                at: j.added.clone(),
                via: "岗位摘录".into(),
            });
        }
    }
    rows
}
pub fn link(s: &Workspace, id: &str) -> Res<String> {
    let url = &s
        .research
        .iter()
        .find(|x| x.id == id)
        .ok_or("未找到企业资料")?
        .url;
    Ok(check_web_link(url)?.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    kind: String,
    topic: String,
    text: String,
    url: String,
    #[serde(default)]
    published: String,
}
fn parse(value: Value, job: &Job, via: &str) -> Res<Evidence> {
    let raw: Source = serde_json::from_value(value)
        .map_err(|_| "请只填写来源类型、主题、摘要、公开网址和发布日期")?;
    if !matches!(
        raw.kind.as_str(),
        "official" | "media" | "community" | "other"
    ) || !matches!(
        raw.topic.as_str(),
        "hiring" | "education" | "experience" | "pay" | "reputation" | "other"
    ) {
        return Err("请选择有效的来源类型和调查主题".into());
    }
    let text = raw.text.trim();
    text_check(text, 600)?;
    static CONTACT: OnceLock<Regex> = OnceLock::new();
    let contact = CONTACT.get_or_init(|| {
        Regex::new(r"(?i)@|https?://|1[3-9](?:[\s-]?\d){9}|[0-9]{15,18}[0-9x]?").unwrap()
    });
    if text.chars().count() < 3
        || contact.is_match(text)
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err("请写 3 至 600 字的公开摘要，不含联系方式和链接".into());
    }
    let published = raw.published.trim();
    if !published.is_empty()
        && (published.len() != 10
            || !NaiveDate::parse_from_str(published, "%Y-%m-%d")
                .is_ok_and(|date| date <= Local::now().date_naive()))
    {
        return Err("请使用有效的发布日期 YYYY-MM-DD，未知请留空".into());
    }
    let url = check_web_link(raw.url.trim())?;
    if url.fragment().is_some_and(|v| v.contains('=')) || url.as_str().contains('@') {
        return Err("请使用不含账号或令牌的公开来源".into());
    }
    Ok(Evidence {
        id: uid(),
        job: job.id.clone(),
        company: job.company.clone(),
        kind: raw.kind,
        topic: raw.topic,
        text: text.into(),
        url: url.to_string(),
        published: published.into(),
        at: now(),
        via: via.into(),
    })
}
pub(crate) fn summary_key(text: &str) -> String {
    normalize(text)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn insert(s: &mut Workspace, entry: Evidence) -> Res<String> {
    if s.research.len() >= 5000 || s.research.iter().filter(|e| e.job == entry.job).count() >= 80 {
        return Err("调查记录已达上限，请先整理旧资料".into());
    }
    if s.research.iter().any(|e| {
        e.job == entry.job
            && e.topic == entry.topic
            && e.url == entry.url
            && e.published == entry.published
            && summary_key(&e.text) == summary_key(&entry.text)
    }) {
        return Err("该来源的相同记录已经收录".into());
    }
    let id = entry.id.clone();
    s.research.insert(0, entry);
    crate::risk::recheck(s);
    Ok(id)
}
fn add(s: &mut Workspace, req: &Value, via: &str) -> Res<Value> {
    let job = get(req, "job")?;
    let mut fields = req.as_object().ok_or("调查资料格式错误")?.clone();
    fields.remove("job");
    fields.remove("op");
    let entry = parse(Value::Object(fields), s.job(job)?, via)?;
    let id = insert(s, entry)?;
    s.event(job, "新增企业调查资料", via, "");
    Ok(json!({"id":id}))
}
pub fn handle(s: &mut Workspace, req: &Value) -> Res<Value> {
    match get(req, "op")? {
        "research_add" => add(s, req, "手动记录"),
        "research_remove" => {
            let id = get(req, "id")?;
            let index = s
                .research
                .iter()
                .position(|e| e.id == id)
                .ok_or("未找到记录，请刷新后重试")?;
            let removed = s.research.remove(index);
            crate::risk::recheck(s);
            s.event(&removed.job, "移除企业调查资料", "已保留岗位和投递记录", "");
            Ok(json!({"id":id}))
        }
        _ => Err("不支持的企业调查操作".into()),
    }
}
pub fn suggest(s: &mut Workspace, req: &Value) -> Res<Value> {
    if req.get("op").is_some_and(|key| key != "research_add") {
        return Err("仅支持添加调查线索".into());
    }
    add(s, req, "MCP 线索")
}

pub fn results(s: &mut Workspace, id: &str, answer: &str, p: &Provider) -> Res<Value> {
    if answer.trim().trim_matches('\x60').trim() == "NO_WEB_SEARCH" {
        return Err("当前模型没有可用的联网搜索，请换用能检索公开网页的模型".into());
    }
    if s.job(id)?.archived {
        return Err("岗位已经归档，不再采用这次调查".into());
    }
    let start = answer.find('[').ok_or("未返回调查列表")?;
    let end = answer
        .rfind(']')
        .filter(|x| *x > start)
        .ok_or("未返回完整的调查列表")?;
    let rows: Vec<Value> =
        serde_json::from_str(&answer[start..=end]).map_err(|_| "无法读取调查结果")?;
    let via = format!("模型线索 · {}", crate::model::display_name(p));
    let total = rows.len();
    let mut count = 0usize;
    let mut last_problem = None;
    for row in rows.into_iter().take(12) {
        if let Ok(entry) = parse(row, s.job(id)?, &via) {
            match insert(s, entry) {
                Ok(_) => count += 1,
                Err(reason) => last_problem = Some(reason),
            }
        }
    }
    if count == 0 && total > 0 {
        return Err(last_problem.unwrap_or_else(|| {
            "结果缺少可用的来源网址、日期或摘要，请检查服务商是否能联网检索".into()
        }));
    }
    let note = match total - count {
        0 if total == 0 => "未找到有依据的公开记录。".to_string(),
        0 => format!("新增 {count} 条企业资料，请展开核对原文。"),
        ignored => format!("新增 {count} 条待核实资料，跳过 {ignored} 条重复、无效或超量结果。"),
    };
    s.event(id, "企业调查完成", &note, "");
    Ok(json!({"count":count,"text":note}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> (Workspace, String) {
        let mut s = Workspace::default();
        s.owner.header = "仅本人姓名".into();
        let id = s
            .add_job(Job {
                company: "示例汽车".into(),
                title: "交付专员".into(),
                jd: "本科，双一流优先。计划招募 30 人。接受应届，经验不限。".into(),
                pay: "综合月薪 8k，含提成".into(),
                source: "https://example.org/jobs/12".into(),
                notes: "仅供本机".into(),
                ..Default::default()
            })
            .unwrap();
        (s, id)
    }
    fn suggestion(id: &str) -> Value {
        json!({"op":"research_add", "job":id, "url":"https://example.org/news/12","kind":"official","text":"公开扩招 300 人","topic":"hiring","published":"2024-06-01"})
    }
    #[test]
    fn evidence_is_scoped_and_untrusted() {
        let (mut s, id) = fixture();
        let info = overview(&s);
        for topic in ["hiring", "education", "experience", "pay"] {
            assert!(info.iter().any(|e| e.topic == topic));
        }
        assert!(info.iter().all(|e| e.kind != "official" && e.job == id));
        let e = suggest(&mut s, &suggestion(&id)).unwrap();
        assert_eq!(s.research.len(), 1);
        assert!(s.research[0].via.contains("MCP"));
        assert!(s.jobs[0].approval.is_empty() && !s.jobs[0].source_ok);
        assert!(suggest(&mut s, &suggestion(&id)).is_err());
        for (key, new) in [
            ("url", "file:///local"),
            ("url", "https://example.org?token=abcd"),
            ("kind", "verified"),
            ("topic", "approve"),
            ("op", "approve"),
            ("qualification_ok", "true"),
            ("job", "invalid"),
            ("text", "fake@example.org"),
            ("published", "2024-02-30"),
        ] {
            let mut bad = suggestion(&id);
            bad[key] = json!(new);
            assert!(suggest(&mut s, &bad).is_err());
        }
        handle(&mut s, &json!({"op":"research_remove","id":e["id"]})).unwrap();
        assert!(s.research.is_empty());
    }
    #[test]
    fn targeted_search_sends_only_role_metadata_and_stages_valid_sources() {
        let (mut s, id) = fixture();
        let mut p = s.provider.clone();
        let req = crate::model::build_for(&s, &p, &id, "research", "").unwrap();
        assert!(
            req.user.contains("示例汽车")
                && !req.user.contains("仅供本机")
                && !req.user.contains("仅本人姓名")
                && !req.user.contains("综合月薪")
        );
        p.kind = "compatible".into();
        p.model = "fixture".into();
        p.base = "http://127.0.0.1:9876".into();
        p.web_search = false;
        assert!(crate::model::build_for(&s, &p, &id, "research", "").is_err());
        let p = s.provider.clone();
        let mut e = suggestion(&id);
        e.as_object_mut().unwrap().remove("op");
        e.as_object_mut().unwrap().remove("job");
        let answer = json!([e,e,{"url":"file:///tmp"}]).to_string();
        assert!(results(&mut s, &id, "NO_WEB_SEARCH", &p).is_err());
        assert_eq!(results(&mut s, &id, &answer, &p).unwrap()["count"], 1);
        assert_eq!(s.research.len(), 1);
        assert!(s.research[0].via.contains("Codex"));
        assert!(s.proposals.is_empty() && !s.jobs[0].source_ok);
    }

    #[test]
    fn only_consented_investigation_persists_after_restart() {
        use crate::service::{handle as rpc, Host};
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::{Duration, Instant},
        };
        let folder = tempfile::tempdir().unwrap();
        let host = Host::open(folder.path()).unwrap();
        let role = fixture().0.jobs.remove(0);
        let id = rpc(&host, json!({"op":"create","job":role})).unwrap()["id"].clone();
        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://{}/v1", socket.local_addr().unwrap());
        let provider = json!({"kind":"compatible","id":"","name":"调查样例","model":"demo","base":base,"web_search":true});
        let profile = rpc(
            &host,
            json!({"op":"provider","provider":provider,"key":"test","make_default":false}),
        )
        .unwrap()["id"]
            .clone();
        let preview = rpc(
            &host,
            json!({"op":"model_preview","kind":"research","profile":profile,"id":id,"text":""}),
        )
        .unwrap();
        let mut req = json!({"op":"ask","kind":"research","profile":profile,"id":id,"sig":preview["signature"],"consent":false});
        assert!(rpc(&host, req.clone()).is_err());
        req["consent"] = json!(true);
        let task = rpc(&host, req).unwrap();
        assert_eq!(task["task"]["limit"], 180);
        let ticket = &task["task"]["id"];
        let limit = Instant::now() + Duration::from_secs(6);
        socket.set_nonblocking(true).unwrap();
        let mut conn = loop {
            if let Ok((conn, _)) = socket.accept() {
                break conn;
            }
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(10));
        };
        conn.set_nonblocking(false).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut bytes = [0; 16384];
        let mut n = 0;
        while n == 0 || bytes[n - 1] != b'}' {
            let r = conn.read(&mut bytes[n..]).unwrap();
            assert_ne!(r, 0);
            n += r;
        }
        let request = String::from_utf8_lossy(&bytes[..n]);
        assert!(
            request.contains("示例汽车")
                && !request.contains("仅供本机")
                && !request.contains("综合月薪")
        );
        let evidence = json!([{"kind":"media","topic":"hiring","text":"本轮招募 60 人","url":"https://example.org/news/12"}]);
        let body = json!({"choices":[{"message":{"content":evidence.to_string()}}]}).to_string();
        write!(conn,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        loop {
            let t = rpc(&host, json!({"op":"task_status","id":ticket})).unwrap();
            if t["state"] != "running" {
                assert_eq!(t["state"], "done", "{t}");
                assert_eq!(t["result"]["count"], 1);
                break;
            }
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(host);
        let host = Host::open(folder.path()).unwrap();
        let after = host.snapshot().unwrap();
        assert_eq!(after["research"][0]["text"], "本轮招募 60 人");
        assert_eq!(after["research"][0]["job"], id);
        assert_eq!(after["jobs"][0]["source_ok"], false);
        assert_eq!(after["jobs"][0]["approved"], false);
        assert_eq!(after["packets"], json!([]));
    }
}
