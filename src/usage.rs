// SPDX-License-Identifier: MIT

use crate::codex::*;
use chrono::{DateTime, Local, NaiveDate};

#[derive(Clone, Default)]
pub struct Snapshot {
    pub today: Tokens,
    pub sessions: usize,
    pub days: [i64; 7],
    pub latest: Event,
    pub windows: [Option<(i64, Limit)>; 2],
    pub degraded: bool,
}
pub fn local(at: i64) -> DateTime<Local> {
    DateTime::from_timestamp_micros(at)
        .unwrap_or_default()
        .with_timezone(&Local)
}
/// 整数のまま3桁ずつ区切る。大きな累計でも浮動小数点への変換による丸めを避ける。
pub fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut result = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        result.push('-');
    }
    for (i, digit) in digits.bytes().enumerate() {
        if i != 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(char::from(digit));
    }
    result
}

pub fn number(n: i64, exact: bool) -> String {
    if exact {
        return grouped(n);
    }
    for (d, s) in [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")] {
        if n >= d {
            let x = n as f64 / d as f64;
            let precision = if x >= 100. {
                0
            } else if x >= 10. {
                1
            } else {
                2
            };
            return format!("{x:.precision$}{s}");
        }
    }
    n.to_string()
}
pub fn duration(seconds: i64, jp: bool) -> String {
    let (d, h, m, s) = (
        seconds / 86400,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
    );
    if d > 0 {
        format!("{d}{}{h:02}:{m:02}", if jp { "日 " } else { "d " })
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}
use crate::{
    settings::{self, Config},
    storage::Db,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{self, Sender},
    time::{Duration, Instant},
};
#[derive(Clone, PartialEq)]
pub struct Filter {
    pub group: i32,
    pub from: NaiveDate,
    pub to: NaiveDate,
}
impl Filter {
    pub fn includes(&self, date: NaiveDate) -> bool {
        date >= self.from && date <= self.to
    }
}
#[derive(Default)]
pub struct Report {
    pub total: Tokens,
    pub count: usize,
    pub items: Vec<(String, f64, Tokens)>,
}
pub enum Request {
    Change(Vec<PathBuf>),
    Refresh,
    Query(Filter),
    Settings(Config),
    Dismiss,
}
pub enum Reply {
    Main(Box<Snapshot>, Vec<String>),
    Details(Filter, Report),
    Error,
}
pub fn start(mut config: Config, send: impl Fn(Reply) + Send + 'static) -> Sender<Request> {
    use notify::Watcher;
    let (tx, rx) = mpsc::channel();
    let wake = tx.clone();
    std::thread::spawn(move || {
        // 詳細画面を閉じたら履歴クエリを止め、常駐表示に必要な集計だけを続ける。
        let mut filter = None;
        'open: loop {
            let root = config.home();
            let d = settings::dir();
            let _ = std::fs::create_dir_all(&d);
            let Ok(mut db) = Db::open(&d.join(format!("meter-{:016x}.sqlite", hash(&root)))) else {
                send(Reply::Error);
                return;
            };
            let wake = wake.clone();
            let mut watch = notify::recommended_watcher(move |r: notify::Result<notify::Event>| {
                let _ = wake.send(match r {
                    Ok(e) => Request::Change(e.paths),
                    Err(_) => Request::Refresh,
                });
            })
            .ok();
            let mut watched = std::collections::HashSet::new();
            let mut known = HashMap::new();
            let mut dirty = true;
            let mut day = Local::now().date_naive();
            let mut next = Instant::now();
            let mut changed = vec![];
            let mut query = false;
            let mut account = String::new();
            loop {
                // 監視通知の取りこぼしを補う。再走査でも未変更ファイルの中身は読まない。
                let full = Instant::now() >= next;
                if full {
                    if let Some(w) = &mut watch {
                        for name in ["sessions", "archived_sessions"] {
                            let p = root.join(name);
                            if !p.exists() {
                                watched.remove(&p);
                                continue;
                            }
                            if !watched.contains(&p)
                                && w.watch(&p, notify::RecursiveMode::Recursive).is_ok()
                            {
                                watched.insert(p);
                            }
                        }
                    }
                    changed = files(&root);
                    next = Instant::now()
                        + Duration::from_secs(if watched.is_empty() { 3 } else { 30 });
                }
                let mut failed = false;
                changed.sort_unstable();
                changed.dedup();
                for p in changed.drain(..) {
                    if !p.extension().is_some_and(|e| e == "jsonl")
                        || !(p.starts_with(root.join("sessions"))
                            || p.starts_with(root.join("archived_sessions")))
                    {
                        continue;
                    }
                    let Ok(m) = p.symlink_metadata() else {
                        continue;
                    };
                    if !m.is_file() {
                        continue;
                    }
                    let stamp = (m.len(), m.modified().ok());
                    if full && known.get(&p) == Some(&stamp) {
                        continue;
                    }
                    match db.import(&p) {
                        Ok(n) => {
                            dirty |= n > 0;
                            known.insert(p, stamp);
                        }
                        Err(_) => {
                            failed = true;
                            known.remove(&p);
                            next = Instant::now() + Duration::from_secs(2);
                        }
                    }
                }
                let today = Local::now().date_naive();
                if day != today {
                    day = today;
                    dirty = true
                }
                if dirty || failed {
                    match db.summary(day) {
                        Ok(mut s) => {
                            s.degraded = failed;
                            account = s.latest.account.clone();
                            let notes = db.notices(&s, &config).unwrap_or_default();
                            send(Reply::Main(Box::new(s), notes));
                            query = true;
                            dirty = failed;
                        }
                        Err(_) => send(Reply::Error),
                    }
                }
                if query && let Some(f) = &filter {
                    match db.report(&account, f) {
                        Ok(r) => send(Reply::Details(f.clone(), r)),
                        Err(_) => send(Reply::Error),
                    }
                }
                query = false;
                let Ok(first) = rx.recv_timeout(next.saturating_duration_since(Instant::now()))
                else {
                    continue;
                };
                if matches!(first, Request::Change(_)) {
                    std::thread::sleep(Duration::from_millis(75))
                }
                let mut reopen = false;
                for msg in std::iter::once(first).chain(rx.try_iter()) {
                    match msg {
                        Request::Refresh => {
                            next = Instant::now();
                            dirty = true;
                            known.clear()
                        }
                        Request::Change(ps) => changed.extend(ps),
                        Request::Settings(c) => {
                            reopen |= config.home() != c.home();
                            config = c;
                            dirty = true
                        }
                        Request::Query(f) => {
                            filter = Some(f);
                            query = true
                        }
                        Request::Dismiss => filter = None,
                    }
                }
                if reopen {
                    continue 'open;
                }
            }
        }
    });
    tx
}
