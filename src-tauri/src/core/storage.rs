//! Storage schema 2. Workspace remains the command/backup projection, never
//! a serialized database row. All owners commit together at one revision.
use super::events;
use crate::{domain::*, modules::jobs, vault::Records};
use rusqlite::params;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

pub(crate) const VERSION: i64 = 2;
const INDEX: &str = "index";
const BAD: &str = "模块数据与索引不符，已停止读取。请保留原库及迁移副本";
fn sql(_: rusqlite::Error) -> String {
    "无法读写模块数据，本次修改已回滚".into()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Index {
    schema: i64,
    pub revision: u64,
    digests: BTreeMap<String, String>,
}
impl Index {
    fn digest(&self, id: &str) -> Res<&str> {
        self.digests
            .get(id)
            .map(String::as_str)
            .ok_or_else(|| BAD.into())
    }
}

pub(crate) fn init(tx: &Records<'_>) -> Res<()> {
    tx.db
        .execute_batch(
            "CREATE TABLE workspace_v2(owner TEXT PRIMARY KEY NOT NULL,data BLOB NOT NULL);
        PRAGMA user_version=2;",
        )
        .map_err(sql)?;
    events::init(tx)
}

fn read(tx: &Records<'_>, id: &str) -> Res<Zeroizing<Vec<u8>>> {
    let raw: Vec<u8> = tx
        .db
        .query_row("SELECT data FROM workspace_v2 WHERE owner=?", [id], |r| {
            r.get(0)
        })
        .map_err(sql)?;
    tx.unseal_bytes(&format!("workspace/v2/{id}"), &raw)
}
fn write(tx: &Records<'_>, id: &str, bytes: &[u8]) -> Res<()> {
    tx.db.execute("INSERT INTO workspace_v2 VALUES(?,?) ON CONFLICT(owner) DO UPDATE SET data=excluded.data",
        params![id,tx.seal_bytes(&format!("workspace/v2/{id}"),bytes)?]).map_err(sql)?;
    Ok(())
}

pub(crate) fn index(tx: &Records<'_>) -> Res<Index> {
    let i: Index = serde_json::from_slice(&read(tx, INDEX)?).map_err(|_| BAD)?;
    if i.schema != VERSION || i.digests.len() != 7 {
        return Err(BAD.into());
    }
    Ok(i)
}
fn part<T: DeserializeOwned>(tx: &Records<'_>, idx: &Index, id: &str) -> Res<T> {
    let bytes = read(tx, id)?;
    if hash(&bytes) != idx.digest(id)? {
        return Err(BAD.into());
    }
    serde_json::from_slice(&bytes).map_err(|_| BAD.into())
}

// A per-job attachment is keyed by the stable job id, never the display order.
// Empty attachments are absent, so an unrelated insertion need not rewrite
// application history, materials or tracking. Cross-module fields do not
// participate in the formal job record's encrypted content stamp.
macro_rules! attachment {
    ($name:ident { $($field:ident : $ty:ty),+ $(,)? }) => {
        #[derive(Default,PartialEq,Serialize,Deserialize)]
        #[serde(deny_unknown_fields)]
        struct $name { $($field:$ty),+ }
        impl $name {
            fn split(jobs:&mut [Job])->BTreeMap<String,Self>{
                let mut rows=BTreeMap::new();
                for j in jobs {
                    let row=Self { $($field:std::mem::take(&mut j.$field)),+ };
                    if row!=Self::default() { rows.insert(j.id.clone(),row); }
                }
                rows
            }
            fn join(mut rows:BTreeMap<String,Self>,jobs:&mut [Job])->Res<()>{
                for j in jobs {
                    let row=rows.remove(&j.id).unwrap_or_default();
                    $( j.$field=row.$field; )+
                }
                if !rows.is_empty() {return Err(BAD.into());}
                Ok(())
            }
        }
    }
}
attachment!(Assessment {
    check: Screen,
    qualification_ok: bool
});
attachment!(Binding { doc: String });
attachment!(Delivery {
    channel: String,
    recipient: String,
    subject: String,
    body: String,
    approval: String,
    approved_at: String,
    pending: String,
    pending_doc: String,
    confirmed: String,
    sent_doc: String,
    sent_packet: String,
    filed_at: String,
    date_only: bool,
});
attachment!(Progress {
    stage: String,
    follow_up: String,
    progress_url: String
});

// Exhaustive destructuring is intentional. Adding a Workspace field requires
// assigning it an owner at compile time. Missing fields fail closed on read.
macro_rules! owners {
    ($($slot:ident : $ty:ident => $id:literal { $($field:ident : $kind:ty),+ $(,)? } $(+ $extra:ident)?),+ $(,)?) => {
        $(
            #[derive(Serialize,Deserialize)]
            #[serde(deny_unknown_fields)]
            struct $ty { $($field:$kind,)+ $(links:BTreeMap<String,$extra>,)? }
        )+
        struct Parts { revision:u64,jobs:Vec<Job>,$($slot:$ty),+ }
        impl Parts {
            fn split(s:Workspace)->Self {
                let Workspace { revision,mut jobs,$($($field,)+)+ }=s;
                Self {revision,$($slot:$ty{$($field,)+ $(links:$extra::split(&mut jobs),)?},)+jobs}
            }
            fn join(self)->Res<Workspace>{
                let Self {revision,mut jobs,$($slot,)+}=self;
                $( $($extra::join($slot.links,&mut jobs)?;)? )+
                Ok(Workspace {revision,jobs,$($($field:$slot.$field,)+)+})
            }
            fn save(&self,tx:&Records<'_>,previous:Option<&Index>,kind:&str)->Res<()>{
                let mut idx=Index{schema:VERSION,revision:self.revision,digests:BTreeMap::new()};
                let mut changed=vec![];
                let digest=jobs::save(tx,&self.jobs)?;
                if previous.is_none_or(|p|p.digests.get("M02")!=Some(&digest)) {
                    changed.push("M02");
                }
                idx.digests.insert("M02".into(),digest);
                $(
                    let bytes=Zeroizing::new(serde_json::to_vec(&self.$slot).map_err(|_|BAD)?);
                    let digest=hash(&bytes);
                    if previous.is_none_or(|p|p.digests.get($id)!=Some(&digest)) {
                        write(tx,$id,&bytes)?;
                        changed.push($id);
                    }
                    idx.digests.insert($id.into(),digest);
                )+
                write(tx,INDEX,&serde_json::to_vec(&idx).map_err(|_|BAD)?)?;
                events::emit(tx,kind,&changed,Some(self.revision))
            }
        }
        pub(crate) fn load(tx:&Records<'_>)->Res<Workspace> {
            let idx=index(tx)?;
            let s=Parts{revision:idx.revision,jobs:jobs::load(tx,idx.digest("M02")?)?,
                $($slot:part::<$ty>(tx,&idx,$id)?,)+}.join()?;
            s.validate()?;
            Ok(s)
        }
    }
}
owners! {
    core:Core => "core" {
        version:u32,audit:Vec<Event>,provider:Provider,profiles:Vec<Provider>,imported:String,
    },
    discovery:Discovery => "M01" {
        queue:crate::queue::Queue,runs:Vec<Run>,seen_leads:Vec<String>,search_profile:String,feeds:Vec<Feed>,
    },
    analysis:Analysis => "M03" {
        risk:crate::risk::RiskState, learning:crate::learning::Learning, lab:crate::lab::Lab,
        rules:Rules,rule_history:Vec<(String,Rules)>,research:Vec<crate::research::Evidence>,
    } + Assessment,
    materials:Materials => "M04" {
        owner:Owner,files:Vec<Document>,proposals:Vec<CandidateDraft>,
    } + Binding,
    applications:Applications => "M05" {
        mode:String,managed:Managed,packets:Vec<Packet>,
    } + Delivery,
    tracking:Tracking => "M06" {
        messages:Vec<Entry>,mailbox:String,mail_ok:String,mail_status:String,
    } + Progress,
}

pub(crate) fn save(
    tx: &Records<'_>,
    state: &mut Workspace,
    previous: Option<&Index>,
    kind: &str,
) -> Res<()> {
    let parts = Parts::split(std::mem::take(state));
    let result = parts.save(tx, previous, kind);
    *state = parts.join()?;
    result
}
