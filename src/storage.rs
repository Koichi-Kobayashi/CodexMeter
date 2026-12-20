// SPDX-License-Identifier: MIT

use crate::{codex::*, usage::*};
use chrono::{Days, Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::HashSet, path::Path};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub struct Db(pub Connection);
impl Db {
    pub fn open(file: &Path) -> Result<Self> {
        let mut db = Connection::open(file)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;PRAGMA cache_size=-2048;",
        )?;
        let version: i64 = db.query_row("pragma user_version", [], |r| r.get(0))?;
        if version > 1 {
            return Err("unsupported schema".into());
        }
        if version == 0 {
            let tx = db.transaction()?;
            tx.execute_batch("CREATE TABLE files(path TEXT PRIMARY KEY, state TEXT NOT NULL);
 CREATE TABLE events(account TEXT, thread TEXT, at INTEGER, session TEXT,project TEXT,model TEXT,effort TEXT, input INTEGER,cached INTEGER,output INTEGER,reason INTEGER,total INTEGER, PRIMARY KEY(account,thread,at)) WITHOUT ROWID;
 CREATE INDEX by_time ON events(at DESC);
 CREATE INDEX history ON events(account,at);
 CREATE TABLE limits(account TEXT,at INTEGER, kind TEXT,minutes INTEGER,used REAL,reset INTEGER,PRIMARY KEY(account,kind,minutes,at)) WITHOUT ROWID;
 CREATE TABLE sent(account TEXT,minutes INTEGER,reset INTEGER,threshold INTEGER,PRIMARY KEY(account,minutes,reset,threshold)) WITHOUT ROWID;
 PRAGMA user_version=1;")?;
            tx.commit()?;
        }
        Ok(Self(db))
    }
    pub fn import(&mut self, path: &Path) -> Result<usize> {
        let key = path.to_string_lossy();
        let prev: Option<String> = self
            .0
            .query_row(
                "SELECT state FROM files WHERE path=?",
                [key.as_ref()],
                |r| r.get(0),
            )
            .optional()?;
        let c: Cursor = prev
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        let mut batch = vec![];
        let next = tail(path, &c, |e| batch.push(e))?;
        if c.offset == next.offset && c.anchor == next.anchor {
            return Ok(0);
        }
        // 読み取り位置とイベントを同時に確定し、中断後の取りこぼしを防ぐ。
        let tx = self.0.transaction()?;
        let mut changes = 0;
        {
            let mut ev =
                tx.prepare_cached("INSERT OR IGNORE INTO events VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")?;
            let mut lim = tx.prepare_cached("INSERT OR IGNORE INTO limits VALUES(?,?,?,?,?,?)")?;
            for e in batch {
                let [a, b, d, f, g] = e.tokens.unwrap_or_default().0;
                changes += ev.execute(params![
                    e.account, e.thread, e.at, e.session, e.project, e.model, e.effort, a, b, d, f,
                    g
                ])?;
                for (id, w) in e.limits {
                    changes += lim.execute(params![
                        e.account,
                        e.at,
                        id,
                        w.window_minutes,
                        w.used_percent,
                        w.resets_at
                    ])?;
                }
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO files VALUES(?,?)",
            params![key.as_ref(), serde_json::to_string(&next)?],
        )?;
        tx.commit()?;
        Ok(changes)
    }
    pub fn summary(&self, today: NaiveDate) -> Result<Snapshot> {
        let mut s = Snapshot::default();
        let Some(e)=self.0.query_row("SELECT account,thread,at,session,project,model,effort FROM events ORDER BY at DESC LIMIT 1",[],|r|Ok(Event{account:r.get(0)?,thread:r.get(1)?,at:r.get(2)?,session:r.get(3)?,project:r.get(4)?,model:r.get(5)?,effort:r.get(6)?,..Default::default()})).optional()? else{return Ok(s)};
        // primary / secondary の並びに頼らず、識別子と期間で各枠の最新記録を選ぶ。
        for (i, m) in [300, 10080].iter().enumerate() {
            s.windows[i]=self.0.query_row("SELECT at,used,reset FROM limits WHERE account=? AND kind='codex' AND minutes=? ORDER BY at DESC LIMIT 1",params![e.account,m],|r|Ok((r.get(0)?,Limit{used_percent:r.get(1)?,window_minutes:*m,resets_at:r.get(2)?}))).optional()?;
        }
        let mut q=self.0.prepare_cached("SELECT date(at/1000000,'unixepoch','localtime'),sum(input),sum(cached),sum(output),sum(reason),sum(total),count(distinct session) FROM events WHERE account=? AND at>=? AND total>0 GROUP BY 1")?;
        let mut rows = q.query(params![
            e.account,
            (today - Days::new(8))
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp_micros()
        ])?;
        while let Some(r) = rows.next()? {
            let date: NaiveDate = r.get::<_, String>(0)?.parse()?;
            let age = (today - date).num_days();
            if (0..7).contains(&age) {
                s.days[6 - age as usize] = r.get(5)?
            }
            if age == 0 {
                s.today = Tokens([r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?]);
                s.sessions = r.get::<_, i64>(6)? as usize
            }
        }
        s.latest = e;
        Ok(s)
    }
    pub fn report(&self, account: &str, f: &Filter) -> Result<Report> {
        let mut out = Report::default();
        let mut groups = std::collections::BTreeMap::<String, Tokens>::new();
        let mut sessions = HashSet::new();
        // UTCで前後1日を余分に取得し、現地日付で絞り込む。夏時間の切り替え日も対象に含む。
        let from = f
            .from
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_micros()
            - 86400000000;
        let to =
            f.to.and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp_micros()
                + 172800000000;
        let mut q=self.0.prepare_cached("SELECT at,session,project,model,effort,input,cached,output,reason,total FROM events WHERE account=? AND at BETWEEN ? AND ? AND total>0 ORDER BY at")?;
        let mut rows = q.query(params![account, from, to])?;
        while let Some(r) = rows.next()? {
            let at = local(r.get(0)?);
            if !f.includes(at.date_naive()) {
                continue;
            }
            let session: String = r.get(1)?;
            let t = Tokens([r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?]);
            let label = match f.group {
                0 => at.format("%Y-%m-%d %H:00 %z").to_string(),
                1 | 8 => at.format("%Y-%m-%d").to_string(),
                2 => at.format("%G-W%V").to_string(),
                3 => at.format("%Y-%m").to_string(),
                4 => r.get(3)?,
                5 => r.get(4)?,
                6 => r.get(2)?,
                7 => session.clone(),
                _ => String::new(),
            };
            sessions.insert(session);
            out.total.add(t);
            groups.entry(label).or_default().add(t)
        }
        out.count = sessions.len();
        if f.group >= 9 {
            let mut q=self.0.prepare_cached("SELECT at,used,reset FROM limits WHERE account=? AND kind='codex' AND minutes=? AND at BETWEEN ? AND ? ORDER BY at")?;
            let mut rows = q.query(params![
                account,
                if f.group == 9 { 300 } else { 10080 },
                from,
                to
            ])?;
            let mut prev = None;
            while let Some(r) = rows.next()? {
                let at = local(r.get(0)?);
                if !f.includes(at.date_naive()) {
                    continue;
                }
                let v: f64 = r.get(1)?;
                let reset: Option<i64> = r.get(2)?;
                if prev != Some((v, reset)) {
                    out.items.push((
                        at.format("%Y-%m-%d %H:%M:%S").to_string(),
                        v,
                        Tokens::default(),
                    ));
                    prev = Some((v, reset))
                }
            }
        } else {
            out.items = groups
                .into_iter()
                .map(|(k, t)| {
                    (
                        if k.is_empty() { "—".into() } else { k },
                        if f.group == 8 {
                            t.hit().unwrap_or_default()
                        } else {
                            t.0[4] as f64
                        },
                        t,
                    )
                })
                .collect();
            if (4..=7).contains(&f.group) {
                out.items.sort_by(|a, b| b.1.total_cmp(&a.1))
            }
        }
        Ok(out)
    }
    pub fn notices(&self, s: &Snapshot, c: &crate::settings::Config) -> Result<Vec<String>> {
        let mut list = vec![];
        let now = Local::now().timestamp();
        if !c.alerts {
            return Ok(list);
        }
        for (i, w) in s.windows.iter().enumerate() {
            let Some((at, w)) = w else { continue };
            if !w.fresh(at / 1_000_000, now) {
                continue;
            }
            let Some(reset) = w.resets_at else { continue };
            let name = if c.jp {
                ["5時間枠", "週間枠"][i]
            } else {
                ["5h", "Weekly"][i]
            };
            let prev:Option<(i64,f64)>=self.0.query_row("SELECT reset,used FROM limits WHERE account=? AND kind='codex' AND minutes=? AND reset<? ORDER BY at DESC LIMIT 1",params![s.latest.account,w.window_minutes,reset],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
            let mut sent = None;
            for t in [c.warn as i32, c.danger as i32, -1] {
                let ok = if t < 0 {
                    prev.is_some_and(|(old, used)| confirmed(old, used, *at, w))
                } else {
                    w.left() <= f64::from(t)
                };
                if ok
                    && self.0.execute(
                        "INSERT OR IGNORE INTO sent VALUES(?,?,?,?)",
                        params![s.latest.account, w.window_minutes, reset, t],
                    )? > 0
                {
                    sent = Some(if t < 0 {
                        format!(
                            "{} {}",
                            name,
                            if c.jp {
                                "リセット確認"
                            } else {
                                "reset confirmed"
                            }
                        )
                    } else {
                        format!(
                            "{}  {} {:.1}%",
                            name,
                            if c.jp { "残り" } else { "remaining" },
                            w.left()
                        )
                    })
                }
            }
            if let Some(msg) = sent {
                list.push(msg)
            }
        }
        Ok(list)
    }
}
pub fn confirmed(old: i64, used: f64, at: i64, w: &Limit) -> bool {
    w.resets_at.is_some_and(|t| t > old) && at / 1_000_000 >= old && w.used_percent < used
}
