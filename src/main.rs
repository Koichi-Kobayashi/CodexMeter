// SPDX-License-Identifier: MIT

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod art;
mod codex;
mod panels;
mod platform;
mod settings;
mod storage;
mod usage;
use chrono::{Days, Local};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{cell::RefCell, rc::Rc, time::Duration};
use usage::*;
slint::include_modules!();

fn strings(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    Rc::new(VecModel::from(
        v.into_iter().map(SharedString::from).collect::<Vec<_>>(),
    ))
    .into()
}
fn gauges(ui: &Meter, s: &Snapshot) {
    let now = Local::now().timestamp();
    let jp = ui.global::<Theme>().get_jp();
    let mut live = true;
    let gs: Vec<_> = s
        .windows
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let label = if jp {
                ["5時間枠", "週間枠"][i]
            } else {
                ["5 hours", "Weekly"][i]
            };
            let fresh = p
                .as_ref()
                .is_some_and(|(at, w)| w.fresh(*at / 1_000_000, now));
            live &= fresh;
            let mut left = 0.;
            let (percent, until) = match p {
                Some((_, w)) if fresh => {
                    left = w.left();
                    (
                        format!("{}", (left * 10.).round() / 10.),
                        duration(w.resets_at.unwrap() - now, jp),
                    )
                }
                Some(_) => ((if jp { "更新待ち" } else { "Waiting" }).into(), "—".into()),
                None => ((if jp { "取得不可" } else { "No data" }).into(), "—".into()),
            };
            Gauge {
                label: label.into(),
                percent: percent.into(),
                until: until.into(),
                valid: fresh,
                value: left as f32,
                warn: fresh && left <= 20.,
            }
        })
        .collect();
    ui.set_live(live && !s.degraded);
    ui.set_status(
        if ui.get_live() {
            "LIVE"
        } else if jp {
            "待機中"
        } else {
            "WAIT"
        }
        .into(),
    );
    // 秒ごとの更新でもモデルを維持し、変化した枠だけを再描画する。
    let model = ui.get_gauges();
    if model.row_count() == 2 {
        for (i, g) in gs.into_iter().enumerate() {
            if model.row_data(i).as_ref() != Some(&g) {
                model.set_row_data(i, g)
            }
        }
    } else {
        ui.set_gauges(Rc::new(VecModel::from(gs)).into());
    }
}
fn render(ui: &Meter, s: &Snapshot) {
    let jp = ui.global::<Theme>().get_jp();
    let light = ui.global::<Theme>().get_light();
    let exact = PREF.with_borrow(|c| c.exact);
    let [a, _, b, c, d] = s.today.0;
    let fmt = |x| {
        if s.latest.at > 0 {
            number(x, exact)
        } else {
            "—".into()
        }
    };
    ui.set_total(
        if s.latest.at > 0 {
            fmt(d)
        } else {
            "—".into()
        }
        .into(),
    );
    ui.set_stats(strings([
        fmt(a),
        fmt(b),
        fmt(c),
        s.today
            .hit()
            .map(|r| format!("{r:.1}%"))
            .unwrap_or("—".into()),
        fmt(s.sessions as i64),
    ]));
    let yesterday = s.days[5];
    ui.set_change(
        if yesterday == 0 {
            "—".into()
        } else {
            let r = (d as f64 / yesterday as f64 - 1.) * 100.;
            format!(
                "{} {r:+.0}%  {}",
                if r < 0. { "▼" } else { "▲" },
                if jp { "(前日比)" } else { "vs. yesterday" }
            )
        }
        .into(),
    );
    let fallback = |x: &str| {
        if x.is_empty() {
            "—".to_string()
        } else {
            x.into()
        }
    };
    let e = &s.latest;
    ui.set_project(fallback(e.project.rsplit(['\\', '/']).next().unwrap_or("")).into());
    ui.set_model(format!("{} / {}", fallback(&e.model), fallback(&e.effort)).into());
    ui.set_updated(
        if e.at > 0 {
            format!(
                "{}   {}",
                if jp { "最終更新" } else { "Updated" },
                local(e.at).format(if PREF.with_borrow(|c| c.clock12) {
                    "%Y-%m-%d  %I:%M:%S %p"
                } else {
                    "%Y-%m-%d  %H:%M:%S"
                })
            )
        } else {
            if jp { "取得不可" } else { "No data" }.into()
        }
        .into(),
    );
    let today = Local::now().date_naive();
    ui.set_days(strings(
        (0..7)
            .rev()
            .map(|i| (today - Days::new(i)).format("%m/%d").to_string()),
    ));
    ui.set_hints(strings(s.days.iter().enumerate().map(|(i, v)| {
        format!(
            "{}   {} tokens",
            (today - Days::new(6 - i as u64)).format("%m/%d"),
            grouped(*v)
        )
    })));
    let peak = *s.days.iter().max().unwrap_or(&0) as f64;
    let unit = 10f64.powf((peak.max(4.) / 4.).log10().floor());
    let max = (peak.max(4.) / 4. / unit).ceil() * unit * 4.;
    // 軸は幅が限られるため常に短縮し、正確な値はホバー時に表示する。
    ui.set_ticks(strings(
        (0..=4)
            .rev()
            .map(|n| number((n as f64 * max / 4.) as i64, false)),
    ));
    ui.set_chart(art::chart(
        &s.days.map(|v| v as f64),
        max,
        260,
        75,
        light,
        false,
    ));

    ui.set_mini_chart(art::chart(
        &s.days.map(|v| v as f64),
        max,
        88,
        48,
        light,
        true,
    ));
    gauges(ui, s);
}
use platform as win;
use settings::Config;
thread_local! {
 static CURRENT:RefCell<Snapshot>=RefCell::new(Snapshot::default());
 static PREF:RefCell<Config>=RefCell::new(Config::load());
 static TRAY_OK:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
fn fade(ui: &Meter) {
    thread_local! {static FADE:RefCell<slint::Timer>=Default::default();}
    let weak = ui.as_weak();
    let start = std::time::Instant::now();
    ui.set_reveal(0.6);
    FADE.with_borrow(|t| {
        t.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(16),
            move || {
                let v = (start.elapsed().as_secs_f32() * 3.5 + 0.6).min(1.);
                if let Some(ui) = weak.upgrade() {
                    ui.set_reveal(v);
                }
                if v >= 1. {
                    FADE.with_borrow(|t| t.stop());
                }
            },
        )
    });
}
fn theme(ui: &Meter, c: &Config) {
    ui.global::<Theme>().set_jp(c.jp);
    ui.global::<Theme>().set_light(c.light());
    ui.global::<Theme>().set_motion(settings::motion());
    ui.set_small(c.small);
    ui.set_pin(c.pin);
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if !win::unique() {
        return Ok(());
    }
    let ui = Meter::new()?;
    ui.global::<Theme>()
        .on_dial(|idx, v, light| art::ring(idx as usize, v as f64, light));
    theme(&ui, &PREF.with_borrow(Clone::clone));
    ui.show()?;
    let w = ui.as_weak();
    slint::Timer::single_shot(Duration::ZERO, move || attach(w));
    slint::run_event_loop()?;
    if let Some(h) = win::hwnd(&ui) {
        win::remove(h);
    }
    PREF.with_borrow(|c| {
        let _ = c.save();
    });
    Ok(())
}
fn attach(weak: slint::Weak<Meter>) {
    let Some(ui) = weak.upgrade() else { return };
    let mut c = PREF.with_borrow(Clone::clone);
    let Some(h) = win::hwnd(&ui) else {
        slint::Timer::single_shot(Duration::from_millis(10), move || attach(weak));
        return;
    };
    let tray = win::install(&ui);
    TRAY_OK.set(tray);
    if !tray {
        c.pass = false;
        c.task = true;
        c.close_exit = true
    }
    win::style(h, &c);
    win::place(h, &mut c, true);
    PREF.set(c.clone());
    let weak = ui.as_weak();
    let force = start(c.clone(), move |reply| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let (s, notes) = match reply {
                Reply::Main(s, n) => (*s, n),
                Reply::Error => {
                    ui.set_status("ERROR".into());
                    return;
                }
                Reply::Details(f, r) => {
                    panels::report(f, r);
                    return;
                }
            };
            if !notes.is_empty()
                && let Some(h) = win::hwnd(&ui)
            {
                win::alert(h, &notes.join("\n"));
            }
            render(&ui, &s);
            CURRENT.set(s);
            panels::update_limits();
        });
    });
    let weak = ui.as_weak();
    ui.on_action(move |a| {
        let Some(ui) = weak.upgrade() else { return };
        let mut c = PREF.with_borrow(Clone::clone);
        match a {
            1 => {
                if !c.lock {
                    win::drag(h)
                }
                return;
            }
            2 | 14 => {
                panels::settings(&ui, &force);
                return;
            }
            7 => {
                panels::details(&force);
                return;
            }
            21 => {
                win::menu(h, &c);
                return;
            }
            3 => {
                win::place(h, &mut c, false);
                c.small = !c.small;
                ui.set_small(c.small);
                if settings::motion() {
                    fade(&ui);
                }
                win::place(h, &mut c, true);
                win::show(h, true);
            }
            4 | 5 if TRAY_OK.get() && (a == 4 || !c.close_exit) => {
                win::show(h, false);
                return;
            }
            4 | 5 | 19 => {
                let _ = slint::quit_event_loop();
                return;
            }
            6 => c.pin = !c.pin,
            8 => {
                let _ = force.send(Request::Refresh);
                return;
            }
            9 => {
                win::show(h, !win::visible(h));
                return;
            }
            10 => {
                win::show(h, true);
                return;
            }
            11 => win::place(h, &mut c, false),
            12 => {
                theme(&ui, &c);
                CURRENT.with_borrow(|s| render(&ui, s));
                return;
            }
            13 => win::place(h, &mut c, true),
            15 => c.pass = !c.pass && TRAY_OK.get(),
            16 => c.lock = !c.lock,
            17 => {
                c.positions[c.small as usize] = [i32::MIN; 2];
                win::place(h, &mut c, true);
                win::show(h, true)
            }
            18 => c.task = !c.task,
            20 => {
                TRAY_OK.set(win::install(&ui));
                if !TRAY_OK.get() {
                    c.pass = false;
                    c.task = true;
                    win::show(h, true)
                }
            }
            _ => return,
        }
        theme(&ui, &c);
        win::style(h, &c);
        let _ = c.save();
        PREF.set(c);
    });
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = weak.upgrade() {
            ui.invoke_action(5)
        }
        slint::CloseRequestResponse::KeepWindowShown
    });
    let timer = slint::Timer::default();
    let weak = ui.as_weak();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(1),
        move || {
            if win::visible(h)
                && let Some(ui) = weak.upgrade()
            {
                CURRENT.with_borrow(|s| gauges(&ui, s))
            }
        },
    );
    thread_local! {static TIMER:RefCell<slint::Timer>=Default::default();}
    TIMER.set(timer);
}

#[cfg(test)]
mod tests;
