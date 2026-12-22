use crate::domain::*;
use aes_gcm::{
    aead::{rand_core::RngCore, Aead, OsRng, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};
pub type Blobs = Vec<(String, Vec<u8>)>;
pub const FILE_LIMIT: usize = 24 * 1024 * 1024;
pub const BACKUP_LIMIT: usize = 300 * 1024 * 1024;
type Key = Zeroizing<[u8; 32]>;
fn sql(_: rusqlite::Error) -> String {
    "本地数据库读写失败。请检查磁盘空间和写入权限，未覆盖原记录".into()
}
pub(crate) fn os_wrap(buf: &[u8], protect: bool) -> Res<Zeroizing<Vec<u8>>> {
    #[cfg(windows)]
    {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::{
            Foundation::LocalFree,
            Security::Cryptography::{
                CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
            },
        };
        let input = CRYPT_INTEGER_BLOB {
            cbData: buf.len().try_into().map_err(|_| "系统密钥格式无效")?,
            pbData: buf.as_ptr() as *mut _,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        // DPAPI owns the result until LocalFree. UI prompts are disabled and no machine-wide flag is used.
        unsafe {
            let ok = if protect {
                CryptProtectData(
                    &input,
                    null(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                )
            };
            if ok == 0 || out.pbData.is_null() {
                return Err(
                    "当前 Windows 用户无法解锁资料，请使用原账户或加密备份。原库已保留".into(),
                );
            }
            let raw = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
            let result = Zeroizing::new(raw.to_vec());
            raw.zeroize();
            LocalFree(out.pbData.cast());
            Ok(result)
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (buf, protect);
        Err("仅支持当前 Windows 用户".into())
    }
}
fn enc(key: &Key, id: &str, buf: &[u8]) -> Res<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(&**key).map_err(|_| "密钥不可用")?;
    let mut nonce = [0u8; 12];
    OsRng
        .try_fill_bytes(&mut nonce)
        .map_err(|_| "系统随机源不可用")?;
    let mut out = nonce.to_vec();
    let cipherbytes = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: buf,
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| "资料加密失败")?;
    out.extend(cipherbytes);
    Ok(out)
}
fn dec(key: &Key, id: &str, buf: &[u8]) -> Res<Vec<u8>> {
    if buf.len() < 28 {
        return Err("密文损坏，已停止操作".into());
    }
    let (iv, body) = buf.split_at(12);
    Aes256Gcm::new_from_slice(&**key)
        .map_err(|_| "密钥不可用")?
        .decrypt(
            Nonce::from_slice(iv),
            Payload {
                msg: body,
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| "密钥或口令不匹配，或文件已损坏".into())
}
fn key_from(pass: &str, salt: &[u8]) -> Res<Key> {
    use argon2::{Algorithm, Argon2, Params, Version};
    if pass.trim().chars().count() < 12 || pass.len() > 1024 {
        return Err("备份口令至少 12 个字符，建议使用独立长口令".into());
    }
    let mut k = Zeroizing::new([0u8; 32]);
    Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65536, 3, 1, None).map_err(|_| "备份参数不可用")?,
    )
    .hash_password_into(pass.as_bytes(), salt, k.as_mut())
    .map_err(|_| "无法生成备份密钥")?;
    Ok(k)
}
fn read_item(c: &Connection, k: &Key, id: &str) -> Res<Vec<u8>> {
    let bytes: Vec<u8> = c
        .query_row("SELECT data FROM items WHERE id=?1", [id], |r| r.get(0))
        .map_err(sql)?;
    dec(k, id, &bytes)
}
fn put(c: &Connection, k: &Key, id: &str, data: &[u8]) -> Res<()> {
    let bytes = enc(k, id, data)?;
    c.execute(
        "INSERT INTO items(id,data) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
        params![id, bytes],
    )
    .map_err(sql)?;
    Ok(())
}
fn state_bytes(s: &Workspace) -> Res<Zeroizing<Vec<u8>>> {
    s.validate()?;
    let data = serde_json::to_vec(s).map_err(|_| "资料格式错误")?;
    if data.len() > 48 * 1024 * 1024 {
        return Err("主库索引已达上限，请先备份并整理记录".into());
    }
    Ok(Zeroizing::new(data))
}
fn check_state(c: &Connection) -> Res<()> {
    let result: String = c
        .query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))
        .map_err(sql)?;
    let fk: i64 = c
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .map_err(sql)?;
    if result != "ok" || fk != 0 {
        return Err("数据库完整性异常，已停止写入".into());
    }
    Ok(())
}

pub struct Vault {
    conn: Connection,
    key: Key,
    pub state: Workspace,
}
impl Vault {
    pub fn open(path: &Path) -> Res<Self> {
        std::fs::create_dir_all(path).map_err(|_| "无法创建本地资料目录")?;
        let loc = path.join("desk.sqlite3");
        let mut c = Connection::open(&loc).map_err(sql)?;
        c.execute_batch("PRAGMA foreign_keys=ON;PRAGMA trusted_schema=OFF;PRAGMA temp_store=MEMORY;PRAGMA secure_delete=ON;PRAGMA synchronous=FULL;PRAGMA busy_timeout=3500;").map_err(sql)?;
        if c.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0))
            .map_err(sql)?
            != 1
        {
            return Err("无法打开数据库约束".into());
        }
        let version: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(sql)?;
        if version > 1 {
            return Err("数据库来自较新版本，请升级工作台。原库未修改".into());
        }
        if version == 0 {
            let n: i64 = c
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table'",
                    [],
                    |r| r.get(0),
                )
                .map_err(sql)?;
            if n != 0 {
                return Err("数据库未带版本号且已有数据，请先确认来源".into());
            }
            let tx = c.transaction().map_err(sql)?;
            tx.execute_batch("CREATE TABLE envelope(k BLOB NOT NULL);CREATE TABLE items(id TEXT PRIMARY KEY NOT NULL,data BLOB NOT NULL);PRAGMA user_version=1;").map_err(sql)?;
            let mut k = Zeroizing::new([0u8; 32]);
            OsRng
                .try_fill_bytes(k.as_mut())
                .map_err(|_| "无法初始化系统密钥")?;
            let wrapped = os_wrap(&*k, true)?;
            tx.execute("INSERT INTO envelope(k) VALUES(?)", [&wrapped[..]])
                .map_err(sql)?;
            put(&tx, &k, "desk", &state_bytes(&Workspace::default())?)?;
            tx.commit().map_err(sql)?;
        }
        check_state(&c)?;
        let envelope: Vec<u8> = c
            .query_row("SELECT k FROM envelope", [], |r| r.get(0))
            .map_err(sql)?;
        let unwrapped = os_wrap(&envelope, false)?;
        let key = Zeroizing::new(unwrapped.as_slice().try_into().map_err(|_| "解锁失败")?);
        let state: Workspace =
            serde_json::from_slice(&Zeroizing::new(read_item(&c, &key, "desk")?))
                .map_err(|_| "资料格式不兼容")?;
        state.validate()?;
        for doc in &state.files {
            let ok: bool = c
                .query_row(
                    "SELECT exists(SELECT 1 FROM items WHERE id=?)",
                    [&doc.id],
                    |r| r.get(0),
                )
                .map_err(sql)?;
            if !ok {
                return Err("附件缺失，请从已验证的备份恢复，原库已保留".into());
            }
        }
        Ok(Vault {
            conn: c,
            key,
            state,
        })
    }
    pub fn change<T>(&mut self, f: impl FnOnce(&mut Workspace, &mut Blobs) -> Res<T>) -> Res<T> {
        let mut s = self.state.clone();
        let mut data = vec![];
        let x = f(&mut s, &mut data)?;
        crate::risk::recheck(&mut s);
        s.revision += 1;
        let plain = state_bytes(&s)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql)?;
        let current: Workspace =
            serde_json::from_slice(&Zeroizing::new(read_item(&tx, &self.key, "desk")?))
                .map_err(|_| "索引解析失败")?;
        if current.revision != self.state.revision {
            return Err("另一个窗口已修改记录，请重新打开工作台".into());
        }
        for (id, mut file) in data {
            if id == "desk" || (!id.starts_with("secret:") && s.doc(&id)?.digest != hash(&file)) {
                return Err("附件不匹配".into());
            }
            if file.is_empty() && id.starts_with("secret:") {
                tx.execute("DELETE FROM items WHERE id=?", [&id])
                    .map_err(sql)?;
            } else {
                put(&tx, &self.key, &id, &file)?
            }
            file.zeroize();
        }
        put(&tx, &self.key, "desk", &plain)?;
        tx.commit().map_err(sql)?;
        self.state = s;
        Ok(x)
    }
    pub fn add_file(&mut self, name: &str, bytes: &[u8], label: &str) -> Res<String> {
        self.change(|s, b| s.stage_file(b, name, bytes.to_owned(), label, "", ""))
    }
    pub fn bytes(&self, id: &str) -> Res<Vec<u8>> {
        let d = self.state.doc(id)?;
        let data = read_item(&self.conn, &self.key, id)?;
        if hash(&data) != d.digest || d.size != data.len() as u64 {
            return Err("附件完整性校验失败，已停止".into());
        }
        Ok(data)
    }
    pub fn secret(&self, service: &str) -> Res<Zeroizing<String>> {
        let id = format!("secret:{service}");
        let b: Option<Vec<u8>> = self
            .conn
            .query_row("SELECT data FROM items WHERE id=?", [&id], |r| r.get(0))
            .optional()
            .map_err(sql)?;
        match b {
            None => Ok(Zeroizing::new(String::new())),
            Some(v) => Ok(Zeroizing::new(
                String::from_utf8(dec(&self.key, &id, &v)?).map_err(|_| "凭据损坏")?,
            )),
        }
    }
    pub fn verify_files(&self) -> Res<usize> {
        check_state(&self.conn)?;
        for d in &self.state.files {
            self.bytes(&d.id)?;
        }
        Ok(self.state.files.len())
    }
    pub fn backup(&self, pass: &str) -> Res<Vec<u8>> {
        let mut salt = [0u8; 16];
        OsRng
            .try_fill_bytes(&mut salt)
            .map_err(|_| "无法生成备份盐")?;
        let k = key_from(pass, &salt)?;
        let mut v = b"JDBK0001".to_vec();
        v.extend_from_slice(&salt);
        let size = self.state.files.iter().map(|d| d.size).sum::<u64>();
        if size > 175 * 1024 * 1024 {
            return Err("附件总量超过本版本备份上限 175 MB，已取消写入".into());
        }
        let mut files = vec![];
        for d in &self.state.files {
            files.push((d.id.clone(), B64.encode(self.bytes(&d.id)?)))
        }
        let mut s = self.state.clone();
        s.mailbox.clear();
        s.mail_status.clear();
        s.mail_ok.clear();
        s.provider = Provider::default();
        s.profiles.clear();
        s.search_profile.clear();
        let raw = Zeroizing::new(serde_json::to_vec(&(s, files)).map_err(|_| "无法生成备份")?);
        if raw.len() + 60 > BACKUP_LIMIT {
            return Err("备份过大".into());
        }
        v.extend(enc(&k, "JDBK0001", &raw)?);
        Ok(v)
    }
    pub fn restore(&mut self, mut state: Workspace, docs: Blobs) -> Res<()> {
        state.mode = "review".into();
        state.clear_approvals();
        state.provider = Workspace::default().provider;
        state.profiles.clear();
        state.search_profile.clear();
        state.mailbox.clear();
        state.mail_ok.clear();
        state.mail_status.clear();
        state.revision = self.state.revision + 1;
        for feed in &mut state.feeds {
            feed.active = false;
            feed.state = "恢复后请重新启用".into();
        }
        state.event(
            "",
            "恢复加密备份",
            "已撤销所有待发送授权，渠道需重新连接",
            "",
        );
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql)?;
        tx.execute("DELETE FROM items", []).map_err(sql)?;
        for (id, data) in docs {
            let d = state.doc(&id)?;
            if d.digest != hash(&data) {
                return Err("备份附件校验失败".into());
            }
            put(&tx, &self.key, &id, &data)?
        }
        put(&tx, &self.key, "desk", &state_bytes(&state)?)?;
        for d in &state.files {
            if hash(&read_item(&tx, &self.key, &d.id)?) != d.digest {
                return Err("还原时附件校验失败，已回滚".into());
            }
        }
        check_state(&tx)?;
        tx.commit().map_err(sql)?;
        self.state = state;
        Ok(())
    }
}
impl Workspace {
    pub fn stage_file(
        &mut self,
        b: &mut Blobs,
        name: &str,
        data: Vec<u8>,
        label: &str,
        job: &str,
        text: &str,
    ) -> Res<String> {
        let name = Path::new(name)
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("文件名无效")?;
        text_check(name, 240)?;
        text_check(label, 300)?;
        text_check(text, 12000)?;
        if data.len() > FILE_LIMIT || data.is_empty() {
            return Err("只接受 24 MB 以内的非空简历".into());
        }
        let digest = hash(&data);
        if let Some(f) = self.files.iter().find(|f| f.digest == digest) {
            return Ok(f.id.clone());
        }
        let kind = name.rsplit('.').next().unwrap_or("").to_lowercase();
        if !((kind == "pdf" && data.starts_with(b"%PDF-"))
            || (kind == "docx" && data.starts_with(b"PK\x03\x04")))
        {
            return Err("仅支持 PDF 或 Word DOCX 文件，扩展名要与内容一致".into());
        }
        let id = uid();
        let parent = self.job(job).map(|j| j.doc.clone()).unwrap_or_default();
        self.files.push(Document {
            id: id.clone(),
            name: name.into(),
            kind,
            size: data.len() as u64,
            label: label.into(),
            digest,
            added: now(),
            parent,
            job_id: job.into(),
            text: text.into(),
        });
        b.push((id.clone(), data));
        Ok(id)
    }
}
pub fn decode_backup(bytes: &[u8], pass: &str) -> Res<(Workspace, Blobs)> {
    if bytes.len() < 52 || bytes.len() > BACKUP_LIMIT || !bytes.starts_with(b"JDBK0001") {
        return Err("不是当前版本的加密备份".into());
    }
    let key = key_from(pass, &bytes[8..24])?;
    let contents = Zeroizing::new(dec(&key, "JDBK0001", &bytes[24..])?);
    let (s, files): (Workspace, Vec<(String, String)>) =
        serde_json::from_slice(&contents).map_err(|_| "备份结构异常")?;
    s.validate()?;
    if s.files.len() != files.len() {
        return Err("备份不完整".into());
    }
    let mut out = vec![];
    for (id, b64) in files {
        if uuid::Uuid::parse_str(&id).is_err()
            || out.iter().any(|(name, _): &(String, Vec<u8>)| *name == id)
        {
            return Err("附件索引异常".into());
        }
        let data = B64.decode(b64).map_err(|_| "备份附件解码失败")?;
        let f = s.doc(&id)?;
        if data.len() > FILE_LIMIT || f.size != data.len() as u64 || f.digest != hash(&data) {
            return Err("备份附件校验失败".into());
        }
        out.push((id, data));
    }
    Ok((s, out))
}
