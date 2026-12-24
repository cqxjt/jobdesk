//! M03. A child handles one untrusted search answer OR numeric features.
//! Credentials, personal text, identifiers, eligibility and authority stay with the host.
use crate::domain::{Job, Res};
use crate::feeds;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

#[cfg(test)]
mod tests;
#[cfg(not(test))]
mod transport;

const VERSION: u8 = 1;
const LIMIT: usize = 4 * 1024 * 1024;
const MAX_ANSWER: usize = 2_000_000;
const MAX_CANDIDATES: usize = 2048;
const MAX_ROWS: usize = 16_384;
const BAD_REPLY: &str = "本地分析回执无效，未采用结果";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    v: u8,
    task: Task,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Task {
    Parse {
        answer: String,
    },
    Score {
        base: [u8; 6],
        rows: Vec<ScoreInput>,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    v: u8,
    result: Result<Output, Failure>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Output {
    Candidates(Vec<Candidate>),
    Scores(Vec<Score>),
}

// Only known failure codes can cross the boundary. Never echo input or stderr.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Failure {
    Protocol,
    Limit,
    NoSearch,
    Missing,
    Incomplete,
    Invalid,
    NoLink,
    InvalidScore,
    Interrupted,
}
impl Failure {
    fn message(self) -> String {
        match self {
            Self::Protocol => "本地分析协议无效",
            Self::Limit => "本地分析数据超出上限，请缩小批次",
            Self::NoSearch => "所选服务未提供联网检索。请改选模型，或从其他聊天软件粘贴岗位。",
            Self::Missing => "未返回职位列表",
            Self::Incomplete => "未返回完整职位列表",
            Self::Invalid => "无法解析模型职位列表",
            Self::NoLink => "结果没有可核实的公开网址，未导入",
            Self::InvalidScore => "本地评分数据无效",
            Self::Interrupted => "本地分析异常中断，未采用结果",
        }
        .into()
    }
}

// Do not deserialize an untrusted result into a Job, even in the host.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    company: String,
    title: String,
    city: String,
    source: String,
    jd: String,
    pay: String,
    source_date: String,
    batch: String,
}
impl Candidate {
    fn valid(&self) -> bool {
        !self.company.trim().is_empty()
            && !self.title.trim().is_empty()
            && !self.jd.trim().is_empty()
            && feeds::check_web_link(&self.source).is_ok()
    }
}

fn parse(answer: &str) -> Result<Output, Failure> {
    if answer.len() > MAX_ANSWER {
        return Err(Failure::Limit);
    }
    if answer.trim().trim_matches('`').trim() == "NO_WEB_SEARCH" {
        return Err(Failure::NoSearch);
    }
    let start = answer.find('[').ok_or(Failure::Missing)?;
    let end = answer
        .rfind(']')
        .filter(|x| *x > start)
        .ok_or(Failure::Incomplete)?;
    let values: Vec<serde_json::Value> =
        serde_json::from_str(&answer[start..=end]).map_err(|_| Failure::Invalid)?;
    if values.len() > MAX_CANDIDATES {
        return Err(Failure::Limit);
    }
    let mut out = vec![];
    for v in &values {
        let f = |key: &str| v[key].as_str().unwrap_or("").trim().to_string();
        let row = Candidate {
            company: f("company"),
            title: f("title"),
            city: f("city"),
            source: f("source"),
            jd: f("jd"),
            pay: f("pay"),
            source_date: f("source_date"),
            batch: f("batch"),
        };
        if row.valid() {
            out.push(row);
        }
    }
    if !values.is_empty() && out.is_empty() {
        return Err(Failure::NoLink);
    }
    Ok(Output::Candidates(out))
}

pub(crate) fn candidates(answer: &str) -> Res<Vec<Job>> {
    if answer.len() > MAX_ANSWER {
        return Err(Failure::Limit.message());
    }
    let Output::Candidates(items) = run(Task::Parse {
        answer: answer.into(),
    })?
    else {
        return Err(BAD_REPLY.into());
    };
    if items.len() > MAX_CANDIDATES || items.iter().any(|item| !item.valid()) {
        return Err(BAD_REPLY.into());
    }
    Ok(items
        .into_iter()
        .map(|item| {
            let mut j = Job {
                company: item.company,
                title: item.title,
                city: item.city,
                source: item.source,
                jd: item.jd,
                pay: item.pay,
                source_date: item.source_date,
                batch: item.batch,
                source_kind: "待核实".into(),
                ..Default::default()
            };
            j.direction = feeds::assign_direction(&j);
            j
        })
        .collect())
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScoreInput {
    pub points: [Option<u8>; 6],
    pub weights: [u8; 6],
    pub bonus: i16,
    pub shift: i16,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Score {
    pub base: f32,
    pub low: f32,
    pub high: f32,
    pub limited: i16,
    pub priority: f32,
}

fn weighted(weights: [u8; 6], points: [Option<u8>; 6]) -> (f32, f32) {
    let mut low = 0.;
    let mut unknown = 0.;
    for (w, p) in weights.into_iter().zip(points) {
        if let Some(x) = p {
            low += w as f32 * x as f32 / 2.;
        } else {
            unknown += w as f32;
        }
    }
    (low, low + unknown)
}

fn score(base: [u8; 6], rows: Vec<ScoreInput>) -> Result<Output, Failure> {
    let valid = |w: [u8; 6]| w.into_iter().map(u16::from).sum::<u16>() == 100;
    if !valid(base) || rows.len() > MAX_ROWS {
        return Err(Failure::InvalidScore);
    }
    let mut scores = Vec::with_capacity(rows.len());
    for r in rows {
        let moved = i16::from(base[0]) - i16::from(r.weights[0]);
        if !valid(r.weights)
            || !(0..=5).contains(&moved)
            || r.points.iter().flatten().any(|&x| x > 2)
            || !(-4..=4).contains(&r.shift)
        {
            return Err(Failure::InvalidScore);
        }
        let cap = 5 - moved;
        let limited = r.bonus.clamp(-cap, cap);
        let (low, high) = weighted(r.weights, r.points);
        scores.push(Score {
            base: weighted(base, r.points).0,
            low,
            high,
            limited,
            priority: low + f32::from(limited + r.shift),
        });
    }
    Ok(Output::Scores(scores))
}

// Snapshot refreshes can be unrelated to ranking. Retain only one successful
// numeric batch, with exact equality, never the job text, IDs or eligibility.
struct LastScores {
    base: [u8; 6],
    rows: Vec<ScoreInput>,
    result: Vec<Score>,
}

pub(crate) fn scores(base: [u8; 6], rows: Vec<ScoreInput>) -> Res<Vec<Score>> {
    static LAST: std::sync::Mutex<Option<LastScores>> = std::sync::Mutex::new(None);
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    if let Ok(cache) = LAST.lock() {
        if let Some(hit) = cache.as_ref().filter(|c| c.base == base && c.rows == rows) {
            return Ok(hit.result.clone());
        }
    }
    let mut result = Vec::with_capacity(rows.len());
    for batch in rows.chunks(MAX_ROWS) {
        let Output::Scores(scores) = run(Task::Score {
            base,
            rows: batch.to_vec(),
        })?
        else {
            return Err(BAD_REPLY.into());
        };
        if scores.len() != batch.len()
            || scores.iter().zip(batch).any(|(s, r)| {
                !(0.0..=100.0).contains(&s.base)
                    || !(0.0..=100.0).contains(&s.high)
                    || !(0.0..=s.high).contains(&s.low)
                    || !(-5..=5).contains(&s.limited)
                    || s.limited.unsigned_abs() + u16::from(base[0].abs_diff(r.weights[0])) > 5
                    || s.priority != s.low + f32::from(s.limited) + f32::from(r.shift)
            })
        {
            return Err(BAD_REPLY.into());
        }
        result.extend(scores);
    }
    if rows.len() <= MAX_ROWS {
        if let Ok(mut cache) = LAST.lock() {
            *cache = Some(LastScores {
                base,
                rows,
                result: result.clone(),
            });
        }
    }
    Ok(result)
}

fn dispatch(raw: &[u8]) -> Result<Output, Failure> {
    let request: Request = serde_json::from_slice(raw).map_err(|_| Failure::Protocol)?;
    if request.v != VERSION {
        return Err(Failure::Protocol);
    }
    match request.task {
        Task::Parse { answer } => parse(&answer),
        Task::Score { base, rows } => score(base, rows),
    }
}

fn read_limited(reader: impl Read) -> Res<Vec<u8>> {
    let mut raw = vec![];
    reader
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|_| BAD_REPLY)?;
    if raw.len() > LIMIT {
        return Err(Failure::Limit.message());
    }
    Ok(raw)
}

fn respond(raw: &[u8]) -> Res<Vec<u8>> {
    let result = std::panic::catch_unwind(|| dispatch(raw)).unwrap_or(Err(Failure::Interrupted));
    let bytes = serde_json::to_vec(&Reply { v: VERSION, result }).map_err(|_| BAD_REPLY)?;
    if bytes.len() > LIMIT {
        return Err(Failure::Limit.message());
    }
    Ok(bytes)
}

pub fn worker_stdio() -> Res<()> {
    let input = read_limited(std::io::stdin().lock())?;
    let reply = respond(&input)?;
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(&reply)
        .and_then(|_| stdout.flush())
        .map_err(|_| BAD_REPLY.into())
}

fn decode(raw: &[u8]) -> Res<Output> {
    let reply: Reply = serde_json::from_slice(raw).map_err(|_| BAD_REPLY)?;
    if reply.v != VERSION {
        return Err(BAD_REPLY.into());
    }
    reply.result.map_err(Failure::message)
}

fn run(task: Task) -> Res<Output> {
    let raw = serde_json::to_vec(&Request { v: VERSION, task }).map_err(|_| BAD_REPLY)?;
    if raw.len() > LIMIT {
        return Err(Failure::Limit.message());
    }
    // libtest owns the test binary entry point. Exercise the same wire protocol in memory.
    #[cfg(test)]
    let reply = respond(&raw)?;
    #[cfg(not(test))]
    let reply = transport::exchange(raw)?;
    decode(&reply)
}
