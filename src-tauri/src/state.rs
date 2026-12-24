//! 桌面壳的应用状态：`AppState`、BeetsHost 实现与跨域共享常量。
//!
//! 命令面本体在 `commands/` 各域文件，`lib.rs` 只留装配面（builder /
//! generate_handler / 事件泵）；领域业务在 crates/。

use std::path::PathBuf;

use tauri::{AppHandle, Emitter, Manager};

use crate::dto;
use crate::beets;
use crate::{paths, refresh, sidecar, smtc, tray};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use serde_json::Value;
use aiya_data::DbHandle;
use std::sync::MutexGuard;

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
    /// 播放状态机（C2：唯一真源）
    pub(crate) player: Mutex<aiya_player::PlayerActor>,
    /// 音频 sidecar（C3：独立进程 + 命名管道，崩溃隔离）
    pub(crate) engine: Mutex<sidecar::SidecarHandle>,
    /// 扫描互斥标志；Arc 是为了 beets apply 完成后的 reader 线程也能取到
    pub(crate) scanning: Arc<AtomicBool>,
    /// 扫描取消请求（library_scan_cancel 置位，扫描循环轮询后自行收尾）
    pub(crate) scan_cancel: Arc<AtomicBool>,
    /// 刷新管线的依赖（C7：单写者）。`Arc` 是因为它要跨线程（定时器、会话
    /// 收尾回调）共享同一份互斥标志——各拷一份就等于各自为政地写同一个 DB。
    pub(crate) refresh: Arc<refresh::RefreshParams>,
    /// 最近一次刷新结果（诊断区读；也用来判断"上次 beets 段失败了没"）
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
    /// 正在运行的 beets 安装子进程句柄（安装线程存入，
    /// `RunEvent::Exit` 收尾处 kill+wait——安装器可能卡在 pip 阶段好几分钟，
    /// 不能让它在主进程退出后变孤儿）。
    /// 安装登记表（host-core）：子进程回收槽 + 占位互斥
    pub(crate) beets_install: std::sync::Arc<aiya_host_core::InstallRegistry>,
    /// beets 模块自有的结论库（`{beets-index}/enrich.db`）。
    ///
    /// 懒打开：绝大多数用户从不点"分析"，为一个可能永不使用的 SQLite 文件
    /// 在启动路径上做一次 IO 不划算。失败不缓存（`OnceLock` 存不进错误），
    /// 下次调用再试——这个文件的失败原因基本只有权限/磁盘满，重试无副作用。
    pub(crate) enrich_store: std::sync::OnceLock<std::sync::Arc<aiya_beets_store::Store>>,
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


/// beets/enrichment 编排的桌面宿主环境：Tauri 事件出口 + paths + AppState。
struct TauriBeetsHost {
    app: tauri::AppHandle,
    registry: std::sync::Arc<aiya_host_core::InstallRegistry>,
}

impl aiya_host_core::BeetsHost for TauriBeetsHost {
    fn emit(&self, channel: &'static str, payload: serde_json::Value) {
        let _ = self.app.emit(channel, payload);
    }
    fn data_root(&self) -> PathBuf {
        crate::paths::data_root(&self.app)
    }
    fn library_roots(&self) -> Option<Vec<String>> {
        self.app.try_state::<AppState>().and_then(|st| {
            st.db()
                .send(|conn| Ok(aiya_host_core::read_roots(conn)))
                .ok()
        })
    }
    fn online_files(&self) -> Option<Vec<aiya_data::repo::FileFact>> {
        self.app.try_state::<AppState>().and_then(|st| {
            st.db()
                .send(|conn| aiya_data::repo::online_files(conn))
                .ok()
        })
    }
    fn track_ids_by_paths(
        &self,
        paths: &[String],
    ) -> Option<std::collections::HashMap<String, String>> {
        let paths = paths.to_vec();
        self.app.try_state::<AppState>().and_then(|st| {
            st.db()
                .send(move |conn| aiya_data::repo::track_ids_by_paths(conn, &paths))
                .ok()
        })
    }
    pub(crate) fn setting_str(&self, key: &str) -> Option<String> {
        self.app
            .try_state::<AppState>()
            .and_then(|st| st.setting_str(key))
    }
    fn install_registry(&self) -> &aiya_host_core::InstallRegistry {
        &self.registry
    }
    fn try_set_installing(&self) -> bool {
        self.app
            .state::<AppState>()
            .beets_install
            .installing
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::SeqCst,
                std::sync::atomic::Ordering::SeqCst,
            )
            .is_ok()
    }
    pub(crate) fn enrich_store(&self) -> Result<std::sync::Arc<aiya_beets_store::Store>, String> {
        let state = self.app.state::<AppState>();
        state.enrich_store(&self.app)
    }
    fn kick_library_refresh(&self) {
        let state = self.app.state::<AppState>();
        crate::refresh::spawn(
            &self.app,
            state.refresh.clone(),
            crate::refresh::Trigger::Action,
        );
    }
}

/// 一次性宿主句柄（Arc<dyn BeetsHost>，长任务线程要独立持有）。
pub(crate) fn beets_host(app: &tauri::AppHandle) -> std::sync::Arc<dyn aiya_host_core::BeetsHost> {
    let registry = app.state::<AppState>().beets_install.clone();
    std::sync::Arc::new(TauriBeetsHost {
        app: app.clone(),
        registry,
    })
}

impl AppState {
    pub(crate) fn db(&self) -> std::sync::MutexGuard<'_, aiya_data::DbHandle> {
        self.db
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// beets 模块的结论库（懒打开、进程内单例）。
    ///
    /// 它不是应用数据：文件在 `{beets-index}` 下，schema 由 `aiya-beets-store`
    /// 自己建，应用库的迁移序列里没有它。放 `AppState` 只是因为它需要一个
    /// 进程内生命周期，而不是因为它属于应用。
    pub(crate) fn enrich_store(
        &self,
        app: &tauri::AppHandle,
    ) -> Result<std::sync::Arc<aiya_beets_store::Store>, String> {
        if let Some(s) = self.enrich_store.get() {
            return Ok(std::sync::Arc::clone(s));
        }
        let path = beets::enrich_db(&*beets_host(app));
        let store = std::sync::Arc::new(
            aiya_beets_store::Store::open(&path).map_err(|e| format!("{}: {e}", path.display()))?,
        );
        // 竞态下别人可能先 set 成功；以已存进去的那个为准，本地这份直接丢。
        let _ = self.enrich_store.set(std::sync::Arc::clone(&store));
        Ok(self
            .enrich_store
            .get()
            .map(std::sync::Arc::clone)
            .unwrap_or(store))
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
    测试随 history_cutoff_days 搬入（原 lib_tests）。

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
