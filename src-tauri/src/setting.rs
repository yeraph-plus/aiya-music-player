//! settings 表读写、系统语言探测与默认配置（状态/命令/事件泵共用）。

use serde_json::Value;

/* 工具：settings 表读写 */

pub(crate) fn setting_get(conn: &rusqlite::Connection, key: &str) -> Option<Value> {
    conn.query_row(
        "SELECT value_json FROM settings WHERE key = ?1",
        [key],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|s| serde_json::from_str(&s).ok())
}

/// 键是否存在（不解析值）。`roots_from_settings` 用它区分"空数组（权威）"
/// 与"键没写过（回落旧键）"——只看 `setting_get` 区分不了这两者。
pub(crate) fn setting_has(conn: &rusqlite::Connection, key: &str) -> bool {
    conn.query_row("SELECT 1 FROM settings WHERE key = ?1", [key], |_| Ok(()))
        .is_ok()
}

pub(crate) fn setting_set(
    conn: &rusqlite::Connection,
    key: &str,
    value: &Value,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value_json) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
        rusqlite::params![key, value.to_string()],
    )?;
    Ok(())
}

/// 系统 UI 语言探测（首启写库用）：主语言 zh（LANGID 主段
/// 0x0004）→ "zh"，其余 → "en"。支持面就这两种，zh-Hant 亦归 "en"（未做）。
#[cfg(windows)]
pub(crate) fn detect_system_language() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    let langid = unsafe { GetUserDefaultUILanguage() };
    if langid & 0x3ff == 0x0004 {
        "zh".to_string()
    } else {
        "en".to_string()
    }
}

#[cfg(not(windows))]
pub(crate) fn detect_system_language() -> String {
    "en".to_string()
}

pub(crate) const DEFAULT_SETTINGS: &str = r#"{
  "theme": "dark",
  "ambient": "aurora",
  "normalizeVolume": false,
  "glEffects": true,
  "bgSpectrum": true,
  "npSpectrum": false,
  "spectrumStyle": "radial",
  "ridgeGlow": "soft",
  "output": { "mode": "shared", "bufferMs": 0, "clock": "auto", "releaseOnPause": true },
  "autoplayOnStart": false,
  "rememberPosition": true,
  "preventSleep": true,
  "closeToTray": false,
  "refreshSeconds": 30,
  "historyDays": 90,
  "shortcuts": {}
}"#;

#[cfg(test)]
mod tests {
    use super::*;
}
