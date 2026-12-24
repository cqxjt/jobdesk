// Local test-only adapter. Uses an ephemeral store, never points to an existing database.
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use jobdesk::{
    documents,
    domain::*,
    service::{handle, Host},
    vault::Vault,
};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
fn main() -> Res<()> {
    if let Some(result) = jobdesk::run_local_worker() {
        return result;
    }
    let td = tempfile::tempdir().map_err(|_| "test folder")?;
    let mut lines = std::io::stdin().lock().lines();
    let key = lines
        .next()
        .ok_or("fixture")?
        .map_err(|_| "fixture bytes")?;
    let pdf = B64.decode(key).map_err(|_| "pdf")?;
    let mut vault = Vault::open(td.path())?;
    vault.change(|s,b|{
  s.rules.cities="厦门、南京".into();
  s.rules.major="测试管理".into();
  s.rules.directions="AI 应用、海外、汽车".into();
  s.owner=Owner{header:"测试同学\nperson@example.org".into(),education:"示例大学  测试管理  本科".into(),projects:"个人项目    核对工单记录，整理实际需求和用户反馈。".into(),skills:"数据表整理".into(),..Default::default()};
  let sample=[
   ("澜川智能","AI 产品运营","厦门","AI 应用"),
   ("天际汽车","产品顾问","南京","汽车"),
   ("星帆装备","项目支持","新加坡","海外"),
   ("旭日出行","交付顾问","重庆","汽车"),
   ("蓝景科技","AI 应用助理","南京","AI 应用"),
   ("思远智能","生态产品（运营方向）","深圳","AI 应用"),
   ("示例保险公司","客户经理","合肥","其他"),
   ("图景装备","海外技术员","新加坡","海外"),
  ];
  for (n,(company,title,city,direction)) in sample.into_iter().enumerate(){
   let id=s.add_job(Job{company:company.into(),title:title.into(),city:city.into(),direction:direction.into(),
    source:format!("https://example.org/jobs/{n}"),source_kind:"企业岗位".into(),jd:"本科，专业不限，接受应届毕业生。跟进用户反馈，参与产品测试，优化业务场景。".into(),
    notes:"先向招聘方核实工作地点与培训安排。".into(),salary:if n%3==0{0}else{6300+n as u32*100},batch:"应届全职".into(),..Default::default()})?;
   if n==4||n==0{
    let f=s.stage_file(b,"示例简历.pdf",pdf.clone(),"测试原件",&id,"")?;s.bind(&id,&f)?;
   }else if n<6{
    let body=documents::draft_text(&s.owner,s.job(&id)?);
    documents::save_draft(s,b,&id,&body,"测试新稿")?;
   }
   if n<4{
    s.confirm(&id,"样例官网",&format!("模拟已投凭证 {n}"),&format!("2025-01-0{} 12:30",n+1))?;
    if n==1{s.apply(json!({"op":"stage","id":id,"stage":"面试中","due":"","note":"示例面试通知"}))?;}
    if n==2{s.apply(json!({"op":"stage","id":id,"stage":"筛选中","due":"","note":"已收到材料"}))?;}
   }
   if n==0||n==1{s.add_message(Entry{title:if n==0{"核对在线测评时间"}else{"确认面试安排"}.into(),job:id,via:"测试记录".into(),kind:"reminder".into(),body:"仅供内部检查的测试数据。".into(),..Default::default()})?;}
  }
  Ok(())
 })?;
    drop(vault);
    let host = std::sync::Arc::new(Host::open(td.path())?);
    if let Some(root) = std::env::var_os("JOBDESK_QA_MCP_DIR") {
        // The test client sees only its own temporary discovery directory.
        jobdesk::mcp_transport::start(host.clone()).map_err(|_| "test pipe")?;
        let local = std::path::PathBuf::from(root).join("local.jobdesk.workbench");
        std::fs::create_dir(&local).map_err(|_| "new test folder required")?;
        std::fs::copy(td.path().join("mcp-local.bin"), local.join("mcp-local.bin"))
            .map_err(|_| "test discovery")?;
    }
    if std::env::var_os("JOBDESK_QA_DAILY").is_some() {
        let stamp = now();
        let fake = |title: &str| {
            json!({
                "title":title,"name":"腾讯校招","city":"上海","pay":"6000-8000",
                "jd":"负责产品体验、用户反馈收集与互联网产品迭代，参与产品运营。岗位要求：专业不限，不限届，接受应届毕业生。".repeat(3),
                "first":stamp,"last":stamp,"source_date":stamp
            })
        };
        jobdesk::service::migrate_daily(
            &host,
            json!({
                "pool":{"stamp":stamp,"end":stamp,"items":{
                    "https://join.qq.com/post_detail.html?postid=-999991":fake("测试产品运营"),
                    "https://join.qq.com/post_detail.html?postid=-999992":fake("测试售前工程师")
                }},
                "originals":{},"blocked":""
            }),
        )?;
    }
    println!("READY");
    let _ = std::io::stdout().flush();
    for line in lines {
        let v: Value =
            serde_json::from_str(&line.map_err(|_| "bad request")?).map_err(|_| "json")?;
        let op = v["op"].as_str().unwrap_or_default();
        let blocked_model = if matches!(op, "ask" | "test_model") {
            let view = host.snapshot()?;
            let chosen = match v.get("profile") {
                Some(id) => view["providers"]
                    .as_array()
                    .and_then(|list| list.iter().find(|p| &p["id"] == id)),
                None => Some(&view["provider"]),
            };
            chosen.is_none_or(|p| {
                p["kind"] != "compatible"
                    || !p["base"]
                        .as_str()
                        .unwrap_or_default()
                        .starts_with("http://127.0.0.1:")
            })
        } else {
            false
        };
        let output = if matches!(
            op,
            "daily_run"
                | "daily_open"
                | "daily_export"
                | "search_start"
                | "search_arm"
                | "worker_codex"
                | "worker_dsh"
                | "leads_folder"
                | "dispatch"
                | "source"
                | "timeline"
                | "backup"
                | "restore"
                | "test_backup"
                | "export"
                | "import"
                | "import_eml"
                | "research_open"
                | "sync_mail"
                | "tray"
        ) || (op == "run" && v["online"] == true)
            || (op == "provider"
                && (v["provider"]["kind"] != "compatible"
                    || !v["provider"]["base"]
                        .as_str()
                        .unwrap_or("")
                        .starts_with("http://127.0.0.1:")))
            || blocked_model
        {
            Err("test: blocked external action".into())
        } else {
            handle(&host, v)
        };
        let reply = match output {
            Ok(r) => json!({"ok":r}),
            Err(e) => json!({"error":e}),
        };
        println!("{reply}");
        let _ = std::io::stdout().flush();
    }
    Ok(())
}
