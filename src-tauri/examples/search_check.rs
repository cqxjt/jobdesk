//! Run with --live to verify one public board through the real worker and a fresh vault.
//! Without --live only synthetic sources are used. No installed desktop is opened.
use jobdesk::{
    domain::Res,
    service::{handle, Host},
};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
fn fixture() {
    let request: Value = serde_json::from_reader(std::io::stdin()).unwrap();
    if request["name"] == "受阻测试" {
        std::process::exit(1)
    }
    if request["name"] == "取消测试" {
        std::thread::sleep(Duration::from_secs(40));
    }
    let page = request["page"].as_u64().unwrap();
    let job = json!({"company":"虚构企业","source":format!("https://example.org/jobs/{page}"),"title":format!("运营 {page}"),"city":"示例市","jd":"接受应届生，专业不限。"});
    println!(
        "{}",
        json!({"v":1,"data":{"authoritative":true,"next":"","discovered":[],"page":{"jobs":[job],"total":3,"offset":page-1,"scope":"测试频道","missing":0}}})
    );
}
fn state(h: &Host) -> Res<Value> {
    handle(h, json!({"op":"search_status"}))
}
fn wait(h: &Host, end: impl Fn(&Value) -> bool) -> Res<Value> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(180) {
        let s = state(h)?;
        if end(&s) {
            return Ok(s);
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    Err("等待测试任务超时".into())
}
fn main() -> Res<()> {
    if let Some(result) = jobdesk::run_local_worker() {
        return result;
    }
    let arg = std::env::args().nth(1).unwrap_or_default();
    if arg == "--search-page-v1" {
        if std::env::current_exe().unwrap().file_stem().unwrap() == "search_live_check" {
            jobdesk::public_search::stdio()
        } else {
            fixture()
        }
        return Ok(());
    }
    if arg == "--live" {
        let tmp = tempfile::tempdir().map_err(|_| "测试目录不可用")?;
        let child = tmp.path().join("search_live_check.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &child).map_err(|_| "无法准备临时程序")?;
        let status = std::process::Command::new(child)
            .arg("--public-test")
            .status()
            .map_err(|_| "独立采集器未启动")?;
        if !status.success() {
            return Err("官网验收未通过".into());
        }
        return Ok(());
    }
    let live = arg == "--public-test"
        && std::env::current_exe().unwrap().file_stem().unwrap() == "search_live_check";
    let folder = tempfile::tempdir().map_err(|_| "临时目录不可用")?;
    let h = Host::open(folder.path())?;
    let rev = h.snapshot()?["revision"].clone();
    if !live {
        let items = ["测试样本", "受阻测试", "取消测试"]
            .iter()
            .enumerate()
            .map(|(i, n)| json!({"name":n,"url":format!("https://jobdesk-offline-{i}.jobs.feishu.cn/")}))
            .collect::<Vec<_>>();
        handle(&h, json!({"op":"search_add","items":items}))?;
    }
    let target = if live { "宇树科技" } else { "测试样本" };
    let info = state(&h)?;
    let id = |name: &str| {
        info["sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == name)
            .unwrap()["id"]
            .clone()
    };
    let mut ids = vec![id(target)];
    if !live {
        ids.push(id("受阻测试"))
    }
    handle(
        &h,
        json!({"op":"search_start","mode":"full","consent":true,"ids":ids}),
    )?;
    let first = wait(&h, |s| {
        (s["total"].as_u64().unwrap() > 0
            && (live
                || s["logs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|x| x["state"] == "failed")))
            || s["running"] == false
    })?;
    if first["total"] == 0 {
        return Err(format!("未获得公开清单 {:?}", first["logs"][0]["note"]));
    }
    if first["running"] == true {
        handle(&h, json!({"op":"search_pause"}))?;
    }
    drop(h);
    let h = Host::open(folder.path())?;
    let midway = state(&h)?;
    let row = midway["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id(target))
        .unwrap();
    println!(
        "中断重开，已查 {}，下一页 {}，已授权定时 {}",
        row["checked"], row["page"], midway["armed"]
    );
    if row["state"] == "paused" {
        handle(
            &h,
            json!({"op":"search_start","mode":"resume","consent":true,"ids":[id(target)]}),
        )?;
    }
    let done = wait(&h, |s| s["running"] == false)?;
    let row = done["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id(target))
        .unwrap();
    if row["state"] != "complete" {
        return Err(format!("来源未完成 {} {}", row["state"], row["error"]));
    }
    assert_eq!(row["checked"], row["total"]);
    assert_eq!(done["total"], row["checked"]);
    assert_eq!(h.snapshot()?["revision"], rev);
    assert_eq!(h.snapshot()?["jobs"], json!([]));
    println!(
        "完成 {} 岗，回执 {} 条，原岗位库未变化",
        done["total"],
        done["logs"].as_array().unwrap().len()
    );
    if !live {
        assert_eq!(done["total"], 3);
        assert!(done["logs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["state"] == "failed"));
        handle(
            &h,
            json!({"op":"search_start","mode":"full","consent":true,"ids":[id("取消测试")]}),
        )?;
        wait(&h, |s| {
            s["sources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["state"] == "running")
        })?;
        handle(&h, json!({"op":"search_pause"}))?;
        std::thread::sleep(Duration::from_millis(350));
        assert_eq!(state(&h)?["running"], false);
        assert_eq!(state(&h)?["total"], 3);
        println!("故障隔离、手动暂停与晚到结果检查通过");
    }
    Ok(())
}
