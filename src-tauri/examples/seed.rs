use jobdesk::{
    documents,
    domain::*,
    feeds,
    vault::{Blobs, Vault, FILE_LIMIT},
};
use serde::Deserialize;
use std::{collections::HashMap, io::Read, path::PathBuf};
#[derive(Deserialize)]
struct Manifest {
    rules: Rules,
    owner: Owner,
    roles: Vec<Role>,
    files: Vec<File>,
    expected: usize,
}
#[derive(Deserialize)]
struct File {
    key: String,
    path: PathBuf,
    label: String,
}
#[derive(Deserialize)]
struct Role {
    job: Job,
    doc: String,
    archived: bool,
    receipt: Option<Receipt>,
    message: Option<Entry>,
}
#[derive(Deserialize)]
struct Receipt {
    at: String,
    proof: String,
    via: String,
}
fn populate(s: &mut Workspace, b: &mut Blobs, data: Manifest) -> Res<()> {
    if s.revision != 0 || !s.jobs.is_empty() || !s.files.is_empty() || !s.imported.is_empty() {
        return Err("只允许在首次建库时导入".into());
    }
    s.rules = data.rules;
    s.owner = data.owner;
    s.mode = "review".into();
    s.managed.minimum = s.rules.floor;
    s.imported = now();
    let mut ids = HashMap::new();
    for f in data.files {
        if !f.path.is_absolute()
            || !f.path.is_file()
            || f.path.metadata().map_err(|_| "缺少简历")?.len() > FILE_LIMIT as u64
        {
            return Err("简历不可读取".into());
        }
        let bytes = std::fs::read(&f.path).map_err(|_| "文件不可读")?;
        let name = f
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("文件名不可用")?;
        if name.to_lowercase().ends_with(".docx") {
            documents::docx_text(&bytes)?;
        }
        let id = s.stage_file(b, name, bytes, &f.label, "", "")?;
        if ids.insert(f.key, id).is_some() {
            return Err("重复的文件标识".into());
        }
    }
    for (n, r) in data.roles.into_iter().enumerate() {
        let id = s
            .add_job(r.job)
            .map_err(|e| format!("第 {} 个岗位，{e}", n + 1))?;
        if !r.doc.is_empty() {
            let f = ids.get(&r.doc).ok_or("缺少指定的历史简历")?;
            s.bind(&id, f)?;
            for suffix in [".docx", ".pdf"] {
                let key = r
                    .doc
                    .trim_end_matches(".pdf")
                    .trim_end_matches(".docx")
                    .to_owned()
                    + suffix;
                if let Some(related) = ids.get(&key) {
                    if let Some(d) = s
                        .files
                        .iter_mut()
                        .find(|d| &d.id == related && d.job_id.is_empty())
                    {
                        d.job_id = id.clone()
                    }
                }
            }
        }
        if let Some(a) = r.receipt {
            if r.doc.is_empty() {
                return Err("缺少投递材料".into());
            }
            let short = a.at.len() == 10;
            let time = if short { a.at + " 00:00" } else { a.at };
            s.confirm(&id, &a.via, &a.proof, &time)?;
            s.job_mut(&id)?.date_only = short;
        }
        if let Some(m) = r.message {
            s.add_message(Entry {
                job: id.clone(),
                ..m
            })?;
        }
        s.job_mut(&id)?.archived = r.archived;
    }
    if s.confirmed() != data.expected {
        return Err("回执总数与导入清单不一致".into());
    }
    let files = s.files.len();
    let jobs = s.jobs.len();
    s.event(
        "",
        "首次导入",
        &format!("历史岗位 {jobs} 个，去重后原始材料 {files} 份。保留各自来源，未重新访问企业。"),
        "",
    );
    let run = feeds::finish_round(
        s,
        b,
        Run {
            id: uid(),
            at: now(),
            ..Default::default()
        },
        vec![],
        true,
    )?;
    s.validate()?;
    println!(
        "mode={} source_docs={} jobs={} receipts={} drafts={} total_docs={} review_queue={}",
        s.mode,
        files,
        jobs,
        s.confirmed(),
        run.drafts,
        s.files.len(),
        run.ready
    );
    for j in &s.jobs {
        println!(
            "{}  {}  {}  {}",
            j.company,
            j.title,
            j.check.level,
            j.check.hard.join("、")
        )
    }
    Ok(())
}
fn main() -> Res<()> {
    if let Some(result) = jobdesk::run_local_worker() {
        return result;
    }
    let arg = std::env::args_os()
        .nth(1)
        .ok_or("Supply --check or new directory")?;
    let mut input = zeroize::Zeroizing::new(String::new());
    std::io::stdin()
        .take(10_000_000)
        .read_to_string(&mut input)
        .map_err(|_| "无清单输入")?;
    let data: Manifest = serde_json::from_str(input.trim().trim_start_matches('\u{feff}'))
        .map_err(|e| format!("输入无效，位于 {} / {}", e.line(), e.column()))?;
    if arg == "--check" {
        return populate(&mut Workspace::default(), &mut vec![], data);
    }
    let dir = PathBuf::from(arg);
    if !dir.is_absolute() || dir.join("desk.sqlite3").exists() {
        return Err("目标已有资料，未覆盖".into());
    }
    let mut vault = Vault::open(&dir)?;
    vault.change(|s, b| populate(s, b, data))?;
    println!("verified_encrypted_attachments={}", vault.verify_files()?);
    Ok(())
}
