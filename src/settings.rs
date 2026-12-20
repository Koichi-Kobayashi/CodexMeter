// SPDX-License-Identifier: MIT

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows_sys::Win32::{
    Globalization::GetUserDefaultUILanguage, System::Registry::*, UI::WindowsAndMessaging::*,
};
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub jp: bool,
    pub theme: u8,
    pub small: bool,
    pub pin: bool,
    pub pass: bool,
    pub lock: bool,
    pub task: bool,
    pub opacity: u8,
    pub startup: bool,
    pub close_exit: bool,
    pub exact: bool,
    pub clock12: bool,
    pub positions: [[i32; 2]; 2],
    pub root: String,
    pub alerts: bool,
    pub warn: u8,
    pub danger: u8,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            jp: unsafe { GetUserDefaultUILanguage() & 1023 == 17 },
            theme: 0,
            small: false,
            pin: false,
            pass: false,
            lock: false,
            task: false,
            opacity: 100,
            startup: false,
            close_exit: false,
            exact: true,
            clock12: false,
            positions: [[i32::MIN; 2]; 2],
            root: String::new(),
            alerts: true,
            warn: 20,
            danger: 10,
        }
    }
}
pub fn dir() -> PathBuf {
    std::env::var_os("CODEX_METER_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("CodexMeter")
        })
}
pub fn motion() -> bool {
    let mut value = 1i32;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut value).cast(), 0) };
    value != 0
}
impl Config {
    pub fn home(&self) -> PathBuf {
        if self.root.is_empty() {
            crate::codex::home()
        } else {
            PathBuf::from(&self.root)
        }
    }
    pub fn light(&self) -> bool {
        if self.theme != 0 {
            return self.theme == 2;
        }
        let mut data = 0u32;
        let mut len = 4u32;
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                windows_sys::w!(
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
                ),
                windows_sys::w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&raw mut data).cast(),
                &mut len,
            )
        };
        data != 0
    }
    pub fn load() -> Self {
        Self::read(dir().join("settings.toml"))
    }
    pub fn read(path: PathBuf) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> std::io::Result<()> {
        self.write(dir())
    }
    pub fn write(&self, d: PathBuf) -> std::io::Result<()> {
        std::fs::create_dir_all(&d)?;
        // 書き込みに失敗しても直前の設定が残るよう、同じディレクトリで置換する。
        let tmp = d.join("settings.new");
        std::fs::write(
            &tmp,
            toml::to_string_pretty(self).map_err(std::io::Error::other)?,
        )?;
        std::fs::rename(tmp, d.join("settings.toml"))
    }
}
