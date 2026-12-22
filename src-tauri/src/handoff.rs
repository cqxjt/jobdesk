// Public leads only. Nothing in an exchange file can authorize application actions.
use crate::{domain::*, feeds};
use serde::Deserialize;
use std::{fs, io::Read, path::Path};

const MAX_BYTES: u64 = 1_048_576;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    company: String,
    title: String,
    jd: String,
    source: String,
    #[serde(default)]
    city: String,
    #[serde(default)]
    pay: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    batch: String,
    #[serde(default)]
    source_date: String,
}
pub(crate) fn pasted(raw: &str) -> Res<Vec<Job>> {
    if raw.len() > MAX_BYTES as usize {
        return Err("粘贴内容不能超过 1 MB".into());
    }
    let input = raw.trim();
    let text = if let Some(block) = input.strip_prefix("```") {
        let (language, body) = block
            .split_once('\n')
            .ok_or("代码块不完整，请仅粘贴岗位数组")?;
        if !matches!(language.trim().to_ascii_lowercase().as_str(), "" | "json") {
            return Err("仅接受 JSON 岗位列表".into());
        }
        body.trim()
            .strip_suffix("```")
            .ok_or("代码块没有正确结束")?
            .trim()
    } else {
        input
    };
    if text == "NO_WEB_SEARCH" {
        return Err("对方未能联网检索，请换用支持检索的模型。".into());
    }
    if text == "[]" {
        return Err("返回的岗位列表为空，没有可导入的线索。".into());
    }
    let mut rows = parse(text.as_bytes())?;
    for job in &mut rows {
        job.origin = "粘贴的岗位线索 · 官方链接待核实".into();
    }
    Ok(rows)
}
fn parse(bytes: &[u8]) -> Res<Vec<Job>> {
    let inputs: Vec<Item> =
        serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))
            .map_err(|_| "需要 UTF-8 JSON 数组，仅允许岗位线索字段")?;
    if inputs.is_empty() || inputs.len() > 40 {
        return Err("一个文件需要包含 1 至 40 个岗位".into());
    }
    let mut out = vec![];
    for v in inputs {
        for value in [
            &v.company,
            &v.title,
            &v.jd,
            &v.city,
            &v.pay,
            &v.notes,
            &v.batch,
            &v.source_date,
        ] {
            if value.contains('@') || value.contains('\0') {
                return Err("不接受联系方式或空字符".into());
            }
        }
        if v.company.trim().is_empty()
            || v.title.trim().is_empty()
            || v.jd.trim().chars().count() < 4
        {
            return Err("缺少公司、岗位或招聘要求".into());
        }
        text_check(&v.company, 120)?;
        text_check(&v.title, 160)?;
        text_check(&v.jd, 18000)?;
        text_check(&v.notes, 4000)?;
        for value in [&v.city, &v.pay, &v.batch, &v.source_date] {
            text_check(value, 350)?
        }
        feeds::check_web_link(&v.source)?;
        let mut j = Job {
            company: v.company,
            title: v.title,
            city: v.city,
            source: v.source,
            source_date: v.source_date,
            pay: v.pay,
            jd: v.jd,
            notes: v.notes,
            batch: v.batch,
            source_kind: "待核实".into(),
            origin: "外部岗位文件".into(),
            ..Default::default()
        };
        j.direction = feeds::assign_direction(&j);
        out.push(j)
    }
    Ok(out)
}
fn normal(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !m.is_symlink()
}
pub fn folder(dir: &Path) -> Res<std::path::PathBuf> {
    let path = dir.join("leads");
    fs::create_dir_all(&path).map_err(|_| "无法创建线索目录")?;
    if fs::symlink_metadata(&path).is_ok_and(|d| d.is_dir() && normal(&d)) {
        Ok(path)
    } else {
        Err("线索目录不是普通目录".into())
    }
}
pub fn ingest(dir: &Path, s: &mut Workspace, r: &mut Run) {
    let p = dir.join("leads");
    if !p.exists() {
        return;
    }
    let Ok(path) = folder(dir) else {
        r.errors.push("本地线索目录不可用".into());
        return;
    };
    let Ok(files) = fs::read_dir(path) else {
        r.errors.push("无法读取线索目录".into());
        return;
    };
    let mut paths = files
        .take(1001)
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|n| n.eq_ignore_ascii_case("json"))
        })
        .collect::<Vec<_>>();
    paths.sort();
    if paths.len() > 1000 {
        r.errors
            .push("线索目录超过 1000 个文件，建议移走旧文件".into())
    }
    let mut used = 0;
    for p in paths.into_iter().take(1000) {
        if used >= 12 || r.errors.len() >= 10 {
            r.errors
                .push("本轮已达到线索文件处理上限，剩余内容留待下次".into());
            break;
        }
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let info = fs::symlink_metadata(&p);
        if !info.is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() <= MAX_BYTES && normal(&m)) {
            r.errors
                .push(format!("已跳过无效文件或 1 MB 以上文件 · {name}"));
            continue;
        }
        let mut data = vec![];
        if fs::File::open(p.as_path())
            .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut data))
            .is_err()
            || data.len() as u64 > MAX_BYTES
        {
            r.errors.push(format!("读取失败 · {name}"));
            continue;
        }
        let digest = hash(&data);
        if s.seen_leads.contains(&digest) {
            continue;
        }
        used += 1;
        match parse(&data) {
            Ok(items) => {
                if r.new as usize + items.len() > 80 {
                    r.errors.push("新增上限为 80 个，剩余文件下轮再处理".into());
                    break;
                }
                feeds::merge_jobs(s, items, r, false);
                s.seen_leads.push(digest);
                r.local += 1;
            }
            Err(reason) => r.errors.push(format!("{} · {}", name, reason)),
        }
    }
}
