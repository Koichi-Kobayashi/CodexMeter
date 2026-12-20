// SPDX-License-Identifier: MIT

use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// 入力、キャッシュ済み入力、出力、推論、合計の順。キャッシュと推論はそれぞれ入力と出力の内数。
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Fields")]
pub struct Tokens(pub [i64; 5]);
#[derive(Deserialize)]
struct Fields {
    input_tokens: i64,
    cached_input_tokens: i64,
    output_tokens: i64,
    reasoning_output_tokens: i64,
    total_tokens: i64,
}
impl From<Fields> for Tokens {
    fn from(f: Fields) -> Self {
        Self([
            f.input_tokens,
            f.cached_input_tokens,
            f.output_tokens,
            f.reasoning_output_tokens,
            f.total_tokens,
        ])
    }
}
impl Tokens {
    pub fn hit(self) -> Option<f64> {
        (self.0[0] > 0).then(|| self.0[1] as f64 * 100. / self.0[0] as f64)
    }
    fn valid(self) -> bool {
        self.0.iter().all(|i| *i >= 0) && self.0[1] <= self.0[0] && self.0[3] <= self.0[2]
    }
    pub fn add(&mut self, b: Self) {
        for (x, y) in self.0.iter_mut().zip(b.0) {
            *x = x.saturating_add(y)
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cursor {
    pub offset: u64,
    pub anchor: u64,
    pub thread: String,
    pub session: String,
    pub account: String,
    pub project: String,
    pub model: String,
    pub effort: String,
    previous: Option<[i64; 5]>,
    pub errors: u64,
}
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Limit {
    pub used_percent: f64,
    pub window_minutes: i64,
    pub resets_at: Option<i64>,
}
impl Limit {
    pub fn fresh(&self, at: i64, now: i64) -> bool {
        (0..=900).contains(&(now - at)) && self.resets_at.is_some_and(|t| t > now)
    }
    pub fn left(&self) -> f64 {
        100. - self.used_percent
    }
}
#[derive(Debug, Clone, Default)]
pub struct Event {
    pub at: i64,
    pub thread: String,
    pub session: String,
    pub account: String,
    pub project: String,
    pub model: String,
    pub effort: String,
    pub tokens: Option<Tokens>,
    pub limits: Vec<(String, Limit)>,
}
#[derive(Deserialize)]
struct Line<'a> {
    timestamp: &'a str,
    r#type: &'a str,
    #[serde(borrow)]
    payload: &'a RawValue,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Meta {
    session_id: Option<String>,
    id: Option<String>,
    creator_account_id: Option<String>,
    creator_user_id: Option<String>,
    cwd: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    reasoning_effort: Option<String>,
}
#[derive(Deserialize)]
struct Count<'a> {
    r#type: &'a str,
    #[serde(borrow)]
    info: Option<&'a RawValue>,
    #[serde(borrow)]
    rate_limits: Option<&'a RawValue>,
}
#[derive(Deserialize)]
struct Info {
    total_token_usage: Option<Tokens>,
    last_token_usage: Option<Tokens>,
}
#[derive(Deserialize)]
struct Rates<'a> {
    limit_id: Option<String>,
    #[serde(borrow)]
    primary: Option<&'a RawValue>,
    #[serde(borrow)]
    secondary: Option<&'a RawValue>,
}
pub fn hash(x: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}
impl Cursor {
    /// 同一スレッドで累計が繰り返されても、未集計の増分だけを返す。
    fn delta(&mut self, i: Info) -> Option<Tokens> {
        let last = i.last_token_usage.filter(|t| t.valid());
        let Some(current) = i.total_token_usage.filter(|t| t.valid()) else {
            // 差分だけの行を計上したら基準も進め、次の累計との差に二重に含めない。
            if let Some(t) = last
                && let Some(p) = &mut self.previous
            {
                for (x, y) in p.iter_mut().zip(t.0) {
                    *x = x.saturating_add(y)
                }
            }
            return last;
        };
        let prev = self.previous.replace(current.0);
        let Some(prev) = prev else {
            // 再開時の最初の累計には、ログ開始前の利用分が含まれることがある。
            return last.or(Some(current));
        };
        if current.0 == prev {
            return None;
        }
        let diff = Tokens(std::array::from_fn(|n| current.0[n] - prev[n]));
        // カウンターが巻き戻った場合は、記録された直近の使用量だけを採用する。
        if diff.valid() { Some(diff) } else { last }
    }
    pub fn ingest(&mut self, line: &[u8]) -> serde_json::Result<Option<Event>> {
        let l: Line = serde_json::from_slice(line)?;
        match l.r#type {
            "session_meta" | "turn_context" => {
                let p: Meta = serde_json::from_str(l.payload.get())?;
                if l.r#type == "session_meta" {
                    let thread = p.id.or_else(|| p.session_id.clone()).unwrap_or_default();
                    if self.thread != thread {
                        self.previous = None;
                        self.model.clear();
                        self.effort.clear();
                        self.project.clear()
                    }
                    self.thread = thread;
                    // 子スレッドは親とセッションIDを共有するが、累計カウンターは別々。
                    self.session = p.session_id.unwrap_or_else(|| self.thread.clone());
                    self.account = match p.creator_account_id {
                        Some(a) if !a.is_empty() => {
                            format!("{:016x}", hash((a, p.creator_user_id)))
                        }
                        _ => format!("?{}", self.thread),
                    };
                } else {
                    self.model = p.model.unwrap_or_default();
                    self.effort = p.effort.or(p.reasoning_effort).unwrap_or_default();
                }
                if let Some(cwd) = p.cwd {
                    self.project = cwd
                }
            }
            "event_msg" if !self.thread.is_empty() => {
                let p: Count = serde_json::from_str(l.payload.get())?;
                if p.r#type != "token_count" {
                    return Ok(None);
                }
                let Ok(ts) = DateTime::parse_from_rfc3339(l.timestamp) else {
                    return Ok(None);
                };
                let mut e = Event {
                    at: ts.timestamp_micros(),
                    thread: self.thread.clone(),
                    session: self.session.clone(),
                    account: self.account.clone(),
                    project: self.project.clone(),
                    model: self.model.clone(),
                    effort: self.effort.clone(),
                    ..Event::default()
                };
                if let Some(i) = p.info.and_then(|v| serde_json::from_str(v.get()).ok()) {
                    e.tokens = self.delta(i).filter(|v| v.0[4] > 0)
                }
                if let Some(r) = p
                    .rate_limits
                    .and_then(|v| serde_json::from_str::<Rates>(v.get()).ok())
                    && let Some(id) = r.limit_id.filter(|id| !id.is_empty())
                {
                    for val in [r.primary, r.secondary].into_iter().flatten() {
                        if let Ok(w) = serde_json::from_str::<Limit>(val.get())
                            && w.window_minutes > 0
                            && (0.0..=100.).contains(&w.used_percent)
                        {
                            e.limits.push((id.clone(), w))
                        }
                    }
                }
                return Ok(Some(e));
            }
            _ => {}
        }
        Ok(None)
    }
}

/// 切り詰め後に元の長さを超えて追記された場合も、読み取り位置直前のデータで検出する。
fn anchor(f: &mut File, offset: u64) -> io::Result<u64> {
    let mut b = [0u8; 96];
    let n = offset.min(96) as usize;
    f.seek(SeekFrom::Start(offset - n as u64))?;
    f.read_exact(&mut b[..n])?;
    Ok(hash(&b[..n]))
}
pub fn tail(path: &Path, prev: &Cursor, mut emit: impl FnMut(Event)) -> io::Result<Cursor> {
    let mut f = File::open(path)?;
    let mut c = prev.clone();
    if f.metadata()?.len() < c.offset || (c.offset > 0 && anchor(&mut f, c.offset)? != c.anchor) {
        c = Cursor::default()
    }
    f.seek(SeekFrom::Start(c.offset))?;
    let mut rd = BufReader::with_capacity(64 * 1024, f);
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = rd.read_until(b'\n', &mut line)?;
        // 書きかけの最終行は次回も先頭から読めるよう、改行を確認してから位置を進める。
        if n == 0 || line.last() != Some(&b'\n') {
            break;
        }
        c.offset += n as u64;
        match c.ingest(&line) {
            Ok(Some(event)) => emit(event),
            Err(_) => c.errors += 1,
            _ => {}
        }
        if line.capacity() > 1024 * 1024 {
            line = Vec::new()
        }
    }
    c.anchor = anchor(rd.get_mut(), c.offset)?;
    Ok(c)
}
pub fn home() -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".codex")
        })
}
pub fn files(root: &Path) -> Vec<PathBuf> {
    fn walk(p: &Path, out: &mut Vec<PathBuf>) {
        let Ok(dir) = p.read_dir() else { return };
        for entry in dir.flatten() {
            let Ok(t) = entry.file_type() else { continue };
            let path = entry.path();
            if t.is_dir() {
                walk(&path, out)
            } else if t.is_file() && path.extension().is_some_and(|e| e == "jsonl") {
                out.push(path)
            }
        }
    }
    let mut out = vec![];
    for name in ["sessions", "archived_sessions"] {
        walk(&root.join(name), &mut out)
    }
    out
}
