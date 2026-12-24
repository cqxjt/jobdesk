//! Public tenant job boards. Endpoint and category conventions cross-checked
//! with https://github.com/mengxi111/career-agent/blob/main/crawlers/beisen.py
//! Root entries query the full advertised list, not only campus jobs.
use super::{Page, Requester};
use crate::{domain::Res, feeds};
use serde_json::{json, Value};
use std::collections::HashSet;

const PAGE_SIZE: u64 = 10;

// Only explicit dates, never visibility or opaque numeric status, attest
// to a closing date. Keep the original field alongside the local comparison
// time. Chinese boards commonly omit an offset, recorded as an assumption.
fn board_time(s: &str, end: bool) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    use chrono::{Datelike, FixedOffset, NaiveDate, NaiveDateTime, TimeZone};
    if s.is_empty() || s.len() > 64 || s.contains(['\r', '\n']) {
        return None;
    }
    let beijing = FixedOffset::east_opt(8 * 3600)?;
    let parsed = if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
        t.with_timezone(&beijing)
    } else {
        let normalized = s.replace(['年', '月', '/'], "-").replace(['日', 'T'], " ");
        let norm = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
        let plain = if let Ok(day) = NaiveDate::parse_from_str(&norm, "%Y-%m-%d") {
            if end {
                day.and_hms_opt(23, 59, 59)?
            } else {
                day.and_hms_opt(0, 0, 0)?
            }
        } else {
            ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M"]
                .iter()
                .find_map(|fmt| NaiveDateTime::parse_from_str(&norm, fmt).ok())?
        };
        beijing.from_local_datetime(&plain).single()?
    };
    (1990..=2100).contains(&parsed.year()).then_some(parsed)
}

fn validity(raw: &Value, body: &str, notes: &mut String) -> (String, Option<String>, bool) {
    use std::sync::LazyLock;
    static CLOSE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
        r"(?m)(?:(?:网申|报名|投递|申请|招聘|简历接收)截止(?:时间|日期)?|(?:^|[。；，：])\s*截止(?:时间|日期))(?:为|至)?\s*[：:]?\s*(20[0-9]{2}[-/年][0-9]{1,2}[-/月][0-9]{1,2}日?(?:[ T]*[0-9]{1,2}:[0-9]{2}(?::[0-9]{2})?(?:Z|[+-][0-9]{2}:[0-9]{2})?)?)"
    ).unwrap()
    });
    let original = raw["PostDate"].as_str().unwrap_or("").trim();
    let post = board_time(original, false);
    if post.is_some() {
        notes.push_str(&format!(" · Data[].PostDate={original}"));
    }
    let published = post.map(|t| t.date_naive().to_string()).unwrap_or_default();
    let end = raw["EndTime"].as_str().unwrap_or("").trim();
    let mut until = board_time(end, true);
    if until.is_some() {
        notes.push_str(&format!(" · Data[].EndTime={end}"));
        if chrono::DateTime::parse_from_rfc3339(end).is_err() {
            notes.push_str("（未标时区，按北京时间）");
        }
    } else if !end.is_empty()
        && !end.starts_with("0001-")
        && !end.starts_with("0000-")
        && !end.starts_with("9999-")
    {
        notes.push_str(" · Data[].EndTime 无效，待核");
    }
    let mut conflict = false;
    let mut exact = end.contains(':');
    for capture in CLOSE.captures_iter(body) {
        let value = &capture[1];
        let Some(at) = board_time(value, true) else {
            conflict = true;
            continue;
        };
        let has_time = value.contains(':');
        let message = capture.get(0).unwrap();
        if ["UTC", "GMT", "美东", "美西", "当地时间"]
            .iter()
            .any(|zone| body[message.end()..].trim_start().starts_with(*zone))
        {
            conflict = true;
            continue;
        }
        if notes.len() < 1600 && message.as_str().len() <= 192 {
            notes.push_str(&format!(" · 正文「{}」", message.as_str()));
        }
        if let Some(old) = until {
            conflict |= old.date_naive() != at.date_naive()
                || exact && has_time && old.timestamp() != at.timestamp();
        }
        if until.is_none() || !exact && has_time {
            until = Some(at);
            exact = has_time;
        }
    }
    if conflict || post.zip(until).is_some_and(|(start, end)| end < start) {
        notes.push_str(" · 截止时间冲突，待核");
        return (published, None, true);
    }
    (
        published,
        until.map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        }),
        false,
    )
}

struct Board {
    base: String,
    category: Option<u32>,
}

pub(super) fn supports(url: &str) -> bool {
    Board::from_url(url).is_ok()
}

fn label(row: &Value, key: &str) -> String {
    feeds::plain(row[key].as_str().unwrap_or_default())
}

fn route(category: u32) -> String {
    match category {
        1 => "social".into(),
        2 => "campus".into(),
        3 => "intern".into(),
        _ => category.to_string(),
    }
}

impl Board {
    fn from_url(url: &str) -> Res<Self> {
        let err = "请指定北森招聘主页或公开职位列表";
        let link = feeds::check_web_link(url)?;
        let tenant = link
            .domain()
            .and_then(|d| d.strip_suffix(".zhiye.com"))
            .ok_or(err)?;
        if tenant.is_empty()
            || tenant.starts_with('-')
            || tenant.ends_with('-')
            || !tenant
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            || link.query().is_some()
            || link.fragment().is_some()
            || url.contains("..")
            || url.contains('%')
        {
            return Err(err.into());
        }
        let path = link.path().strip_suffix('/').unwrap_or(link.path());
        let category = match path {
            "" => None,
            "/social/jobs" => Some(1),
            "/campus/jobs" => Some(2),
            "/intern/jobs" => Some(3),
            other => {
                let n = other
                    .strip_prefix('/')
                    .and_then(|s| s.strip_suffix("/jobs"))
                    .ok_or(err)?;
                let id = n.parse::<u32>().map_err(|_| err)?;
                if id == 0 || n != id.to_string() {
                    return Err(err.into());
                }
                Some(id)
            }
        };
        Ok(Self {
            base: format!("https://{tenant}.zhiye.com/"),
            category,
        })
    }

    fn parse(&self, body: &Value, offset: u64, name: &str) -> Res<Page> {
        if body["Code"] != 200
            || body["ReturnUrl"]
                .as_str()
                .is_some_and(|v| !v.trim().is_empty())
        {
            return Err("北森招聘入口受阻或要求跳转，已停止".into());
        }
        // Several boards return Total=0 even on a non-empty first page.
        let count = body["Count"].as_u64();
        let reported = body["Total"].as_u64();
        let total = match (count, reported) {
            (Some(a), Some(b)) if a > 0 && b > 0 && a != b => {
                return Err("北森清单总数有冲突".into())
            }
            _ => count.max(reported).ok_or("北森清单未返回总数")?,
        };
        let rows = body["Data"].as_array().ok_or("北森清单格式有变")?;
        if (offset > 0 && offset >= total)
            || rows.len() as u64 != total.saturating_sub(offset).min(PAGE_SIZE)
        {
            return Err("北森清单页数与总数不符，进度未更新".into());
        }
        let mut seen = HashSet::new();
        let mut jobs = Vec::with_capacity(rows.len());
        let mut missing = 0;
        for row in rows {
            let id = row["Id"]
                .as_str()
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
                .filter(|id| !id.is_nil())
                .ok_or("北森职位编号缺失或无效")?;
            if !seen.insert(id) {
                return Err("北森清单页内职位编号重复".into());
            }
            let category = row["CategoryId"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .or_else(|| row["CategoryId"].as_str()?.parse().ok())
                .filter(|v| *v != 0 && self.category.is_none_or(|n| n == *v))
                .ok_or("北森职位分类与所选入口不符")?;
            let source = format!("{}{}/detail?jobAdId={id}", self.base, route(category));
            let title = label(row, "JobAdName");
            if title.is_empty() {
                return Err("北森职位名称为空，未采用本页".into());
            }
            let mut places = Vec::new();
            if let Some(locations) = row["LocNames"].as_array() {
                for city in locations.iter().filter_map(Value::as_str).map(str::trim) {
                    if !city.is_empty() && !places.contains(&city) {
                        places.push(city);
                    }
                }
            }
            let mut jd = vec![];
            let mut incomplete = false;
            for (key, heading) in [
                ("Kind", "工作性质"),
                ("Degree", "学历"),
                ("YearsOfWorking", "工作经验"),
                ("Duty", "岗位职责"),
                ("Require", "任职要求"),
            ] {
                let text = label(row, key);
                if !text.is_empty() {
                    jd.push(format!("{heading}：{text}"));
                } else if matches!(key, "Duty" | "Require") {
                    incomplete = true;
                }
            }
            let mut notes = format!("北森公开清单 · {id}");
            if incomplete {
                missing += 1;
                notes.push_str("，职责或任职要求缺失，待核");
                if jd.is_empty() {
                    jd.push(format!("官网仅列出职位「{title}」，职责及任职要求待核"));
                }
            }
            let text = jd.join("\n");
            let (source_date, deadline, conflict) = validity(row, &text, &mut notes);
            if conflict && !incomplete {
                missing += 1;
            }
            let mut job = json!({
                "company":name,"title":title,"external_id":id.to_string(),"source":source,"city":places.join("、"),
                "source_date":source_date,"pay":label(row,"Salary"),"batch":label(row,"Category"),
                "jd":text,"notes":notes
            });
            if let Some(deadline) = deadline {
                job["deadline"] = json!(deadline);
            }
            jobs.push(job);
        }
        let scope = match self.category {
            None => "北森公开招聘清单（全部分类）".into(),
            Some(id) => format!("北森公开招聘清单（{}）", route(id)),
        };
        Ok(Page {
            jobs,
            offset,
            total,
            scope,
            missing,
        })
    }
}

pub(super) async fn fetch(
    client: &mut Requester<'_>,
    url: &str,
    page: u32,
    name: &str,
) -> Res<Page> {
    by_keyword(client, url, page, name, "").await
}

pub(super) async fn by_keyword(
    client: &mut Requester<'_>,
    url: &str,
    page: u32,
    name: &str,
    keyword: &str,
) -> Res<Page> {
    let board = Board::from_url(url)?;
    let index = page.checked_sub(1).ok_or("北森页码从 1 开始")?;
    let categories: Vec<String> = board
        .category
        .into_iter()
        .map(|id| id.to_string())
        .collect();
    let query = json!({
        "Category":categories,"PageIndex":index,"PageSize":PAGE_SIZE,
        "KeyWords":keyword,"SpecialType":0,"PortalId":"",
        "DisplayFields":["Category","Kind","LocId","PostDate","Salary","Degree","YearsOfWorking"]
    });
    let body = client
        .post_json(
            &format!("{}api/Jobad/GetJobAdPageList", board.base),
            url,
            query,
        )
        .await?;
    board.parse(&body, u64::from(index) * PAGE_SIZE, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = "https://sample-company.zhiye.com/";
    const ID: &str = "139b39ca-5bb8-49bd-88c5-adc389c44653";

    fn sample() -> Value {
        json!({"Id":ID,"JobAdName":"项目协调员","PostDate":"2026-03-08T12:00:00",
            "CategoryId":2,"Category":"校园招聘","Kind":"全职","Salary":"面议",
            "LocNames":["苏州","杭州","苏州"],"Degree":"本科","YearsOfWorking":"不限",
            "Duty":"<p>协调培训</p><p>跟进交付</p>","Require":"项目可替代实习\n计算机相关专业优先"})
    }

    #[test]
    fn accepts_public_boards_and_scopes_only() {
        for path in ["", "campus/jobs", "social/jobs/", "intern/jobs", "12/jobs"] {
            assert!(supports(&format!("{ROOT}{path}")));
        }
        for url in [
            "http://one.zhiye.com/",
            "https://zhiye.com/",
            "https://tenant.zhiye.com.evil.example/",
            "https://one.two.zhiye.com/",
            "https://x@y.zhiye.com/",
            "https://one.zhiye.com/campus/detail?jobAdId=42",
            "https://one.zhiye.com/#login",
            "https://one.zhiye.com/../",
            "https://one.zhiye.com//campus/jobs",
            "https://one.zhiye.com/%2e%2e/",
            "https://one.zhiye.com/0/jobs",
            "https://one.zhiye.com/jobs?token=a",
        ] {
            assert!(!supports(url), "{url}");
        }
    }

    #[test]
    fn count_wins_over_placeholder_zero_and_preserves_terms() {
        let board = Board::from_url(ROOT).unwrap();
        let p = board
            .parse(
                &json!({"Code":200,"Total":0,"Count":11,"Data":[sample()]}),
                10,
                "样例公司",
            )
            .unwrap();
        assert_eq!((p.offset, p.total, p.missing, p.jobs.len()), (10, 11, 0, 1));
        let j = &p.jobs[0];
        assert_eq!(j["company"], "样例公司");
        assert_eq!(j["source"], format!("{ROOT}campus/detail?jobAdId={ID}"));
        assert_eq!(j["source_date"], "2026-03-08");
        assert_eq!(j["batch"], "校园招聘");
        assert_eq!(j["city"], "苏州、杭州");
        assert_eq!(j["pay"], "面议");
        for part in [
            "本科",
            "不限",
            "协调培训",
            "跟进交付",
            "项目可替代实习\n计算机相关专业优先",
        ] {
            assert!(j["jd"].as_str().unwrap().contains(part), "{part}");
        }
    }

    #[test]
    fn valid_through_retains_location_and_rejects_conflicting_or_placeholder_dates() {
        let board = Board::from_url(ROOT).unwrap();
        let read = |value: Value, extra: &str| {
            let mut row = sample();
            row["EndTime"] = value;
            row["Require"] = json!(format!("本科，专业不限。{extra}"));
            board
                .parse(&json!({"Code":200,"Count":1,"Data":[row]}), 0, "测试")
                .unwrap()
                .jobs
                .remove(0)
        };
        for bad in [
            Value::Null,
            json!(""),
            json!("0001-01-01T00:00:00"),
            json!("9999-12-31T23:59:59"),
            json!("2026-02-31"),
            json!("invalid"),
        ] {
            assert!(read(bad, "")["deadline"].is_null());
        }
        let expected = chrono::DateTime::parse_from_rfc3339("2027-03-04T01:02:03Z")
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        for raw in [
            "2027-03-04T01:02:03Z",
            "2027-03-04T09:02:03+08:00",
            "2027-03-04T09:02:03.000",
            "2027-03-04 09:02:03",
        ] {
            let job = read(json!(raw), "报名截止日期：2027年3月4日");
            assert_eq!(job["deadline"], expected);
            let notes = job["notes"].as_str().unwrap();
            assert!(notes.contains("Data[].EndTime") && notes.contains(raw));
        }
        let other = read(
            json!("2027-03-04T01:02:03Z"),
            "申请截止时间：2027年03月04日 17:00",
        );
        assert!(other["deadline"].is_null());
        assert!(other["notes"].as_str().unwrap().contains("截止时间冲突"));
        let bare = read(json!("2027-03-04T01:02:03Z"), "截止日期：2027年03月05日。");
        assert!(bare["deadline"].is_null());
        assert!(bare["notes"].as_str().unwrap().contains("截止时间冲突"));
        let impossible = read(json!("2025-12-24"), "");
        assert!(impossible["deadline"].is_null());
        assert!(impossible["notes"]
            .as_str()
            .unwrap()
            .contains("截止时间冲突"));
        let from_body = read(Value::Null, "网申截止时间为2027年3月4日 09:02:03。");
        assert_eq!(from_body["deadline"], expected);
        assert!(read(Value::Null, "截至2027年3月4日有三年经验。")["deadline"].is_null());
    }

    #[test]
    fn incomplete_listing_keeps_source_and_other_text() {
        let board = Board::from_url(&format!("{ROOT}social/jobs")).unwrap();
        let mut row = sample();
        row["CategoryId"] = json!(1);
        row["Category"] = json!("社会招聘");
        row["Require"] = Value::Null;
        let p = board
            .parse(&json!({"Code":200,"Total":1,"Data":[row]}), 0, "测试")
            .unwrap();
        assert_eq!(p.missing, 1);
        assert_eq!(
            p.jobs[0]["source"],
            format!("{ROOT}social/detail?jobAdId={ID}")
        );
        assert!(p.jobs[0]["notes"].as_str().unwrap().contains("待核"));
        assert!(p.jobs[0]["jd"].as_str().unwrap().contains("跟进交付"));
    }

    #[test]
    fn rejects_wrong_scope_interrupted_duplicate_and_malformed_pages() {
        let board = Board::from_url(ROOT).unwrap();
        let empty = json!({"Code":200,"Count":0,"Data":[]});
        assert!(board.parse(&empty, 0, "测试").unwrap().jobs.is_empty());
        assert!(board.parse(&empty, 10, "测试").is_err());
        let mut bad = sample();
        bad["Id"] = json!("../42");
        for page in [
            json!({"Code":403,"Count":0,"Data":[]}),
            json!({"Code":200,"Count":0,"Data":null}),
            json!({"Code":200,"Data":[]}),
            json!({"Code":200,"Count":1,"Data":[bad]}),
            json!({"Code":200,"Count":11,"Data":[sample()]}),
            json!({"Code":200,"Count":2,"Data":[sample(),sample()]}),
        ] {
            assert!(board.parse(&page, 0, "测试").is_err());
        }
        let outside = Board::from_url(&format!("{ROOT}intern/jobs")).unwrap();
        assert!(outside
            .parse(&json!({"Code":200,"Count":1,"Data":[sample()]}), 0, "测试")
            .is_err());
    }
}
