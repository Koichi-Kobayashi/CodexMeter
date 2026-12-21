// SPDX-License-Identifier: MIT

use super::*;
use chrono::{DateTime, Datelike, NaiveDate};
use std::sync::mpsc::Sender;
thread_local! {
 static PANEL:RefCell<Option<Details>>=const{RefCell::new(None)};
 static OPTIONS:RefCell<Option<Preferences>>=const{RefCell::new(None)};
 static FILTER:RefCell<Option<Filter>>=const{RefCell::new(None)};
 static DRAFT:RefCell<Config>=RefCell::new(Config::default());
}
fn names(v: &str) -> ModelRc<SharedString> {
    strings(v.split('|').map(str::to_owned))
}
pub fn update_limits() {
    PANEL.with_borrow(|p|if let Some(d)=p{
 PREF.with_borrow(|c|CURRENT.with_borrow(|s|{
 let jp=c.jp;let now=Local::now().timestamp();
 d.set_limits(strings(s.windows.iter().enumerate().map(|(i,w)|{
 let title=if jp{["5時間","週間"][i]}else{["5 hours","Weekly"][i]};
 let Some((at,w))=w else{return format!("{title}   —   {}",if jp{"取得不可"}else{"Unavailable"})};
 let stamp=local(*at).format(if c.clock12{"%m/%d %I:%M %p"}else{"%m/%d %H:%M"}).to_string();
 let reset=w.resets_at.and_then(|t|DateTime::from_timestamp(t,0)).map(|z|z.with_timezone(&Local).format(if c.clock12{"%m/%d %I:%M %p"}else{"%m/%d %H:%M"}).to_string()).unwrap_or("—".into());
 let state=if w.fresh(at/1_000_000,now){"LIVE"}else if jp{"更新待ち"}else{"Waiting"};
 if jp{format!("{title}    使用 {:.1}%   残り {:.1}%    {state}\nリセット {reset}    取得 {stamp}",w.used_percent,w.left())}else{format!("{title}   {:.1}% used   {:.1}% left    {state}\nReset {reset}    As of {stamp}",w.used_percent,w.left())}
 })));
 }));
 })
}
fn configure_title_bar<T: ComponentHandle + 'static>(d: &T, bar: PanelActions<'_>) {
    let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        include_bytes!(concat!(env!("OUT_DIR"), "/meter.rgba")),
        32,
        32,
    );
    bar.set_app_icon(slint::Image::from_rgba8(pixels));
    let window = d.as_weak();
    bar.on_minimize_panel(move || {
        if let Some(d) = window.upgrade() {
            d.window().set_minimized(true);
        }
    });
    let window = d.as_weak();
    bar.on_close_panel(move || {
        if let Some(d) = window.upgrade() {
            d.window()
                .dispatch_event(slint::platform::WindowEvent::CloseRequested);
        }
    });
}

pub fn details(tx: &Sender<Request>) {
    let c = PREF.with_borrow(Clone::clone);
    PANEL.with_borrow_mut(|p|{
 let d=p.get_or_insert_with(||{
 let d=Details::new().unwrap();configure_title_bar(&d, d.global::<PanelActions>());let weak=d.as_weak();let send=tx.clone();
 d.on_refresh(move||if let Some(d)=weak.upgrade(){
 let now=Local::now().date_naive();
 let (from,to)=match d.get_period(){
 0=>(now,now),1=>(now-Days::new(1),now-Days::new(1)),2=>(now-Days::new(6),now),3=>(now-Days::new(29),now),4=>(now.with_day(1).unwrap(),now),
 _=>{
 let parse=|v:SharedString|NaiveDate::parse_from_str(v.trim(),"%Y-%m-%d").ok();
 if let (Some(a),Some(b))=(parse(d.get_start_date()),parse(d.get_end_date()))&&a<=b{(a,b)}else{
 FILTER.set(None);d.set_entries(ModelRc::default());d.set_graph(Default::default());d.set_summary("".into());d.set_headline("".into());d.set_error("YYYY-MM-DD  →  YYYY-MM-DD".into());return
 }}
 };
 d.set_start_date(from.to_string().into());d.set_end_date(to.to_string().into());d.set_error("".into());
 let filter=Filter{group:d.get_group(),from,to};FILTER.set(Some(filter.clone()));let _=send.send(Request::Query(filter));
 });
 let stop=tx.clone();d.window().on_close_requested(move||{let _=stop.send(Request::Dismiss);FILTER.set(None);slint::CloseRequestResponse::HideWindow});
 d});
 d.global::<Theme>().set_jp(c.jp);d.global::<Theme>().set_light(c.light());d.global::<Theme>().set_motion(settings::motion());
 d.set_ranges(names(if c.jp{"今日|昨日|過去7日|過去30日|今月|任意期間"}else{"Today|Yesterday|7 days|30 days|Month|Custom"}));
 d.set_groups(names(if c.jp{"時間別|日別|週別|月別|モデル|推論レベル|プロジェクト|セッション|キャッシュ率|5時間枠の消費率|週間枠の消費率"}else{"Hourly|Daily|Weekly|Monthly|Model|Effort|Project|Session|Cache hit|5h used|Weekly used"}));
 if d.show().is_ok() {
     d.window().set_minimized(false);
     win::decorate_panel(d.as_weak(), d.get_panel_width());
     d.invoke_refresh();
 }
 });
    update_limits();
}
pub fn report(f: Filter, r: Report) {
    // 期間を切り替えた後に、古いクエリの結果で表示を上書きしない。
    if !FILTER.with_borrow(|x| x.as_ref() == Some(&f)) {
        return;
    }
    PANEL.with_borrow(|p| {
        if let Some(d) = p {
            let c = PREF.with_borrow(Clone::clone);
            let [a, b, e, g, t] = r.total.0;
            let hit = |ts: codex::Tokens| {
                ts.hit()
                    .map(|v| format!("{v:.1}%"))
                    .unwrap_or_else(|| "—".into())
            };
            // 詳細画面はウィジェットの省略設定にかかわらず全桁を表示する。
            d.set_headline(
                format!(
                    "{} tokens    ·    {} {}    ·    {} {}",
                    grouped(t),
                    grouped(r.count as i64),
                    if c.jp { "セッション" } else { "sessions" },
                    if c.jp { "キャッシュ" } else { "cache" },
                    hit(r.total)
                )
                .into(),
            );
            let labels = if c.jp {
                ["入力", "キャッシュ", "非キャッシュ", "出力", "推論"]
            } else {
                ["In", "Cached", "Uncached", "Out", "Reason"]
            };
            let fields = |v: [i64; 5]| {
                labels
                    .iter()
                    .zip(v)
                    .map(|(k, n)| format!("{k} {}", grouped(n)))
                    .collect::<Vec<_>>()
                    .join("   ")
            };
            d.set_summary(fields([a, b, a - b, e, g]).into());
            let values: Vec<_> = r.items.iter().map(|(_, v, _)| *v).collect();
            let max = if f.group >= 8 {
                100.
            } else {
                values.iter().cloned().fold(1., f64::max)
            };
            d.set_graph(art::chart(&values, max, 574, 142, c.light(), false));
            let rows = r
                .items
                .into_iter()
                .map(|(label, v, t)| {
                    let [a, b, e, g, n] = t.0;
                    Row {
                        label: label.into(),
                        fraction: (v / max) as f32,
                        val: match f.group {
                            8 => hit(t),
                            9.. => format!("{v:.1}%"),
                            _ => format!("{} tokens", grouped(n)),
                        }
                        .into(),
                        detail: if f.group >= 9 {
                            if c.jp {
                                "利用済み".into()
                            } else {
                                "Used".into()
                            }
                        } else {
                            fields([a, b, a - b, e, g]).into()
                        },
                    }
                })
                .collect::<Vec<_>>();
            d.set_entries(Rc::new(VecModel::from(rows)).into());
        }
    });
}
fn present(d: &Preferences, c: &Config) {
    let jp = c.jp;
    d.global::<Theme>().set_jp(jp);
    d.global::<Theme>().set_light(c.light());
    d.set_labels(names(if jp{"言語|テーマ|コンパクト|最前面|クリック透過|位置固定|タスクバー|ログオン時に起動|不透明度|閉じる動作|ウィジェットの数値|12時間制|利用枠通知|位置をリセット"}else{"Language|Theme|Compact|Always on top|Click through|Lock position|Taskbar|Start at login|Opacity|On close|Widget numbers|12-hour clock|Alerts|Reset position"}));
    let theme = if jp {
        ["自動", "ダーク", "ライト"]
    } else {
        ["System", "Dark", "Light"]
    };
    let flag = |v| {
        if v {
            "ON".to_string()
        } else {
            "OFF".to_string()
        }
    };
    d.set_values(strings([
        if jp { "日本語" } else { "English" }.to_string(),
        theme[c.theme.min(2) as usize].into(),
        flag(c.small),
        flag(c.pin),
        flag(c.pass),
        flag(c.lock),
        flag(c.task),
        flag(c.startup),
        format!("{}%", c.opacity),
        if c.close_exit {
            if jp { "終了" } else { "Quit" }
        } else if jp {
            "常駐"
        } else {
            "Hide"
        }
        .to_string(),
        if c.exact { "1,234,567" } else { "1.23M" }.into(),
        flag(c.clock12),
        flag(c.alerts),
        if jp { "右下へ" } else { "Reset" }.into(),
    ]));
}
pub fn settings(ui: &Meter, tx: &Sender<Request>) {
    OPTIONS.with_borrow_mut(|slot| {
        let d = slot.get_or_insert_with(|| {
            let d = Preferences::new().unwrap();
            d.set_app_version(env!("CARGO_PKG_VERSION").into());
            configure_title_bar(&d, d.global::<PanelActions>());
            d.global::<Theme>().set_motion(settings::motion());
            let w = d.as_weak();
            d.on_pick(move |i| {
                if let Some(d) = w.upgrade() {
                    DRAFT.with_borrow_mut(|c| {
                        match i {
                            0 => c.jp = !c.jp,
                            1 => c.theme = (c.theme + 1) % 3,
                            2 => c.small = !c.small,
                            3 => c.pin = !c.pin,
                            4 => c.pass = !c.pass && TRAY_OK.get(),
                            5 => c.lock = !c.lock,
                            6 => c.task = !c.task,
                            7 => c.startup = !c.startup,
                            8 => c.opacity = if c.opacity <= 40 { 100 } else { c.opacity - 10 },
                            9 => c.close_exit = !c.close_exit,
                            10 => c.exact = !c.exact,
                            11 => c.clock12 = !c.clock12,
                            12 => c.alerts = !c.alerts,
                            13 => c.positions = [[i32::MIN; 2]; 2],
                            _ => {}
                        }
                        present(&d, c);
                    })
                }
            });
            let w = d.as_weak();
            let main = ui.as_weak();
            let send = tx.clone();
            d.on_save(move || {
                let (Some(d), Some(ui)) = (w.upgrade(), main.upgrade()) else {
                    return;
                };
                let mut c = DRAFT.with_borrow(Clone::clone);
                let old = PREF.with_borrow(Clone::clone);
                c.warn = d.get_warn().trim().parse().unwrap_or(0);
                c.danger = d.get_danger().trim().parse().unwrap_or(0);
                if c.warn > 100 || c.danger == 0 || c.warn <= c.danger {
                    d.set_error("100 ≥ Warning > Critical ≥ 1".into());
                    return;
                }
                c.root = d.get_root_path().trim().to_owned();
                if !c.root.is_empty()
                    && (!c.home().is_absolute() || !c.home().join("sessions").is_dir())
                {
                    d.set_error(
                        if c.jp {
                            "sessions のある絶対パスを指定してください"
                        } else {
                            "Choose an absolute path containing sessions"
                        }
                        .into(),
                    );
                    return;
                }
                if old.startup != c.startup && !win::startup(c.startup) {
                    d.set_error("Windows Run key error".into());
                    return;
                }
                let Some(h) = win::hwnd(&ui) else { return };
                if !TRAY_OK.get() {
                    c.task = true;
                    c.pass = false;
                    c.close_exit = true
                }
                theme(&ui, &c);
                win::style(h, &c);
                win::place(h, &mut c, true);
                if c.save().is_err() {
                    d.set_error("settings.toml error".into());
                    return;
                }
                PREF.set(c.clone());
                if c.root != old.root {
                    CURRENT.set(Snapshot::default())
                }
                CURRENT.with_borrow(|s| render(&ui, s));
                if c.root != old.root
                    || c.alerts != old.alerts
                    || c.warn != old.warn
                    || c.danger != old.danger
                    || c.jp != old.jp
                {
                    let _ = send.send(Request::Settings(c));
                }
                let _ = d.hide();
            });
            d
        });
        // 最小化からの復帰では編集中の値を維持する。
        if d.window().is_visible() {
            d.window().set_minimized(false);
            return;
        }
        let c = PREF.with_borrow(Clone::clone);
        present(d, &c);
        d.set_warn(c.warn.to_string().into());
        d.set_danger(c.danger.to_string().into());
        d.set_root_path(c.root.clone().into());
        d.set_error("".into());
        DRAFT.set(c);
        if d.show().is_ok() {
            d.window().set_minimized(false);
            win::decorate_panel(d.as_weak(), d.get_panel_width());
        }
    });
}
