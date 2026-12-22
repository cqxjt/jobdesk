use crate::{domain::*, feeds::plain, policy::valid_email};
use chrono::{DateTime, Local};
use lettre::{
    message::{header::ContentType, Attachment, MultiPart, SinglePart},
    transport::smtp::authentication::Credentials,
    Message, SmtpTransport, Transport,
};
use mailparse::{MailHeaderMap, ParsedMail};
use std::{
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

pub fn qq(address: &str) -> bool {
    valid_email(address)
        && (address.to_lowercase().ends_with("@qq.com")
            || address.to_lowercase().ends_with("@foxmail.com"))
}
fn text_part(m: &ParsedMail, mode: &str, depth: usize) -> Option<String> {
    if depth > 8 {
        return None;
    }
    if m.ctype.mimetype.eq_ignore_ascii_case(mode)
        && !matches!(
            m.get_content_disposition().disposition,
            mailparse::DispositionType::Attachment
        )
    {
        let raw = m.get_body().ok()?;
        if mode == "text/html" {
            return Some(plain(&raw));
        }
        return Some(raw.trim().to_string());
    }
    m.subparts
        .iter()
        .find_map(|x| text_part(x, mode, depth + 1))
}
pub fn parse_message(raw: &[u8], source: &str) -> Res<Entry> {
    if raw.len() > 8 * 1024 * 1024 {
        return Err("单封 EML 不应超过 8 MB".into());
    }
    let m = mailparse::parse_mail(raw).map_err(|_| "无法识别此邮件")?;
    let h = |k| m.headers.get_first_value(k).unwrap_or_default();
    let title = h("Subject");
    let title: String = if title.trim().is_empty() {
        "无标题邮件".into()
    } else {
        title.chars().take(260).collect()
    };
    let id = h("Message-ID");
    let key = if id.trim().is_empty() {
        hash(raw)
    } else {
        hash(id.trim().as_bytes())
    };
    let d = h("Date");
    let at = mailparse::dateparse(&d)
        .ok()
        .and_then(|ts| DateTime::from_timestamp(ts, 0))
        .map(|utc| {
            utc.with_timezone(&Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(now);
    let text = text_part(&m, "text/plain", 0)
        .or_else(|| text_part(&m, "text/html", 0))
        .unwrap_or_default();
    let f = h("From").replace(['\n', '\r'], " ");
    let body = format!(
        "发件人　{}\n{}\n\n{}",
        f.chars().take(160).collect::<String>(),
        d.chars().take(80).collect::<String>(),
        text.chars().take(8500).collect::<String>()
    );
    if has(
        &title,
        &["验证码", "安全码", "登录提醒", "重置密码", "动态口令"],
    ) {
        return Err("不导入登录或验证邮件".into());
    }
    Ok(Entry {
        id: uid(),
        via: source.into(),
        title,
        at,
        body,
        kind: "mail".into(),
        key: format!("message:{key}"),
        ..Default::default()
    })
}
// An EML chosen by the user can supply the body of a previously imported header.
// A Message-ID alone is neither a sender check nor a reason to overwrite full mail.
pub(crate) fn supplement_header(header: &mut Entry, full: Entry) -> Res<()> {
    if header.kind == "mail"
        && full.kind == "mail"
        && header.via == "QQ 邮箱 · 标题"
        && full.via == "EML 导入"
        && header.key.starts_with("message:")
        && header.key == full.key
        && header.title == full.title
        && header.at == full.at
        && header
            .body
            .split_once("\n\n")
            .map(|(meta, _)| meta)
            .is_some_and(|meta| {
                full.body
                    .split_once("\n\n")
                    .is_some_and(|(new_meta, body)| new_meta == meta && !body.trim().is_empty())
            })
    {
        text_check(&full.body, 12_000)?;
        header.via = "QQ 邮箱 · EML 补充".to_string();
        header.body = full.body;
    }
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailCursor {
    account: String,
    validity: u32,
    before: u32,
}
pub struct MailPage {
    pub entries: Vec<Entry>,
    pub next: Option<MailCursor>,
    pub checked: u32,
}
pub fn read_qq_page(
    user: &str,
    key: &str,
    companies: &[String],
    cursor: Option<MailCursor>,
) -> Res<MailPage> {
    if !qq(user) || key.is_empty() {
        return Err("请先配置 QQ 邮箱及授权码".into());
    }
    let host = "imap.qq.com";
    let tcp = (host, 993)
        .to_socket_addrs()
        .map_err(|_| "邮箱地址解析失败")?
        .take(3)
        .find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(7)).ok())
        .ok_or("无法连接 QQ 邮箱")?;
    tcp.set_read_timeout(Some(Duration::from_secs(18)))
        .map_err(|_| "无法设置超时")?;
    tcp.set_write_timeout(Some(Duration::from_secs(15)))
        .map_err(|_| "无法设置超时")?;
    let tls = native_tls::TlsConnector::new()
        .map_err(|_| "TLS 初始化失败")?
        .connect(host, tcp)
        .map_err(|_| "邮箱加密连接未通过验证")?;
    let mut c = imap::Client::new(tls);
    c.read_greeting().map_err(|_| "IMAP 连接失败")?;
    let mut session = c
        .login(user, key)
        .map_err(|_| "邮箱授权未通过，请核对 IMAP 服务与授权码")?;
    let result = inbox_page(&mut session, user, companies, cursor);
    let _ = session.logout();
    result
}

fn inbox_page<T: std::io::Read + std::io::Write>(
    session: &mut imap::Session<T>,
    user: &str,
    companies: &[String],
    cursor: Option<MailCursor>,
) -> Res<MailPage> {
    const LIMIT: usize = 100;
    const HEADERS: &str = "(UID BODY.PEEK[HEADER])";
    let info = session.examine("INBOX").map_err(|_| "无法只读打开收件箱")?;
    let account = hash(user.as_bytes());
    let (mails, more, expected, scope) = if let Some(c) = cursor {
        if c.account != account
            || c.validity == 0
            || info.uid_validity != Some(c.validity)
            || c.before < 2
        {
            return Err("补查起点已失效，请重新检查最新邮件".into());
        }
        // Only manual history queries enumerate older numeric IDs. Explicit,
        // sorted UIDs keep incoming mail and deletions from shifting the page.
        let older = session
            .uid_search(format!("UID 1:{}", c.before - 1))
            .map_err(|_| "无法定位更早邮件，可重试或手动导入 EML")?;
        let mut ids: Vec<u32> = older
            .into_iter()
            .filter(|&x| x > 0 && x < c.before)
            .collect();
        ids.sort_unstable();
        let more = ids.len() > LIMIT;
        let page = &ids[ids.len().saturating_sub(LIMIT)..];
        let set = page
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let mails = session
            .uid_fetch(set, HEADERS)
            .map_err(|_| "补查邮件标题失败")?;
        (mails, more, page.len(), Some(page.to_vec()))
    } else {
        let first = info.exists.saturating_sub(LIMIT as u32 - 1).max(1);
        let range = if info.exists == 0 {
            String::new()
        } else {
            format!("{}:{}", first, info.exists)
        };
        let mails = session
            .fetch(range, HEADERS)
            .map_err(|_| "只读检查邮件标题失败")?;
        (
            mails,
            first > 1,
            info.exists.min(LIMIT as u32) as usize,
            None,
        )
    };
    let mut out = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for x in mails.iter().rev() {
        let (Some(raw), Some(uid)) = (x.header(), x.uid) else {
            continue;
        };
        if uid == 0 || scope.as_ref().is_some_and(|page| !page.contains(&uid)) || !seen.insert(uid)
        {
            continue;
        }
        if raw.len() > 100_000 {
            continue;
        }
        let Ok(mut m) = parse_message(raw, "QQ 邮箱 · 标题") else {
            continue;
        };
        let title = m.title.to_lowercase();
        if !has(
            &title,
            &[
                "面试",
                "测评",
                "笔试",
                "招聘",
                "校招",
                "网申",
                "应聘",
                "求职",
                "投递",
                "入职",
                "录用",
                "终面",
                "人才库",
                "补录",
                "简历",
                "offer",
                "assessment",
                "interview",
                "application",
                "recruitment",
            ],
        ) && !companies
            .iter()
            .any(|k| k.chars().count() > 1 && title.contains(&k.to_lowercase()))
        {
            continue;
        }
        m.body
            .push_str("只读导入了招聘相关邮件的标题和来源。请在邮箱核实完整正文及截止时间。");
        if !String::from_utf8_lossy(raw)
            .to_lowercase()
            .contains("message-id:")
        {
            m.key =
                hash(format!("{}:INBOX:{:?}:{}:{}", user, info.uid_validity, uid, m.key).as_bytes())
        }
        out.push(m);
    }
    if seen.len() != expected {
        return Err("收件箱发生变化或部分标题缺失，请重试此页".into());
    }
    let next = match (more, info.uid_validity, seen.first()) {
        (true, Some(validity), Some(&before)) if validity > 0 && before > 1 => Some(MailCursor {
            account,
            validity,
            before,
        }),
        _ => None,
    };
    Ok(MailPage {
        entries: out,
        next,
        checked: seen.len() as u32,
    })
}

pub fn compose(user: &str, p: &Packet, d: &Document, bytes: Vec<u8>) -> Res<Message> {
    if !qq(user)
        || !valid_email(&p.target)
        || p.body.trim().is_empty()
        || p.subject.trim().is_empty()
        || d.id != p.doc
        || d.digest != hash(&bytes)
        || p.channel != "mail"
    {
        return Err("邮件材料不完整或内容已变更".into());
    }
    if d.name.contains(['\r', '\n', '\0']) {
        return Err("附件名不可用".into());
    }
    let typ = if d.kind == "pdf" {
        "application/pdf"
    } else {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    };
    let attachment = Attachment::new(d.name.clone()).body(
        bytes,
        ContentType::parse(typ).map_err(|_| "附件类型不可用")?,
    );
    Message::builder()
        .from(user.parse().map_err(|_| "发件邮箱无效")?)
        .to(p.target.parse().map_err(|_| "收件人无效")?)
        .subject(&p.subject)
        .multipart(
            MultiPart::mixed()
                .singlepart(SinglePart::plain(p.body.clone()))
                .singlepart(attachment),
        )
        .map_err(|_| "无法构建待审邮件".into())
}
pub fn submit_authorized(user: &str, key: &str, msg: &Message) -> Res<String> {
    let conn = SmtpTransport::relay("smtp.qq.com")
        .map_err(|_| "SMTP 配置失败")?
        .port(465)
        .timeout(Some(Duration::from_secs(40)))
        .credentials(Credentials::new(user.into(), key.into()))
        .build();
    conn.send(msg)
        .map_err(|_| "邮件发送结果未能确认。请先核对官方邮箱，工作台不会自动重发")?;
    Ok("SMTP 服务器已接受邮件，尚未证明送达。核实送达后登记回执".into())
}

#[cfg(test)]
mod paging {
    use super::*;
    use std::io::{Cursor, Read, Write};
    const OWNER: &str = "test@example.org";

    #[derive(Debug)]
    struct ImapFixture {
        input: Cursor<Vec<u8>>,
        writes: Vec<u8>,
    }
    impl Read for ImapFixture {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.input.read(buf)
        }
    }
    impl Write for ImapFixture {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.writes.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    fn run(cursor: Option<MailCursor>, exists: u32, response: String) -> (Res<MailPage>, String) {
        let wire=format!("* OK Ready\r\na1 OK Login\r\n* {exists} EXISTS\r\n* OK [UIDVALIDITY 77] valid\r\na2 OK [READ-ONLY] examined\r\n{response}");
        let mut conn = ImapFixture {
            input: Cursor::new(wire.into_bytes()),
            writes: vec![],
        };
        let mut client = imap::Client::new(&mut conn);
        client.read_greeting().unwrap();
        let mut session = client.login(OWNER, "fake").unwrap();
        let reply = inbox_page(&mut session, OWNER, &[], cursor);
        drop(session);
        (reply, String::from_utf8(conn.writes).unwrap())
    }
    fn fetch(n: u32, uid: u32, title: &str) -> String {
        let header = format!(
            "From: hr@example.org\r\nSubject: {title}\r\nMessage-ID: <{uid}@test.example>\r\n\r\n"
        );
        format!(
            "* {n} FETCH (UID {uid} BODY[HEADER] {{{}}}\r\n{header})\r\n",
            header.len()
        )
    }
    fn cursor() -> MailCursor {
        MailCursor {
            account: hash(OWNER.as_bytes()),
            validity: 77,
            before: 501,
        }
    }
    #[test]
    fn scheduled_page_reads_at_most_100_headers_and_anchors_before_non_job_mail() {
        let replies = (33..=132)
            .map(|n| {
                fetch(
                    n,
                    n + 468,
                    if n == 132 {
                        "Interview invitation"
                    } else {
                        "Newsletter"
                    },
                )
            })
            .collect::<String>();
        let (result, commands) = run(None, 132, format!("{replies}a3 OK Done\r\n"));
        let page = result.unwrap();
        assert_eq!(page.checked, 100);
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.next.unwrap().before, 501);
        assert!(commands.contains("EXAMINE"));
        assert!(commands.contains("FETCH 33:132 (UID BODY.PEEK[HEADER])"));
        assert!(!commands.contains("SEARCH"));
    }
    #[test]
    fn older_page_sorts_sparse_ids_and_ignores_later_arrivals() {
        let response = format!(
            "* SEARCH 17 398 309\r\na3 OK Found\r\n{}{}{}a4 OK Done\r\n",
            fetch(1, 17, "Newsletter"),
            fetch(2, 309, "Recruitment"),
            fetch(3, 398, "Interview")
        );
        let (result, commands) = run(Some(cursor()), 106, response);
        let page = result.unwrap();
        assert_eq!(page.checked, 3);
        assert_eq!(page.entries.len(), 2);
        assert!(page.next.is_none());
        assert!(commands.contains("UID SEARCH UID 1:500"));
        assert!(commands.contains("UID FETCH 17,309,398 (UID BODY.PEEK[HEADER])"));
    }
    #[test]
    fn invalid_cursor_never_fetches_headers() {
        for bad in [
            MailCursor {
                before: 1,
                ..cursor()
            },
            MailCursor {
                validity: 78,
                ..cursor()
            },
            MailCursor {
                account: "different".into(),
                ..cursor()
            },
        ] {
            let (reply, commands) = run(Some(bad), 3, String::new());
            assert!(reply.is_err());
            assert!(!commands.contains("FETCH") && !commands.contains("SEARCH"));
        }
    }
}
