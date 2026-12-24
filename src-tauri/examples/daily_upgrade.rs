//! Local, one-time 0.6.1 migration. No network or application submission operations.
use jobdesk::{
    domain::*,
    service::{handle, migrate_daily, Host},
};
use serde_json::{json, Value};
use std::path::PathBuf;
fn main() -> Res<()> {
    if let Some(result) = jobdesk::run_local_worker() {
        return result;
    }
    let mut args = std::env::args_os().skip(1);
    let dir = PathBuf::from(args.next().ok_or("请指定原工作台目录")?);
    if !dir.join("desk.sqlite3").is_file() {
        return Err("请核对原资料目录".into());
    }
    let host = Host::open(&dir)?;
    let old = handle(&host, json!({"op":"state"}))?;
    if old["locked"] == true {
        return Err("工作台已锁定".into());
    }
    if args.next().is_some_and(|x| x == "--migrate") {
        let input: Value =
            serde_json::from_reader(std::io::stdin().lock()).map_err(|_| "原数据格式错误")?;
        println!("{}", migrate_daily(&host, input)?);
    }
    let data = handle(&host, json!({"op":"daily_view"}))?;
    let rows = data["rows"].as_array().ok_or("无每日结果")?;
    let mut preview = vec![];
    for row in rows.iter().filter(|x| x["draft"] == true) {
        let reply = handle(
            &host,
            json!({"op":"daily_word","stamp":data["stamp"],"id":row["id"]}),
        )?;
        let text = reply["text"].as_str().unwrap_or_default();
        if text.chars().count() < 100 {
            return Err("草稿无法预览".into());
        }
        preview.push(row["title"].clone());
    }
    let current = handle(&host, json!({"op":"state"}))?;
    if old["jobs"] != current["jobs"] || old["files"] != current["files"] {
        return Err("正式数据有变化".into());
    }
    let jobs = current["jobs"].as_array().ok_or("状态异常")?;
    let known = rows
        .iter()
        .filter(|x| x["draft"] == true && x["known"].is_string())
        .count();
    println!(
        "{}",
        json!({"jobs":jobs.len(),"files":current["files"].as_array().map(Vec::len),"confirmed":jobs.iter().filter(|j|j["confirmed"].as_str().is_some_and(|x|!x.is_empty())).count(),"total":data["count"],"visible":rows.len(),"sites":data["sites"].as_array().map(Vec::len),"primary":rows.iter().filter(|x|matches!(x["rank"]["grade"].as_str(),Some("优先看"|"待核"))).count(),"drafts":preview,"linked":known,"end":data["end"],"scheduled":data["scheduled"],"paused":data["paused"],"progress":data["progress"]})
    );
    Ok(())
}
