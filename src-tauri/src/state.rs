//! 桌面壳的应用状态：`AppState` 与跨域共享常量。
//!
//! 命令面本体在 `commands/` 各域文件，`lib.rs` 只留装配面（builder /
//! generate_handler / 事件泵）；领域业务在 crates/。

use std::path::PathBuf;

use tauri::AppHandle;

use crate::dto;
use crate::{paths, refresh, sidecar, smtc, tray};
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/* 时间小工具 */

pub(crate) fn now_ms_u64() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// 秒级时间戳（DB 里的 created_at / updated_at / played_at 都是 UTC 秒）
pub(crate) fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

/* 应用状态 */

/// 引擎回报的输出状态快照。
///
/// 与 `OutputConfig`（用户请求）分开存：用户要"独占 50ms 轮询"，设备可能给出
/// "共享 200ms 事件"甚至"独占但一帧都不消费"，这三种状态对用户的含义完全不同。
#[derive(Debug, Clone, Default)]
pub(crate) struct AudioStateSnapshot {
    pub(crate) requested: String,
    pub(crate) mode: String,
    pub(crate) clock: String,
    pub(crate) buffer_ms: u32,
    pub(crate) format: String,
    /// 降级/回落/自愈的原因（空 = 完全按请求生效）
    pub(crate) reason: String,
}

pub struct AppState {
    pub(crate) db: Mutex<aiya_data::DbHandle>,
    pub(crate) db_path: PathBuf,
    /// 封面缓存根：<app_data>/cache/artwork（originals/ + thumbs/）
    pub(crate) artwork_dir: PathBuf,
    /// 歌词缓存根：<app_data>/cache/lyrics（docs/81：在线下载的 .lrc 落这里，
    /// 文件名 = <track_id>.lrc；与封面同走 data_root，便携判定自动成立）
    pub(crate) lyrics_dir: PathBuf,
    /// 播放状态机（C2：唯一真源）
    pub(crate) player: Mutex<aiya_player::PlayerActor>,
    /// 音频 sidecar（C3：独立进程 + 命名管道，崩溃隔离）
    pub(crate) engine: Mutex<sidecar::SidecarHandle>,
    /// 扫描互斥标志；Arc 是为了扫描线程与命令面共享同一份标志
    pub(crate) scanning: Arc<AtomicBool>,
    /// 扫描取消请求（library_scan_cancel 置位，扫描循环轮询后自行收尾）
    pub(crate) scan_cancel: Arc<AtomicBool>,
    /// 最近一次刷新结果（诊断区读）
    pub(crate) last_refresh: Mutex<Option<dto::RefreshSnapshot>>,
    /// 叫醒定时线程的把手（窗口聚焦 / 设置变更）
    pub(crate) refresh_wake: Mutex<Option<std::sync::mpsc::SyncSender<refresh::Wake>>>,
    /// 队列状态行上次落库时间（毫秒，事件泵 5s 节流用）
    pub(crate) last_persist_ms: std::sync::atomic::AtomicU64,
    /// SMTC 通道（smtc::spawn 成功才有）；emit_player_state 处推送
    pub(crate) smtc_tx: Mutex<Option<std::sync::mpsc::Sender<smtc::SmtcUpdate>>>,
    /// 上次推给 SMTC 的曲目 id（换曲才重发 metadata + 查封面）
    pub(crate) smtc_track_id: Mutex<String>,
    /// 托盘是否创建成功。给关窗逻辑用：托盘不在时"关闭到托盘"不能隐藏
    /// 窗口——藏了就没有唤回的入口（退出是唯一出路，用户得自己重启）。
    /// 健康检查本身不做指示器：正常静默，失败走 ApiError::record_background。
    pub(crate) tray_ready: AtomicBool,
    /// 已建好的托盘菜单句柄（建托盘失败时为空）。
    pub(crate) tray: Mutex<Option<tray::TrayMenu>>,
    /// 后台播放开关的内存镜像（托盘勾选项与关窗行为都读它）。
    ///
    /// 与 `settings` 分开存：该键由托盘独占写入，UI 保存设置时提交的是整个
    /// `app_settings` 对象快照，两方共用一键会互相覆盖。
    pub(crate) tray_background: AtomicBool,
    /// 实际生效的输出状态（诊断页/设置页展示"设备到底给了什么"）。
    /// 与设置里的"请求值"分开：设备可能拒绝独占而回落共享，也可能因为
    /// 缓冲太深而跑不出数据（引擎会自动降级并把原因写进 reason）。
    pub(crate) audio_state: Mutex<AudioStateSnapshot>,
    /// app_settings 的内存镜像。
    ///
    /// 为什么必须有：事件泵每 25ms 跑一拍，`preventSleep` / `normalizeVolume`
    /// 这类开关每拍都要读。走 DB 就是每拍一次跨线程往返（DB 单 worker 串行），
    /// 泵会被自己的读库拖慢。启动时灌一次，`app_set_settings` 写入时同步。
    pub(crate) settings: Mutex<Value>,
    /// 文件搬运任务槽：None = 空闲，Some = 全局唯一进行中任务。
    /// Arc 让 spawn_blocking 线程持有同一份槽（收尾摘牌）。
    pub(crate) file_job: Arc<Mutex<Option<FileJob>>>,
}

/// 文件搬运任务把手（docs/84：全局单任务真源，`file_job` 槽里的值）。
///
/// Arc 字段是为了执行线程收尾时能自己摘牌、自己写进度快照，命令面只在
/// start/cancel/state 三个口短暂加锁。
///
/// 生命周期如实说明（docs/84 §1-2）：任务跑在 spawn_blocking 线程上，**应用
/// 退出 = 任务随进程终止**——已搬完的文件保留、未搬的留在原地，不回滚也不
/// 续跑；下一次启动是全新任务。不做跨会话恢复。
pub(crate) struct FileJob {
    pub(crate) id: String,
    /// 取消请求（执行循环在文件之间轮询，进行中的单个文件让它跑完）
    pub(crate) cancel: Arc<AtomicBool>,
    /// 进度快照（执行线程独写，`file_transfer_state` 读——窗口重开回填用）
    pub(crate) progress: Arc<Mutex<dto::files::FileTransferState>>,
}

/// 保留天数 → 裁剪下限（纯计算，可测）。`None` = 永久保留。
///
/// `days <= 0` 视为永久；上限 3650（约 10 年）：极端大值在 release 下
/// `days * 86_400` 回绕成负数，cutoff 越过未来 → 一次裁剪清空全部历史。
/// saturating_mul 兜住剩余边界。
fn history_cutoff_days(days: i64, now_secs: i64) -> Option<i64> {
    const MAX_HISTORY_DAYS: i64 = 3650;
    if days <= 0 {
        return None;
    }
    Some(now_secs - days.clamp(1, MAX_HISTORY_DAYS).saturating_mul(86_400))
}

impl AppState {
    pub(crate) fn db(&self) -> std::sync::MutexGuard<'_, aiya_data::DbHandle> {
        self.db
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 读设置缓存里的布尔项（缓存未初始化时按 default）。
    pub(crate) fn setting_flag(&self, key: &str, default: bool) -> bool {
        self.settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    /// 读设置缓存里的字符串项（缓存未初始化 / 类型不对 = None）。
    /// 与 `setting_flag` 同一读法；缺失时的回退值由调用方决定。
    pub(crate) fn setting_str(&self, key: &str) -> Option<String> {
        self.settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// 输出配置（设置缓存 → 引擎类型）。
    ///
    /// 兼容两代字段：老 `exclusiveMode: bool`（UI 尚未升级时仍会写它）与新
    /// `output: { mode, bufferMs, clock, releaseOnPause }`。两代都读不到时用默认
    /// （共享 200ms 事件驱动）——配置坏了不能变成"没声音"。
    pub(crate) fn setting_output(&self) -> aiya_audio::OutputConfig {
        let s = self
            .settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(o) = s.get("output") {
            return aiya_audio::OutputConfig::from_parts(
                o.get("mode").and_then(Value::as_str).unwrap_or("shared"),
                o.get("bufferMs").and_then(Value::as_i64).unwrap_or(0),
                o.get("clock").and_then(Value::as_str).unwrap_or("auto"),
                o.get("releaseOnPause")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            );
        }
        if s.get("exclusiveMode")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return aiya_audio::OutputConfig::from_parts("exclusive", 0, "auto", true);
        }
        aiya_audio::OutputConfig::default()
    }

    /// 用最新设置整体替换缓存（`app_set_settings` 落库成功后调用）
    pub(crate) fn refresh_settings(&self, settings: &Value) {
        *self
            .settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = settings.clone();
    }

    /// 最近播放保留周期（天）→ 裁剪下限（unix 秒）。`None` = 永久保留。
    ///
    /// 缺失/类型坏按默认 90（与前端 DEFAULT_SETTINGS 一致，防配置损坏变成
    /// 无限膨胀）；数值钳制见 [`history_cutoff_days`]。
    pub(crate) fn history_cutoff(&self, now_secs: i64) -> Option<i64> {
        let days = self
            .settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get("historyDays")
            .and_then(Value::as_i64)
            .unwrap_or(90);
        history_cutoff_days(days, now_secs)
    }

    /// 按保留周期裁剪播放历史（启动 / 每次写历史 / 设置变更时调用）。
    pub(crate) fn prune_history(&self) {
        let Some(cutoff) = self.history_cutoff(now_secs()) else {
            return;
        };
        let result: aiya_data::DbResult<usize> = self
            .db()
            .send(move |conn| aiya_data::history::prune(conn, cutoff));
        match result {
            Ok(0) => {}
            Ok(n) => tracing::info!(removed = n, "按保留周期裁剪了播放历史"),
            Err(e) => tracing::warn!(error = %e, "播放历史裁剪失败"),
        }
    }
}

pub(crate) fn default_db_path(app: &AppHandle) -> PathBuf {
    let dir = paths::data_root(app);
    let _ = std::fs::create_dir_all(&dir);
    dir.join("library.sqlite")
}

pub(crate) fn default_artwork_dir(app: &AppHandle) -> PathBuf {
    paths::data_root(app).join("cache").join("artwork")
}

/// 在线歌词缓存目录（docs/81 第二层：命中即离线可用）。
pub(crate) fn default_lyrics_dir(app: &AppHandle) -> PathBuf {
    paths::data_root(app).join("cache").join("lyrics")
}

/// 启动期致命错误的唯一用户可见出口：release 无控制台、setup 失败时窗口还没建，
/// 不弹框 = 用户双击后"什么都不发生"。只用于确定无法继续启动的场合
/// （数据库打不开等）；可降级的故障一律降级继续跑，不走这里。
#[cfg(windows)]
pub(crate) fn fatal_dialog(message: &str) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONERROR, MB_SETFOREGROUND,
    };
    let wide = |s: &str| -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let text = wide(message);
    let caption = wide("AIYA Music");
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn fatal_dialog(message: &str) {
    tracing::error!(%message, "启动失败");
}

/// 批量收集 ID 的硬上限（防极端库把队列撑爆；超限会记 warn）。
pub(crate) const ID_COLLECT_CAP: usize = 50_000;

/// 批量 IN 查询的分块大小（`track_refs_by_ids_db` 用）。
///
/// SQLite 的变量上限是 32766（编译期可配更低），留足余量取 900/批：
/// 5 万首（[`ID_COLLECT_CAP`]）约 56 个往返，既不撞上限，也不至于为
/// 一次点播拼出上万占位符的巨型 SQL。
pub(crate) const TRACK_REF_IN_CHUNK: usize = 900;

#[cfg(test)]
mod tests {
    use super::*;

    /// historyDays 极端值不得让裁剪下限回绕（P2）：release 下
    /// `days * 86_400` 溢出回绕成负数时，cutoff 落到未来，一次裁剪
    /// 就把整个播放历史清空。钳到 1..=3650 + saturating_mul 后不可能。
    #[test]
    fn history_cutoff_clamps_extreme_days() {
        const DAY: i64 = 86_400;
        let now = 1_770_000_000;
        // 常规值原样
        assert_eq!(history_cutoff_days(90, now), Some(now - 90 * DAY));
        assert_eq!(history_cutoff_days(1, now), Some(now - DAY));
        // <= 0 = 永久保留（约定语义，不动）
        assert_eq!(history_cutoff_days(0, now), None);
        assert_eq!(history_cutoff_days(-5, now), None);
        // 极端大值：钳到上限，cutoff 永远是"过去的时刻"
        assert_eq!(history_cutoff_days(i64::MAX, now), Some(now - 3650 * DAY));
        assert_eq!(history_cutoff_days(100_000, now), Some(now - 3650 * DAY));
        assert!(
            history_cutoff_days(i64::MAX, now).unwrap() < now,
            "cutoff 不得越过未来"
        );
    }
}
