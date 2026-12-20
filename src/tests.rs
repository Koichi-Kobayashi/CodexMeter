// SPDX-License-Identifier: MIT

use super::{codex::*, settings::Config, storage::*, usage::*};
use chrono::{FixedOffset, Local, TimeZone};
use serde_json::json;
use std::{fs, io::Write, path::Path};
fn meta(id: &str) -> String {
    format!(
        "{}\n",
        json!({"timestamp":"2026-01-01T00:00:00Z","type":"session_meta","payload":{"id":id,"creator_account_id":"acct","session_id":"s","cwd":"C:\\Demo"}})
    )
}
fn now() -> chrono::DateTime<Local> {
    Local::now()
        .date_naive()
        .and_hms_opt(12, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .earliest()
        .unwrap()
}
fn tokens(n: i64) -> serde_json::Value {
    json!({"input_tokens":n*8,"cached_input_tokens":n*5,"output_tokens":n*2,"reasoning_output_tokens":n,"total_tokens":n*10})
}
fn event(seq: i64, total: i64, last: i64) -> String {
    format!(
        "{}\n",
        json!({"type":"event_msg","timestamp":(now()+chrono::Duration::milliseconds(seq)).to_rfc3339(),"payload":{"type":"token_count","info":{"total_token_usage":tokens(total),"last_token_usage":tokens(last)},"rate_limits":{"limit_id":"codex","primary":{"window_minutes":10080,"used_percent":41,"resets_at":1900000100},"secondary":{"window_minutes":300,"used_percent":11,"resets_at":1900000100}}}})
    )
}
fn append(p: &Path, s: &str) {
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p)
        .unwrap()
        .write_all(s.as_bytes())
        .unwrap()
}
fn setup() -> (tempfile::TempDir, std::path::PathBuf, Db) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("demo.jsonl");
    let db = Db::open(&d.path().join("db.sqlite")).unwrap();
    (d, p, db)
}
fn sum(db: &Db) -> Snapshot {
    db.summary(now().date_naive()).unwrap()
}
#[test]
fn jsonl_context() {
    let mut c = Cursor::default();
    c.ingest(meta("a").as_bytes()).unwrap();
    c.ingest(br#"{"type":"turn_context","timestamp":"2026-01-01T00:00:00Z","payload":{"model":"demo","effort":"high"}}"#).unwrap();
    let e = c.ingest(event(0, 1, 1).as_bytes()).unwrap().unwrap();
    assert_eq!((e.model, e.effort), ("demo".into(), "high".into()));
    assert_eq!(e.tokens.unwrap().0, [8, 5, 2, 1, 10]);
}
#[test]
fn totals_replay_compaction() {
    let (_d, p, mut db) = setup();
    append(
        &p,
        &(meta("a") + &event(1, 1, 1) + &event(2, 1, 1) + &event(3, 4, 1) + &event(4, 2, 1)),
    );
    db.import(&p).unwrap();
    assert_eq!(sum(&db).today.0, [40, 25, 10, 5, 50]);
}
#[test]
fn resume() {
    let (d, p, mut db) = setup();
    append(&p, &(meta("a") + &event(0, 4, 2)));
    db.import(&p).unwrap();
    drop(db);
    let mut db = Db::open(&d.path().join("db.sqlite")).unwrap();
    append(&p, &(meta("a") + &event(1, 5, 1)));
    db.import(&p).unwrap();
    assert_eq!(sum(&db).today.0[4], 30)
}
#[test]
fn partial_and_append() {
    let (_d, p, mut db) = setup();
    let s = event(1, 2, 2);
    append(&p, &(meta("a") + &s[..42]));
    db.import(&p).unwrap();
    assert_eq!(sum(&db).sessions, 0);
    append(&p, &s[42..]);
    db.import(&p).unwrap();
    assert_eq!(sum(&db).sessions, 1);
    assert_eq!(db.import(&p).unwrap(), 0)
}
#[test]
fn malformed() {
    let (_d, p, mut db) = setup();
    append(&p, &(meta("a") + "{x}\n\n" + &event(0, 1, 1)));
    db.import(&p).unwrap();
    assert_eq!(sum(&db).today.0[4], 10)
}
#[test]
fn truncate() {
    let (_d, p, mut db) = setup();
    append(&p, &(meta("a") + &event(1, 1, 1) + &event(2, 2, 1)));
    db.import(&p).unwrap();
    fs::write(&p, meta("b") + &event(3, 3, 3)).unwrap();
    db.import(&p).unwrap();
    assert_eq!(sum(&db).today.0[4], 50)
}
#[test]
fn moved_and_copied() {
    let (d, p, mut db) = setup();
    append(&p, &(meta("a") + &event(1, 1, 1)));
    db.import(&p).unwrap();
    let q = d.path().join("archived.jsonl");
    fs::rename(p, &q).unwrap();
    db.import(&q).unwrap();
    append(&q, &event(2, 2, 1));
    db.import(&q).unwrap();
    let copy = q.with_extension("copy");
    fs::copy(&q, &copy).unwrap();
    db.import(&copy).unwrap();
    assert_eq!(sum(&db).today.0[4], 20)
}
#[test]
fn periods_not_slot_names() {
    let (_d, p, mut db) = setup();
    append(
        &p,
        &(meta("a")
            + &event(1, 1, 1)
            + &event(2, 1, 1)
                .replace("codex", "premium")
                .replace("11,", "99,")),
    );
    db.import(&p).unwrap();
    assert_eq!(sum(&db).windows.map(|w| w.unwrap().1.left()), [89., 59.])
}
#[test]
fn account_isolation() {
    let (_d, p, mut db) = setup();
    append(
        &p,
        &(meta("a") + &event(1, 2, 2) + &meta("b").replace("acct", "other") + &event(2, 1, 1)),
    );
    db.import(&p).unwrap();
    assert_eq!(sum(&db).today.0[4], 10)
}
#[test]
fn fresh() {
    let w = Limit {
        used_percent: 34.,
        window_minutes: 300,
        resets_at: Some(1200),
    };
    assert!(w.fresh(20, 100));
    assert!(!w.fresh(0, 1000));
    assert!(!w.fresh(1199, 1200));
    assert!(!w.fresh(101, 100))
}
#[test]
fn reset() {
    let w = Limit {
        used_percent: 0.,
        window_minutes: 300,
        resets_at: Some(1200),
    };
    assert!(confirmed(10, 30., 11000000, &w));
    assert!(!confirmed(100, 30., 11000000, &w));
    assert!(!confirmed(10, 0., 11000000, &w))
}
#[test]
fn zone() {
    let t = FixedOffset::east_opt(32400)
        .unwrap()
        .with_ymd_and_hms(2026, 1, 2, 0, 1, 0)
        .unwrap();
    assert_eq!(local(t.timestamp_micros()).with_timezone(t.offset()), t);
    assert_eq!(
        local(t.timestamp_micros())
            .to_utc()
            .format("%F")
            .to_string(),
        "2026-01-01"
    )
}
#[test]
fn cache() {
    assert_eq!(Tokens::default().hit(), None);
    assert_eq!(Tokens([8, 5, 2, 1, 10]).hit(), Some(62.5))
}
#[test]
fn rebuild() {
    let (d, p, mut db) = setup();
    append(&p, &(meta("a") + &event(1, 2, 2)));
    db.import(&p).unwrap();
    let expected = sum(&db);
    drop(db);
    let mut clean = Db::open(&d.path().join("rebuilt.sqlite")).unwrap();
    clean.import(&p).unwrap();
    assert_eq!(sum(&clean).today, expected.today)
}
#[test]
fn settings() {
    let d = tempfile::tempdir().unwrap();
    let c = Config {
        small: true,
        positions: [[1, 2], [-100, 99]],
        ..Default::default()
    };
    c.write(d.path().into()).unwrap();
    let restored = Config::read(d.path().join("settings.toml"));
    assert!(restored.small);
    assert_eq!(restored.positions, c.positions)
}
#[test]
fn bulk() {
    let (_d, p, mut db) = setup();
    let mut s = meta("a");
    for i in 1..=10000 {
        s.push_str(&event(i, i, 1))
    }
    fs::write(&p, &s).unwrap();
    let start = std::time::Instant::now();
    db.import(&p).unwrap();
    println!("{} bytes / {:?}", s.len(), start.elapsed());
    assert_eq!(sum(&db).today.0[4], 100000);
    assert_eq!(db.import(&p).unwrap(), 0)
}
#[test]
fn reports() {
    let (_d, p, mut db) = setup();
    append(
        &p,
        &(meta("a") + &event(1, 2, 2) + &meta("b") + &event(2, 1, 1)),
    );
    db.import(&p).unwrap();
    let s = sum(&db);
    assert_eq!(s.sessions, 1);
    for group in 0..=10 {
        let f = Filter {
            group,
            from: now().date_naive(),
            to: now().date_naive(),
        };
        let r = db.report(&s.latest.account, &f).unwrap();
        assert_eq!(r.total, s.today);
        assert!(!r.items.is_empty())
    }
}
#[test]
fn notification_once() {
    let (_d, _p, db) = setup();
    let mut s = Snapshot::default();
    let now = Local::now().timestamp();
    s.windows[0] = Some((
        now * 1_000_000,
        Limit {
            used_percent: 93.,
            window_minutes: 300,
            resets_at: Some(now + 100),
        },
    ));
    assert_eq!(db.notices(&s, &Config::default()).unwrap().len(), 1);
    assert!(db.notices(&s, &Config::default()).unwrap().is_empty())
}

#[test]
fn grouped_counts_preserve_every_digit() {
    for (n, expected) in [
        (0, "0"),
        (999, "999"),
        (1_000, "1,000"),
        (12_345, "12,345"),
        (123_456, "123,456"),
        (1_280_000, "1,280,000"),
        (i64::MAX, "9,223,372,036,854,775,807"),
        (i64::MIN, "-9,223,372,036,854,775,808"),
    ] {
        assert_eq!(grouped(n), expected);
        assert_eq!(number(n, true), expected);
    }
}

#[test]
fn widget_format_defaults_to_grouping_and_respects_saved_preference() {
    let defaults: Config = toml::from_str("").unwrap();
    assert_eq!(number(1_280_000, defaults.exact), "1,280,000");
    let saved: Config = toml::from_str("exact = false").unwrap();
    assert_eq!(number(1_280_000, saved.exact), "1.28M");
}
