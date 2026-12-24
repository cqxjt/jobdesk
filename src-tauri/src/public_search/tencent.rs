//! Tencent's two public job boards use separate response schemas. Only the
//! fixed public listing and detail endpoints below may receive requests.
use super::{Page, Requester};
use crate::{domain::Res, feeds};
use serde_json::{json, Value};
use std::collections::HashSet;

const PAGE_SIZE: u64 = 10;
const CAMPUS: &str = "https://join.qq.com/";
const SOCIAL: &str = "https://careers.tencent.com/";

#[derive(Clone, Copy)]
enum Portal {
    Campus,
    Social,
}

fn field<'a>(item: &'a Value, key: &str) -> &'a str {
    item[key].as_str().unwrap_or_default().trim()
}

fn first_text(item: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|key| feeds::plain(field(item, key)))
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

impl Portal {
    fn response(self, body: &Value) -> Res<&Value> {
        match self {
            Self::Campus if body["status"] == 0 => Ok(&body["data"]),
            Self::Social if body["Code"] == 200 => Ok(&body["Data"]),
            _ => Err("腾讯招聘接口受阻或响应异常，已停止请求该入口".into()),
        }
    }

    fn list(self, body: &Value) -> Res<(u64, &[Value])> {
        let data = self.response(body)?;
        let (count, posts) = match self {
            Self::Campus => ("count", "positionList"),
            Self::Social => ("Count", "Posts"),
        };
        let total = data[count].as_u64().ok_or("腾讯职位列表未返回总数")?;
        let rows = data[posts].as_array().ok_or("腾讯职位列表字段缺失")?;
        Ok((total, rows))
    }

    fn id(self, row: &Value) -> Res<&str> {
        let id = field(
            row,
            match self {
                Self::Campus => "postId",
                Self::Social => "PostId",
            },
        );
        // Some campus projects have a negative postId.
        let digits = id.strip_prefix('-').unwrap_or(id);
        if digits.is_empty() || digits.len() > 24 || !digits.bytes().all(|d| d.is_ascii_digit()) {
            return Err("腾讯职位编号异常，已停止本页".into());
        }
        Ok(id)
    }

    fn native(self, row: &Value) -> Res<bool> {
        match self {
            Self::Campus if row["positionSource"] == "oa" => Ok(true),
            Self::Campus if row["positionSource"] == "workday" => Ok(false),
            Self::Social if row["SourceID"] == 1 => Ok(true),
            Self::Social if row["SourceID"] == 4 => Ok(false),
            _ => Err("腾讯职位来源类型有变，需核对入口".into()),
        }
    }

    fn details<'a>(self, body: &'a Value, id: &str) -> Res<Option<&'a Value>> {
        let detail = self.response(body)?;
        if detail.is_null() || detail.as_object().is_some_and(|d| d.is_empty()) {
            return Ok(None);
        }
        if self.id(detail)? != id {
            return Err("腾讯职位详情编号与清单不符，未采用本页".into());
        }
        Ok(Some(detail))
    }

    fn job(self, row: &Value, detail: Option<&Value>) -> Res<(Value, bool)> {
        let id = self.id(row)?;
        let native = self.native(row)?;
        let source = if native {
            match self {
                Self::Campus => format!("{CAMPUS}post_detail.html?postid={id}"),
                Self::Social => format!("{SOCIAL}jobdesc.html?postId={id}"),
            }
        } else {
            // Workday listings may be cross-posted. Preserve their canonical
            // public URL as evidence, but never request this third-party site.
            let key = match self {
                Self::Campus => "positionUrl",
                Self::Social => "PostURL",
            };
            let link = feeds::check_web_link(field(row, key))?;
            if link.host_str() != Some("tencent.wd1.myworkdayjobs.com")
                || !link.path().starts_with("/Tencent_Careers/job/")
                || link.query().is_some()
                || link.fragment().is_some()
            {
                return Err("腾讯外部职位链接无法核验".into());
            }
            link.to_string()
        };
        let d = detail.unwrap_or(&Value::Null);
        let (title, city, batch, desc, requirement) = match self {
            Self::Campus => (
                field(row, "positionTitle"),
                field(row, "workCities"),
                field(row, "projectName"),
                first_text(d, &["desc", "topicDetail"]),
                first_text(d, &["request", "topicRequirement"]),
            ),
            Self::Social => (
                field(row, "RecruitPostName"),
                field(row, "LocationName"),
                "社会招聘",
                first_text(d, &["Responsibility"]),
                first_text(d, &["Requirement"]),
            ),
        };
        if title.is_empty() {
            return Err("腾讯清单缺少职位名称".into());
        }
        let missing = detail.is_none() || desc.is_empty() || requirement.is_empty();
        let desc = if desc.is_empty() {
            first_text(row, &["Responsibility", "desc", "topicDetail"])
        } else {
            desc
        };
        let mut jd = vec![];
        let years = field(row, "RequireWorkYearsName");
        let detail_years = field(d, "RequireWorkYearsName");
        if !years.is_empty() {
            jd.push(format!("官网工作年限：{years}"));
        }
        if !detail_years.is_empty() && detail_years != years {
            jd.push(format!("详情页工作年限：{detail_years}"));
        }
        if !desc.is_empty() {
            jd.push(format!("岗位职责：\n{desc}"));
        }
        if !requirement.is_empty() {
            jd.push(format!("任职要求：\n{requirement}"));
        }
        let mut notes = format!("腾讯官网职位 ID {id}");
        if !native {
            notes.push_str("，Workday 外部职位，仅保留腾讯列表");
        }
        if missing {
            notes.push_str("，详情不完整，职责和资格待核");
            if jd.is_empty() {
                jd.push(format!("官网仅列出职位「{title}」，职责及任职要求待核"));
            }
        }
        let source_date =
            chrono::NaiveDate::parse_from_str(field(row, "LastUpdateTime"), "%Y年%m月%d日")
                .map(|date| date.to_string())
                .unwrap_or_default();
        Ok((
            json!({"company":"腾讯","title":title,"source":source,"city":city,"external_id":id,
            "batch":batch,"source_date":source_date,"jd":jd.join("\n"),"notes":notes,"pay":""}),
            missing,
        ))
    }
}

fn validate_page(portal: Portal, page: u32, total: u64, rows: &[Value]) -> Res<u64> {
    let offset = u64::from(page.checked_sub(1).ok_or("腾讯页码从 1 开始")?) * PAGE_SIZE;
    if (offset >= total && offset > 0)
        || rows.len() as u64 != total.saturating_sub(offset).min(PAGE_SIZE)
    {
        return Err("腾讯职位总数与本页条数不符，未推进页码".into());
    }
    let mut seen = HashSet::new();
    for row in rows {
        if !seen.insert(portal.id(row)?) {
            return Err("腾讯本页出现重复职位编号，需核对清单".into());
        }
        portal.native(row)?;
    }
    Ok(offset)
}

pub(super) async fn fetch(client: &mut Requester<'_>, url: &str, page: u32) -> Res<Page> {
    by_keyword(client, url, page, "").await
}
pub(super) async fn by_keyword(
    client: &mut Requester<'_>,
    url: &str,
    page: u32,
    keyword: &str,
) -> Res<Page> {
    if page == 0 {
        return Err("腾讯页码从 1 开始".into());
    }
    let stamp = chrono::Utc::now().timestamp_millis();
    let (portal, scope, referer, body) = match url {
        CAMPUS => {
            let referer = "https://join.qq.com/post.html";
            let body = client
                .post_json(
                    &format!("{CAMPUS}api/v1/position/searchPosition?timestamp={stamp}"),
                    referer,
                    json!({"projectIdList":[],"projectMappingIdList":[],"keyword":keyword,
                "bgList":[],"workCountryType":0,"workCityList":[],"recruitCityList":[],
                "positionFidList":[],"pageIndex":page,"pageSize":PAGE_SIZE}),
                )
                .await?;
            (Portal::Campus, "腾讯校招公开清单（含实习）", referer, body)
        }
        SOCIAL => {
            let referer = "https://careers.tencent.com/search.html";
            let encoded: String =
                url::form_urlencoded::byte_serialize(keyword.as_bytes()).collect();
            let endpoint = format!(
                "{SOCIAL}tencentcareer/api/post/Query?timestamp={stamp}\
                 &countryId=&cityId=&bgIds=&productId=&categoryId=&parentCategoryId=\
                 &attrId=&recruitYear=&keyword={encoded}&pageIndex={page}&pageSize={PAGE_SIZE}\
                 &language=zh-cn&area=cn"
            );
            let body = client.get_json(&endpoint, referer).await?;
            (Portal::Social, "腾讯社招公开清单", referer, body)
        }
        _ => return Err("无法识别腾讯招聘入口".into()),
    };
    let (total, rows) = portal.list(&body)?;
    let offset = validate_page(portal, page, total, rows)?;
    let mut jobs = Vec::with_capacity(rows.len());
    let mut missing = 0;
    for row in rows {
        let response;
        let detail = if portal.native(row)? {
            let id = portal.id(row)?;
            let endpoint = match portal {
                Portal::Campus => format!(
                    "{CAMPUS}api/v1/jobDetails/getJobDetailsByPostId?timestamp={stamp}&postId={id}"
                ),
                Portal::Social => format!(
                    "{SOCIAL}tencentcareer/api/post/ByPostId?timestamp={stamp}&postId={id}&language=zh-cn"
                ),
            };
            response = client.get_json(&endpoint, referer).await?;
            portal.details(&response, id)?
        } else {
            None
        };
        let (job, incomplete) = portal.job(row, detail)?;
        missing += usize::from(incomplete);
        jobs.push(job);
    }
    Ok(Page {
        jobs,
        total,
        offset,
        scope: scope.to_owned(),
        missing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_page_coverage_before_contacting_details() {
        let p = Portal::Campus;
        let row = json!({"positionSource":"oa","postId":"93"});
        let rows = std::slice::from_ref(&row);
        assert_eq!(validate_page(p, 2, 11, rows).unwrap(), 10);
        assert_eq!(validate_page(p, 1, 0, &[]).unwrap(), 0);
        assert!(validate_page(p, 0, 0, &[]).is_err());
        assert!(validate_page(p, 1, 11, rows).is_err());
        assert!(validate_page(p, 2, 10, &[]).is_err());
        assert!(validate_page(p, 1, 2, &[row.clone(), row]).is_err());
    }

    #[test]
    fn no_guessing_empty_or_rejected_lists() {
        let empty = json!({"Code":200,"Data":{"Count":0,"Posts":[] }});
        assert_eq!(Portal::Social.list(&empty).unwrap().0, 0);
        for invalid in [
            json!({"Code":429,"Data":{"Count":0,"Posts":[]}}),
            json!({"Code":200,"Data":{"Posts":[]}}),
            json!({"Code":200,"Data":{"Count":1,"Posts":null}}),
        ] {
            assert!(Portal::Social.list(&invalid).is_err());
        }
        let data = json!({"status":0,"data":{"count":18,"positionList":[{"postId":"12"}]}});
        let (total, posts) = Portal::Campus.list(&data).unwrap();
        assert_eq!(total, 18);
        assert_eq!(posts.len(), 1);
        assert!(Portal::Campus
            .details(&json!({"status":403}), "12")
            .is_err());
    }

    #[test]
    fn campus_preserves_project_requirements_and_rejects_unrelated_details() {
        let row = json!({"postId":"-9","positionSource":"oa","positionTitle":"产品协调",
            "workCities":"杭州 深圳","projectName":"专项校招"});
        let detail = json!({"status":0,"data":{"postId":"-9","topicDetail":"<p>梳理流程</p>",
            "topicRequirement":"本科，项目可替代实习\n计算机专业优先"}});
        let p = Portal::Campus;
        let details = p.details(&detail, "-9").unwrap();
        let (job, missing) = p.job(&row, details).unwrap();
        assert!(!missing);
        assert_eq!(
            job["source"],
            "https://join.qq.com/post_detail.html?postid=-9"
        );
        assert_eq!(job["batch"], "专项校招");
        assert!(job["jd"].as_str().unwrap().contains("梳理流程"));
        assert!(job["jd"].as_str().unwrap().ends_with("计算机专业优先"));
        assert!(p.details(&detail, "18").is_err());
        assert!(p.id(&json!({"postId":"9&other=1"})).is_err());
    }

    #[test]
    fn social_preserves_independent_experience_and_text_fields() {
        let row = json!({"PostId":"21","RecruitPostName":"服务培训","SourceID":1,
            "LocationName":"南京","LastUpdateTime":"2026年3月4日",
            "Responsibility":"列表文字","RequireWorkYearsName":"不限"});
        let detail = json!({"Code":200,"Data":{"PostId":"21","RequireWorkYearsName":"两年",
            "Responsibility":"编写培训资料","Requirement":"至少一年相关经验"}});
        let p = Portal::Social;
        let (job, missing) = p.job(&row, p.details(&detail, "21").unwrap()).unwrap();
        assert!(!missing);
        assert_eq!(
            job["source"],
            "https://careers.tencent.com/jobdesc.html?postId=21"
        );
        assert_eq!(job["source_date"], "2026-03-04");
        let jd = job["jd"].as_str().unwrap();
        for keyword in ["不限", "两年", "编写培训资料", "至少一年相关经验"] {
            assert!(jd.contains(keyword));
        }
        let absent = json!({"Code":200,"Data":null});
        let (fallback, missing) = p.job(&row, p.details(&absent, "21").unwrap()).unwrap();
        assert!(missing);
        assert!(fallback["jd"].as_str().unwrap().contains("列表文字"));
        assert!(fallback["notes"].as_str().unwrap().contains("待核"));
    }

    #[test]
    fn workday_keeps_only_public_reference_and_never_requests_foreign_details() {
        let mut row = json!({"postId":"33","positionSource":"workday","positionTitle":"培训岗",
            "positionUrl":"https://tencent.wd1.myworkdayjobs.com/Tencent_Careers/job/demo",
            "projectName":"专项校招","workCities":"New York"});
        let p = Portal::Campus;
        assert!(!p.native(&row).unwrap());
        let (job, missing) = p.job(&row, None).unwrap();
        assert!(missing);
        assert_eq!(job["source"], row["positionUrl"]);
        assert_eq!(job["city"], "New York");
        row["positionUrl"] = json!("https://untrusted.invalid/job/demo");
        assert!(p.job(&row, None).is_err());
    }
}
