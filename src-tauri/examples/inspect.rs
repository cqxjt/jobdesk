use jobdesk::{domain::*, model, vault::Vault};
use std::path::PathBuf;
fn main() -> Res<()> {
    let arg = std::env::args_os()
        .nth(1)
        .ok_or("Supply folder or --codex")?;
    if arg == "--codex" {
        let s = Workspace::default();
        println!("{}", model::test(&s.provider, "")?);
        return Ok(());
    }
    let folder = PathBuf::from(arg);
    if !folder.join("desk.sqlite3").is_file() {
        return Err("No existing database".into());
    }
    let v = Vault::open(&folder)?;
    if !v.secret("pin")?.is_empty() {
        return Err("Locked".into());
    }
    let s = &v.state;
    s.validate()?;
    let n = v.verify_files()?;
    let ready = s.jobs.iter().filter(|j| s.can_dispatch(&j.id)).count();
    println!("schema={} revision={} mode={} jobs={} files={} receipt_count={} approved={} packets={} events={} messages={} runs={}",s.version,s.revision,s.mode,s.jobs.len(),n,s.confirmed(),ready,s.packets.len(),s.audit.len(),s.messages.len(),s.runs.len());
    for j in &s.jobs {
        println!(
            "{} | {} | {} | {} | {} | {}",
            j.company,
            j.title,
            j.check.level,
            if j.doc.is_empty() {
                "missing material"
            } else {
                "attached"
            },
            j.check.hard.join(" · "),
            if j.archived { "archived" } else { "" }
        )
    }
    Ok(())
}
