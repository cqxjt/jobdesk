pub use crate::modules::materials::docx_text;
pub(crate) use crate::modules::materials::{sample_style, styled_docx, Style};
use crate::{domain::*, vault::Blobs};

pub fn draft_text(p: &Owner, j: &Job) -> String {
    crate::tailoring::draft(p, j)
}

pub fn docx(text: &str) -> Res<Vec<u8>> {
    styled_docx(text, &Style::presets()[0])
}

pub fn safe_name(name: &str) -> String {
    name.chars()
        .take(88)
        .filter(|c| !c.is_control() && !"\\/:*?\"<>|".contains(*c))
        .collect::<String>()
        .trim_matches(['.', ' '])
        .to_string()
}
pub fn save_draft(
    s: &mut Workspace,
    b: &mut Blobs,
    job: &str,
    text: &str,
    label: &str,
) -> Res<String> {
    if crate::risk::suspended(s, s.job(job)?) {
        return Err("风险待核，暂缓备稿".into());
    }
    save_styled(s, b, job, text, label, &Style::presets()[0])
}
pub(crate) fn save_styled(
    s: &mut Workspace,
    b: &mut Blobs,
    job: &str,
    text: &str,
    label: &str,
    style: &Style,
) -> Res<String> {
    let j = s.job(job)?;
    if text.trim().chars().count() < 16 {
        return Err("内容过少，请先填写个人资料或导入可编辑的简历正文".into());
    }
    let name = format!(
        "{}-V{}.docx",
        safe_name(&format!("{}-{}", j.company, j.title)),
        1 + s.files.iter().filter(|d| d.job_id == job).count()
    );
    let can_bind = j.confirmed.is_empty() && j.pending.is_empty() && !j.archived;
    let data = styled_docx(text, style)?;
    let id = s.stage_file(b, &name, data, label, job, text)?;
    if can_bind {
        s.bind(job, &id)?;
    }
    s.event(
        job,
        "保存 Word 草稿",
        if can_bind {
            "选中当前版本，待本人审阅"
        } else {
            "单独留存，不覆盖历史附件"
        },
        "",
    );
    Ok(id)
}
