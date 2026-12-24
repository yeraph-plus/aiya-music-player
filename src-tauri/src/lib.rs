//! AIYA Music — Tauri 宿主壳。
//!
//! 边界约定（src-tauri/README.md）：命令注册、事件桥、协议注册；领域业务在 crates/。
//!
//! 所有命令都是 `Result<T, dto::ApiError>`：成功返回**裸载荷**（形状定义在
//! [`dto`]，由 ts-rs 生成到 `ui/src/lib/ipc/generated/`），失败时 Tauri 把
//! `ApiError` 序列化后直接 reject；调用入口只有 `ui/src/lib/ipc/client.ts`
//! 一层。
//!
//! **命令数别在这里写死**：唯一的事实源是文末那处命令注册宏调用（本文件的
//! `generate_handler` 唯一出现点），`tests/ipc_contract.rs` 会核对它与
//! `client.ts` 的双向覆盖。
//! （注意：别在注释里写出带方括号的宏调用形态 —— 那个测试是文本扫描，
//! 会锚到第一个匹配，注释里写一次就会让解析结果变成 0 条。）

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tauri::{Emitter, Manager};

mod app_id;
mod drop;
pub use aiya_dto as dto;
pub use aiya_host_core::proc;
pub use aiya_host_core::{beets, enrichment};
mod logging;
mod paths;
mod pump;
mod refresh;
mod sidecar;
mod smtc;
mod tray;

use pump::{PumpCore, PumpEffect};

mod artwork;
mod commands;
mod setting;
mod state;

// run() 与事件泵用到的跨域项（命令面本体经 generate_handler 的模块路径引用）。
use artwork::artwork_protocol;
use commands::app::apply_scale_policy;
use commands::beets::setting_str_value;
use commands::library::record_history;
use commands::player::{
    apply_engine_intents, build_queue_refs, emit_player_state, engine_send,
    persist_queue_full_snapshot, persist_queue_state_handle, queue_full_persist_snapshot,
    show_main_window,
};
use setting::{detect_system_language, setting_get, setting_set, DEFAULT_SETTINGS};
use state::{
    beets_host, default_artwork_dir, default_db_path, fatal_dialog, now_ms_u64, AppState,
    AudioStateSnapshot,
};

/* 命令命名 ↔ invoke 名映射（Tauri 蛇形转换约定）——契约测试的锚 */
#[cfg(test)]
mod lib_tests {
    use super::*;

    #[test]
    fn snake_case_mapping_matches_tauri_convention() {
        // Tauri 只做 camelCase→snake_case，名字不同就收不到值（P1-17 的成因）。
        // 这里锚定我们依赖的映射规则本身。
        let cases = [
            ("trackIds", "track_ids"),
            ("state", "state"),
            ("from", "from"),
        ];
        for (camel, snake) in cases {
            let mut out = String::new();
            for c in camel.chars() {
                if c.is_ascii_uppercase() {
                    out.push('_');
                    out.push(c.to_ascii_lowercase());
                } else {
                    out.push(c);
                }
            }
            assert_eq!(out, snake);
        }
    }
}

/// 便携版环境准备（`main` 在建任何窗口之前调用，见 `paths::prepare_portable_env`）。
pub use paths::prepare_portable_env;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 应用身份必须在**任何 UI 出现之前**设置（微软对 AppUserModelID
    // 的硬要求）：窗口一旦建出来，壳层就已经按"没有身份"缓存过这条会话了，之后再设不生效。放在这里而不是 setup 里，是因为 config 里的窗口在 Builder 构建时就创建了。
    app_id::install();
    tauri::Builder::default()
        // 单实例必须最先注册：二次启动唤起已有窗口
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        // 关窗行为按 closeToTray 设置（设置项不接线的话，默认 false 时用户想
        // 关窗退出也退不了）。开启设置 → 隐藏到托盘（播放不中断）；默认 → 正常关闭退出。
        .on_window_event(|window, event| {
            // 切回窗口 = "用户刚在资源管理器/mp3tag 改完回来"。
            // 失焦时定时器暂停，聚焦时立刻补一次 —— 两者共用同一个标志。
            if let tauri::WindowEvent::Focused(focused) = event {
                refresh::set_focused(window.app_handle(), *focused);
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // "关闭到托盘"必须以托盘存在为前提：托盘缺席时隐藏窗口，
                // 用户就没有任何唤回的入口（只能任务管理器杀进程）。此时
                // 宁可违反开关的语义直接退出——退出是可预期的、可再启动的。
                let hide_to_tray = window
                    .app_handle()
                    .try_state::<AppState>()
                    .map(|state| {
                        state.setting_flag("closeToTray", false)
                            && state.tray_ready.load(Ordering::Relaxed)
                    })
                    .unwrap_or(false);
                if hide_to_tray {
                    api.prevent_close();
                    // 后台播放关闭时先停声再隐藏：窗口没了还出声，用户没有
                    // 任何可见入口知道声音从哪来。
                    if !tray::background_enabled(window.app_handle()) {
                        smtc::commands::pause(window.app_handle());
                    }
                    let _ = window.hide();
                }
            }
            // 跨屏拖动/系统缩放变更（WM_DPICHANGED）：按策略用**事件携带的新
            // scale** 重算 zoom——此刻 win.scale_factor() 可能还是旧屏的值。
            if let tauri::WindowEvent::ScaleFactorChanged { scale_factor, .. } = event {
                apply_scale_policy(window.app_handle(), Some(*scale_factor));
            }
            // 原生菜单跟着系统主题走：纯字形图标没有底色，墨色不跟着换就会
            // 糊在菜单底色里，所以主题一变就重绘三项字形图标。
            if let tauri::WindowEvent::ThemeChanged(theme) = event {
                tray::set_theme(window.app_handle(), *theme);
            }
        })
        // 必须是 asynchronous 版本——同步 handler 在主线程执行
        // 未命中缩略图缓存时 DB 往返 + 读原图 + Lanczos3 缩放（30–80ms/张）
        // 全阻塞主线程，首次滚动长列表每张新封面卡一下。改为：handler 只在
        // 主线程做"收包转交"，整个 artwork_protocol 在阻塞池跑完再经
        // responder 回包——主线程零阻塞。请求对象本来就只是 URI 解析，开销可忽略。
        .register_asynchronous_uri_scheme_protocol(
            aiya_data::ARTWORK_SCHEME,
            |ctx, request, responder| {
                let app = ctx.app_handle().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    responder.respond(artwork_protocol(&app, request));
                });
            },
        )
        .setup(|app| {
            // 第一件事：日志。此后的任何失败（建库、起 sidecar）才有据可查，
            // 否则 release 里所有 tracing 输出进虚空。
            logging::init(app.handle());
            // 身份是 run() 最前面设的（要早于任何 UI），结果等日志能落盘了再打。
            app_id::log_outcome();

            let db_path = default_db_path(app.handle());
            // 库文件损坏已在 aiya_data::open 内部 quarantine + 重建；走到这个 Err 的只剩真 IO
            // 故障（磁盘满/权限）。必须弹原生错误框：release 无控制台、此刻也没有窗口，不弹 = 用户双击后"什么都不发生"。
            let db = aiya_data::open(&db_path).map_err(|e| -> Box<dyn std::error::Error> {
                tracing::error!(error = %e, db = %db_path.display(), "数据库打开失败");
                fatal_dialog(&format!(
                    "AIYA Music could not open the library database:\n{e}\n\nLocation: {}\n\nCheck disk space and permissions, then try again. If this keeps happening, move the file away and restart (an empty database will be recreated).",
                    db_path.display()
                ));
                e.into()
            })?;
            let artwork_dir = default_artwork_dir(app.handle());
            let _ = std::fs::create_dir_all(artwork_dir.join("originals"));
            let _ = std::fs::create_dir_all(artwork_dir.join("thumbs"));
            // launch 内部已做首连降级（失败不再 Err），保留 map_err 作为兜底。
            let engine = sidecar::SidecarHandle::launch()
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            // 设置缓存灌一次：此后泵/诊断/启动恢复都读内存，不查库。
            // 必须在 manage 之前拿到，否则下面的独占偏好会读到空缓存。
            let settings0: Value = {
                let fallback = || -> Value {
                    serde_json::from_str(DEFAULT_SETTINGS).unwrap_or_else(|_| json!({}))
                };
                let def = fallback();
                let mut blob = db
                    .send(move |conn| Ok(setting_get(conn, "app_settings").unwrap_or(def)))
                    .unwrap_or_else(|_| fallback());
                // 语言首启：空/缺失 = 未定 → 按系统 UI 语言探测写库，此后恒按
                // 设置值。空值不会到达前端。
                let unset = blob
                    .get("language")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .is_empty();
                if unset {
                    let detected = detect_system_language();
                    blob["language"] = Value::String(detected.clone());
                    let persisted = blob.clone();
                    let _ = db.send(move |conn| {
                        setting_set(conn, "app_settings", &persisted)
                            .map_err(aiya_data::DbError::Sql)
                    });
                    tracing::info!(language = %detected, "首启语言探测完成");
                }
                blob
            };
            // EQ 偏好（协议 v6）同样在 manage 前取：db 马上要被 move 进 AppState
            let eq0: aiya_audio::EqParams = db
                .send(|conn| Ok(setting_get(conn, "eq")))
                .ok()
                .flatten()
                .and_then(|v| serde_json::from_value::<dto::EqSettings>(v).ok())
                .map(|s| aiya_audio::EqParams {
                    bands: std::array::from_fn(|i| s.bands.get(i).copied().unwrap_or(0.0)),
                    bass_db: s.bass_db,
                    treble_db: s.treble_db,
                    pregain: s.pregain,
                    enabled: s.enabled,
                })
                .unwrap_or_default();
            // 托盘后台播放开关先于 manage 读取（db 随后被移进 AppState）
            let tray_background = db
                .send(|conn| Ok(setting_get(conn, tray::KEY_BACKGROUND)))
                .ok()
                .flatten()
                .and_then(|v| v.as_bool())
                .unwrap_or(tray::BACKGROUND_DEFAULT);
            let scanning = Arc::new(AtomicBool::new(false));
            let scan_cancel = Arc::new(AtomicBool::new(false));
            let refresh_params = Arc::new(refresh::RefreshParams {
                db_path: db_path.clone(),
                artwork_dir: artwork_dir.clone(),
                scanning: Arc::clone(&scanning),
                scan_cancel: Arc::clone(&scan_cancel),
            });
            app.manage(AppState {
                db: Mutex::new(db),
                db_path,
                artwork_dir,
                player: Mutex::new(aiya_player::PlayerActor::new()),
                engine: Mutex::new(engine),
                scanning,
                scan_cancel,
                refresh: Arc::clone(&refresh_params),
                last_refresh: Mutex::new(None),
                refresh_wake: Mutex::new(None),
                last_persist_ms: std::sync::atomic::AtomicU64::new(0),
                smtc_tx: Mutex::new(None),
                smtc_track_id: Mutex::new(String::new()),
                tray_ready: AtomicBool::new(false),
                tray: Mutex::new(None),
                tray_background: AtomicBool::new(tray_background),
                audio_state: Mutex::new(AudioStateSnapshot::default()),
                settings: Mutex::new(settings0),
                beets_install: std::sync::Arc::new(aiya_host_core::InstallRegistry::new()),
                enrich_store: std::sync::OnceLock::new(),
            });

            // 「禁用系统缩放」开机对齐：窗口已建、设置缓存已灌好
            apply_scale_policy(app.handle(), None);

            // 一次性迁移：把 settings 表里的 `beets.*` 旧键搬到模块自己的
            // `settings.json`。搬完就删键——留着的话它还躺在应用的
            // "设置"里，等于解耦只做了一半。
            //
            // 只在 `settings.json` 不存在时执行（`adopt_legacy_settings` 判的）：
            // 用户已经在新文件里改过配置之后再拿旧值覆盖他，就是"每次启动
            // 回滚一次设置"。
            {
                let st = app.state::<AppState>();
                let legacy = st.db().send(|conn| {
                    Ok(beets::Settings {
                        tool_path: setting_str_value(conn, "beets.toolPath"),
                        tool_args: setting_str_value(conn, "beets.toolArgs"),
                        target_root: setting_str_value(conn, "beets.targetRoot"),
                        inbox_path: setting_str_value(conn, "beets.inboxPath"),
                        inbox_imported: setting_get(conn, "beets.inboxImported")
                            .and_then(|v| serde_json::from_value(v).ok())
                            .unwrap_or_default(),
                        // 旧表里没有这个键：迁移过来就是"没选过"，
                        // 工具侧会回落到 plugins.json 的 profiles.workbench
                        plugins: None,
                    })
                });
                if let Ok(legacy) = legacy {
                    if beets::adopt_legacy_settings(&*beets_host(app.handle()), legacy) {
                        let _ = st.db().send(|conn| {
                            for key in [
                                "beets.toolPath",
                                "beets.toolArgs",
                                "beets.targetRoot",
                                "beets.inboxPath",
                                "beets.inboxImported",
                            ] {
                                setting_set(conn, key, &Value::Null)
                                    .map_err(aiya_data::DbError::Sql)?;
                            }
                            Ok(())
                        });
                    }
                }
            }

            // 曲库刷新管线：定时 30 s + 窗口聚焦。
            // 起在这里而不是首次用到时：定时器要的是"一直在跑"，用户不该为了
            // "外部改完标签能自动发现"先去点一次什么按钮。
            refresh::start_scheduler(app.handle().clone(), refresh_params);

            // 输出配置先下发：引擎未装载时只记录，首曲 Load 就用上。设备拒绝独占会回落共享、缓冲太深会自愈降级，两者都通过
            // AudioMode 事件把原因带回 UI（"设置没生效"必须可解释）。
            {
                let st = app.state::<AppState>();
                engine_send(&st, aiya_audio::EngineCommand::SetOutputConfig(st.setting_output()));
                // EQ 偏好同理（协议 v6）：设置项，与是否装载无关
                engine_send(&st, aiya_audio::EngineCommand::SetEq(eq0));
            }
            // 音量归一化偏好同样先灌进 Actor：音量在 pump 里统一算，
            // 不放在 UI（旧 UI 侧的 setNormalization 已是 no-op）
            if let Some(state) = app.try_state::<AppState>() {
                let on = state.setting_flag("normalizeVolume", false);
                state
                    .player
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .set_normalize(on);
                // 启动即按保留周期裁剪播放历史：覆盖"上次把周期调小后
                // 一直没播放"的场景（写历史 / 设置变更各自也会触发）。
                state.prune_history();
            }

            // SMTC：主窗口 HWND（COM 对象要求）。健康口径与托盘一致：
            // 正常静默，失败记日志 + 进"最近错误"台账，不影响播放。
            let smtc_result = match app.get_webview_window("main") {
                Some(main) => match main.hwnd() {
                    Ok(hwnd) => match smtc::spawn(app.handle().clone(), hwnd.0 as isize) {
                        Some(tx) => {
                            if let Some(state) = app.try_state::<AppState>() {
                                *state
                                    .smtc_tx
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                                    Some(tx);
                            }
                            Ok(())
                        }
                        None => Err("failed to create SMTC session".to_string()),
                    },
                    Err(e) => Err(format!("failed to get main window HWND: {e}")),
                },
                None => Err("main window not found".to_string()),
            };
            if let Err(detail) = smtc_result {
                tracing::error!("{detail}");
                dto::ApiError::record_background(
                    "SMTC is unavailable; the system media panel and media keys will not work",
                    detail,
                );
            }

            // 启动恢复：queue_state + queue_items → Actor hydrate →
            // 引擎装载。默认恢复成"暂停"（用户点播放才出声）；`autoplayOnStart` 打开则立即续播。`rememberPosition` 关闭时起点强制 0（进度不跨会话记忆）。
            if let Some(state) = app.try_state::<AppState>() {
                let remember_position = state.setting_flag("rememberPosition", true);
                let autoplay_on_start = state.setting_flag("autoplayOnStart", false);
                let loaded: Result<
                    Option<(aiya_data::QueuePersist, Vec<aiya_data::QueueItem>)>,
                    aiya_data::DbError,
                > = state.db().send(|conn| aiya_data::load_queue(conn));
                if let Ok(Some((p, items))) = loaded {
                    if !items.is_empty() {
                        // 多态恢复：库内曲目查库、临时项读 payload
                        let (tracks, current_id) =
                            build_queue_refs(&state, &items, p.current_index);
                        if !tracks.is_empty() {
                            let repeat = match p.repeat_mode.as_str() {
                                "all" => aiya_player::RepeatMode::All,
                                "one" => aiya_player::RepeatMode::One,
                                _ => aiya_player::RepeatMode::Off,
                            };
                            // 当前项是直播流：起点强制 0（直播没有"上次听到哪"）
                            let is_stream_current = current_id
                                .as_deref()
                                .is_some_and(|id| id.starts_with(aiya_player::STREAM_ID_PREFIX));
                            let start_ms = if remember_position && !is_stream_current {
                                p.position_ms.max(0) as u64
                            } else {
                                0
                            };
                            let mut actor = state.player.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            actor.hydrate(
                                tracks,
                                repeat,
                                p.shuffle,
                                p.volume,
                                p.muted,
                                p.rate,
                                start_ms,
                                current_id.as_deref(),
                            );
                            // 恢复装载：起点（hydrate 传入的 position_ms）与倍速必须一起下发 —— `let _ =
                            // start_ms` 丢掉起点的话，UI 显示 30:00、出声从 0 开始。
                            apply_engine_intents(&state, &mut actor);
                            // autoplayOnStart：hydrate 出的是 Paused（引擎已收到 Load + Pause），这里补一条 Resume
                            // 并翻转状态。只对"有当前曲且处于暂停"生效，避免空队列时误播。
                            let status_now = actor.state().status;
                            if autoplay_on_start
                                && status_now == aiya_player::PlaybackStatus::Paused
                            {
                                engine_send(&state, aiya_audio::EngineCommand::Resume);
                                actor.reduce(aiya_player::PlayerCommand::TogglePause);
                                tracing::info!("autoplayOnStart: 启动即续播");
                            }
                            let snapshot = actor.state();
                            drop(actor);
                            tracing::info!(
                                tracks = snapshot.queue_length,
                                position = snapshot.position_ms,
                                "player state restored"
                            );
                        }
                    }
                }
            }

            // 托盘：左键显示主窗口；菜单 [播放/暂停 / 上一首 / 下一首 /
            // 后台播放 / 显示主窗口 / 退出]。关窗 = 隐藏到托盘；真正退出走
            // 托盘菜单（退出前 flush 队列）。
            //
            // 健康检查口径：正常**静默通过**，失败进"最近错误"台账 + 日志，
            // 应用照常跑——托盘失败用 `?` 上抛会炸掉整个 setup，播放器没有
            // 播放器必须的功能时不该判死刑。托盘缺席的
            // 实际后果由 `tray_ready` 在关窗时兜住（不能藏进一个唤不回的
            // 隐藏态）。
            {
                let lang = app
                    .try_state::<AppState>()
                    .map(|state| state.setting_str("language").unwrap_or_default())
                    .unwrap_or_default();
                match tray::build(app.handle(), &lang, tray_background) {
                    Ok(()) => {
                        if let Some(state) = app.try_state::<AppState>() {
                            state.tray_ready.store(true, Ordering::Relaxed);
                            // 建菜单时播放项还不知道是否有当前曲：立刻按
                            // 恢复出来的状态对齐文案与可用态。
                            let snapshot = state
                                .player
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .state();
                            tray::sync_playback(app.handle(), &snapshot);
                        }
                    }
                    Err(e) => {
                        tracing::error!("托盘图标创建失败：{e}");
                        dto::ApiError::record_background(
                            "tray is unavailable; closing the window will quit the app",
                            e,
                        );
                    }
                }
            }

            // 防休眠是 per-thread API（SetThreadExecutionState），放在 tokio 泵任务里的话任务可能跨 worker 迁移，标志设在 A 线程、清除跑到 B
            // 线程，旧线程上的 ES_SYSTEM_REQUIRED 无人清除 （退出播放后系统仍不睡）。所以放在永不迁移的专用 std::thread。
            let prevent_sleep_flag = Arc::new(AtomicBool::new(false));
            {
                let flag = Arc::clone(&prevent_sleep_flag);
                let _ = std::thread::Builder::new()
                    .name("prevent-sleep".into())
                    .spawn(move || {
                        let mut last = false;
                        loop {
                            let now = flag.load(Ordering::Relaxed);
                            if now != last {
                                smtc::set_prevent_sleep(now);
                                last = now;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(250));
                        }
                    });
            }

            // 引擎事件泵：EngineEvent → Actor 归约 → player:state 事件。
            // Position 节流到 500ms（渲染循环节拍是 ~10ms，UI 不需要那么密）。
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                // 防休眠标志由专用线程消费，这里只翻转 AtomicBool
                let mut prevent_sleep_last = false;
                // 泵的归约状态：位置估算 + 广播节流基准（泵私有，见 pump.rs）
                let mut core = PumpCore::new();
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                    let Some(engine) = handle.try_state::<AppState>() else { continue };
                    // 防系统睡眠：只在"播放中且设置开启"时置位——无条件按
                    // 播放状态防休眠的话，用户在设置里关掉也没用。
                    let playing_now = engine.setting_flag("preventSleep", true) && {
                        let actor = engine.player.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        actor.state().status == aiya_player::PlaybackStatus::Playing
                            && actor.state().current.is_some()
                    };
                    if playing_now != prevent_sleep_last {
                        prevent_sleep_flag.store(playing_now, Ordering::Relaxed);
                        prevent_sleep_last = playing_now;
                    }
                    let events: Vec<aiya_audio::EngineEvent> = {
                        let engine_guard = engine.engine.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        let mut out = Vec::new();
                        while let Some(ev) = engine_guard.try_recv() {
                            out.push(ev);
                        }
                        out
                    };
                    if events.is_empty() {
                        continue;
                    }
                    // 归约 + 旁路动作全在 PumpCore
                    // 里（可注入时钟与引擎出口，事件序列有单元测试锁定）。锁只在归约期间持有，emit 是同步 IPC 序列化，一律放到锁外。
                    let (effects, persist) = {
                        let mut actor = engine
                            .player
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let mut sent: Vec<aiya_audio::EngineCommand> = Vec::new();
                        // 引擎意图或队列变更触发保存，Position 节流只广播状态。
                        let (effects, acted) =
                            core.ingest(events, &mut actor, now_ms_u64(), &mut |cmd| {
                                sent.push(cmd)
                            });
                        // pending_load / pending_stop 的实际下发仍在锁内做完：
                        // 引擎通道是有界的，正常消费下不会阻塞
                        for cmd in sent {
                            engine_send(&engine, cmd);
                        }
                        // 落库数据锁内取、锁外写（save_queue_full 走单 worker，
                        // 不能在 player 锁里等它）
                        let persist =
                            acted.then(|| queue_full_persist_snapshot(&engine, &actor));
                        (effects, persist)
                    };
                    if let Some(snap) = persist {
                        persist_queue_full_snapshot(&engine, snap);
                    }
                    // 频谱帧（~30fps）先转发，再广播状态：UI 的动画帧不该排在
                    // 一次状态序列化之后
                    let mut emit_state = false;
                    for effect in effects {
                        match effect {
                            PumpEffect::Spectrum(bands) => {
                                let _ = handle.emit("spectrum:frame", bands);
                            }
                            PumpEffect::History { track_id, seconds } => {
                                record_history(&engine, &track_id, seconds);
                            }
                            PumpEffect::OutputMode {
                                requested,
                                mode,
                                clock,
                                buffer_ms,
                                format,
                                reason,
                            } => {
                                // 回落/自愈/设备更换：更新诊断状态并转发 UI。这是"降级信息"不是错误，所以走独立事件，不混进
                                // player:state 的 error 字段。
                                let note = reason.unwrap_or_default();
                                {
                                    let mut st = engine
                                        .audio_state
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                                    st.requested = requested.clone();
                                    st.mode = mode.clone();
                                    st.clock = clock.clone();
                                    st.buffer_ms = buffer_ms;
                                    st.format = format.clone();
                                    st.reason = note.clone();
                                }
                                let _ = handle.emit(
                                    "audio:mode",
                                    dto::AudioModeEvent {
                                        requested,
                                        mode,
                                        clock,
                                        buffer_ms,
                                        format,
                                        reason: Some(note).filter(|s| !s.is_empty()),
                                    },
                                );
                            }
                            PumpEffect::EmitState => emit_state = true,
                        }
                    }
                    if emit_state {
                        // 统一出口 emit_player_state：player:state + SMTC 跟踪
                        // （绕过它直接 emit 的话，自动换曲后系统媒体浮层不更新）
                        let snapshot = {
                            let actor = engine
                                .player
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            actor.state()
                        };
                        emit_player_state(&handle, &snapshot);
                    }
                    // 5s 节流落库状态行（position/音量等；队列结构变化在 drive_and_emit 立即落）
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64;
                    let last = engine
                        .last_persist_ms
                        .load(std::sync::atomic::Ordering::Relaxed);
                    if now_ms >= last + 5_000 {
                        engine
                            .last_persist_ms
                            .store(now_ms, std::sync::atomic::Ordering::Relaxed);
                        let actor = engine.player.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        if actor.state().queue_length > 0 {
                            persist_queue_state_handle(&engine, &actor);
                        }
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::app_info,
            commands::player::spectrum_set,
            commands::player::player_set_eq,
            commands::player::player_get_eq,
            commands::app::app_get_ui_state,
            commands::app::app_set_ui_state,
            commands::app::app_get_settings,
            commands::app::app_set_settings,
            commands::app::app_diagnostics,
            commands::app::app_open_data_dir,
            commands::app::app_open_url,
            commands::beets::beets_status,
            commands::beets::beets_preview,
            commands::beets::beets_apply,
            commands::beets::beets_cancel,
            commands::beets::beets_config_get,
            commands::beets::beets_set_inbox,
            commands::beets::beets_set_target,
            commands::beets::beets_open_inbox,
            commands::beets::beets_inbox_imported_add,
            commands::beets::refresh_state,
            commands::beets::beets_install,
            commands::beets::beets_plugins_set,
            commands::beets::beets_adopt,
            commands::beets::beets_update,
            commands::beets::beets_duplicates,
            commands::beets::beets_move,
            commands::beets::beets_query,
            commands::beets::beets_fields,
            commands::beets::beets_plugin_table,
            commands::beets::beets_uninstall,
            commands::beets::enrichment_worklist,
            commands::beets::beets_enrich_start,
            commands::beets::beets_index_import,
            commands::beets::enrichment_query,
            commands::beets::enrichment_gc,
            commands::beets::beets_reveal,
            commands::library::library_list,
            commands::library::library_albums,
            commands::library::library_artists,
            commands::library::library_genres,
            commands::library::library_tracks,
            commands::library::library_stats,
            commands::library::library_scan,
            commands::library::library_scan_cancel,
            commands::library::library_choose_root,
            commands::library::pick_folder,
            commands::library::library_roots_get,
            commands::library::library_roots_set,
            commands::library::library_roots_count,
            commands::library::library_roots_prune,
            commands::library::library_clear,
            commands::library::library_reveal_track,
            commands::library::library_ids_for_selection,
            commands::library::library_remove_tracks,
            commands::library::tracks_resolve_paths,
            commands::playlist::playlist_list,
            commands::playlist::playlist_detail,
            commands::playlist::playlist_create,
            commands::playlist::playlist_rename,
            commands::playlist::playlist_set_rule,
            commands::playlist::playlist_refresh,
            commands::playlist::playlist_delete,
            commands::playlist::playlist_reorder,
            commands::playlist::playlist_add_tracks,
            commands::playlist::playlist_remove_at,
            commands::playlist::playlist_move,
            commands::playlist::playlist_clear,
            commands::playlist::playlist_import,
            commands::playlist::playlist_export,
            commands::player::player_state,
            commands::player::player_queue,
            commands::player::player_play_tracks,
            commands::player::player_play_query,
            commands::player::classify_paths,
            commands::player::player_open_paths,
            commands::player::live_open,
            commands::player::live_pick_playlist,
            commands::player::player_toggle,
            commands::player::player_next,
            commands::player::player_prev,
            commands::player::player_seek,
            commands::player::player_set_volume,
            commands::player::player_toggle_mute,
            commands::player::player_set_rate,
            commands::player::player_set_repeat,
            commands::player::player_set_shuffle,
            commands::player::player_enqueue,
            commands::player::player_insert_next,
            commands::player::player_remove_at,
            commands::player::player_move,
            commands::player::player_clear,
            commands::app::lyrics_get,
            commands::library::history_stats,
            commands::library::history_clear,
        ])
        .build(tauri::generate_context!())
        .expect("AIYA: Tauri 初始化失败")
        .run(|app, event| {
            // 退出前主动收 sidecar。不在这里收会怎样：进程退出时 AppState 的 Drop 不保证跑到，看门狗线程在最后几秒里看到 alive 不再刷新 → 判"心跳超时" → 再起一个
            // sidecar**（generation+1）。用户每次关窗都留一条假 ERROR 日志 + 一个要等 8s 孤儿窗口才自退的多余进程。
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    // 关窗退出也落最终进度：托盘/SMTC 退出走 quit_app 有 flush，点窗口 X
                    // 直达这里——只靠事件泵的 5 秒节流的话，退出前最多丢 5 秒进度，同一次"退出"两种行为。
                    {
                        let actor = state
                            .player
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if actor.state().queue_length > 0 {
                            persist_queue_state_handle(&state, &actor);
                        }
                    }
                    // beets 安装子进程：安装线程可能正卡在 pip 阶段，
                    // 退出时 kill 并 wait —— 槽被 take 走后安装线程自行报"被退出中断"。
                    if let Some(mut c) = state
                        .beets_install
                        .child
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take()
                    {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                    state
                        .engine
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .shutdown();
                }
            }
        });
}
