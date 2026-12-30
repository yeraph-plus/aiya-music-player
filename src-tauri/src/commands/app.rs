//! app 域命令：信息/UI 状态/设置/诊断/歌词（10 条）。

use tauri::{AppHandle, Manager, State};

use serde_json::{json, Value};

use super::Json;
use crate::commands::player::engine_send;
use crate::dto;
use crate::setting::{setting_get, setting_set, DEFAULT_SETTINGS};
use crate::state::AppState;
use crate::{refresh, tray};

/* app 命令 */

#[tauri::command]
pub(crate) fn app_info(state: State<'_, AppState>) -> Result<dto::AppInfo, dto::ApiError> {
    Ok(dto::AppInfo {
        data_dir: state
            .db_path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    })
}

#[tauri::command]
pub(crate) fn app_get_ui_state(state: State<'_, AppState>) -> Result<Json, dto::ApiError> {
    state
        .db()
        .send(|conn| Ok(setting_get(conn, "ui_state").unwrap_or_else(|| json!({}))))
        .map_err(dto::ApiError::from)
}

/// 注意参数名：Tauri 2 按 camelCase 匹配 JS 的 key，UI 侧的 compat 层发的是
/// `{ state }`——参数名对不上就是每次调用 "missing required key"，视图/滚动/
/// 侧栏状态永不落盘，且每 600ms 抛一个 unhandled rejection。注入参数因此叫
/// `app_state`，把 `state` 让给载荷。
#[tauri::command]
pub(crate) fn app_set_ui_state(
    app_state: State<'_, AppState>,
    state: Json,
) -> Result<(), dto::ApiError> {
    app_state
        .db()
        .send(move |conn| setting_set(conn, "ui_state", &state).map_err(aiya_data::DbError::Sql))
        .map_err(dto::ApiError::from)
}

/// 「禁用系统缩放」策略：开启时把 webview zoom 补偿为 1/scale，
/// 内容回到 100% 物理密度（dpr≈1——高分屏上等价于按 100% 渲染：字变小、
/// 视野变大、无位图模糊）；关闭时恢复 zoom=1。WebView2 里 zoom 与设备缩放
/// 相乘，所以这是纯运行时操作：即时生效、可逆，跨屏由 ScaleFactorChanged
/// 携带的新 scale 重算。
///
/// 刻意不用 `--force-device-scale-factor`：它要在建窗前注入（改了要重启），
/// 且 `additionalBrowserArgs` 会整体替换 wry 默认参数。
/// zoom 由本策略**独占**管理——将来若开 zoomHotkeysEnabled 让用户手调缩放，
/// 这里要先改成记忆用户值，否则每次跨屏都会被重置。
pub(crate) fn apply_scale_policy(app: &AppHandle, scale_hint: Option<f64>) {
    let disable = app
        .try_state::<AppState>()
        .map(|state| state.setting_flag("disableSystemScale", false))
        .unwrap_or(false);
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let zoom = if disable {
        // scale_hint 是 ScaleFactorChanged 事件携带的新值（此刻
        // win.scale_factor() 可能还是旧屏的）；启动/开关路径传 None 读当前值
        let scale = scale_hint
            .filter(|s| *s > f64::EPSILON)
            .or_else(|| win.scale_factor().ok())
            .filter(|s| *s > f64::EPSILON)
            .unwrap_or(1.0);
        1.0 / scale
    } else {
        1.0
    };
    if let Err(e) = win.set_zoom(zoom) {
        tracing::warn!(zoom, error = %e, "界面缩放策略应用失败");
    }
}

#[tauri::command]
pub(crate) fn app_get_settings(state: State<'_, AppState>) -> Result<Json, dto::ApiError> {
    let default: Json = serde_json::from_str(DEFAULT_SETTINGS).expect("valid default");
    state
        .db()
        .send(move |conn| Ok(setting_get(conn, "app_settings").unwrap_or(default)))
        .map_err(dto::ApiError::from)
}

#[tauri::command]
pub(crate) fn app_set_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Json,
) -> Result<Json, dto::ApiError> {
    // "改完立即生效"的项在这里做
    // diff：只写库不通知引擎的话，用户切了独占要等下次换曲才生效，体感是"设置没反应"。输出配置**整体比对**：模式/时钟/缓冲是一组参数，分别下发会多重建一次流 （每次重建都要丢掉设备缓冲里几十毫秒的音频），而且中间态没有意义。
    let prev_output = state.setting_output();
    let want_normalize = settings.get("normalizeVolume").and_then(Value::as_bool);
    let prev_normalize = state.setting_flag("normalizeVolume", false);
    let prev_disable_os_scale = state.setting_flag("disableSystemScale", false);

    // 落库失败直接返回错误：缓存不能先刷（否则"缓存新、库里旧"，
    // 下次启动会莫名回退），副作用也不该执行。
    state
        .db()
        .send({
            let settings = settings.clone();
            move |conn| {
                setting_set(conn, "app_settings", &settings).map_err(aiya_data::DbError::Sql)?;
                Ok(settings)
            }
        })
        .map_err(dto::ApiError::from)?;
    // 落库成功才刷新缓存：写失败时缓存保持旧值，与实际生效行为一致
    state.refresh_settings(&settings);

    // 托盘菜单标签跟随界面语言：改完立即重写，不等重启
    if let Some(lang) = settings.get("language").and_then(Value::as_str) {
        tray::set_language(&app, lang);
    }

    // 「禁用系统缩放」开关变化：立即重算 webview zoom，不等重启
    if state.setting_flag("disableSystemScale", false) != prev_disable_os_scale {
        apply_scale_policy(&app, None);
    }

    // 落库成功后 setting_output() 读的就是新值，直接比对
    let next_output = state.setting_output();
    if next_output != prev_output {
        engine_send(
            &state,
            aiya_audio::EngineCommand::SetOutputConfig(next_output),
        );
        // 切回共享/静音是确定的结果；实际状态会由随后到的 AudioMode 确认
        if next_output.mode == aiya_audio::ModePref::Shared {
            let mut st = state
                .audio_state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            st.mode = "shared".into();
            st.requested = "shared".into();
            st.reason.clear();
        }
    }

    // 刷新间隔是设置项：改完要让定时线程重读（否则"我改了 30 → 120，
    // 结果它还在 30 秒一刷"，得重启才生效）。
    refresh::wake_settings(&app);

    // 保留周期（historyDays）变更：立即按新周期裁剪一次，不等下次写历史。无差别跑（而不是 diff
    // 旧值）——缓存此刻已是新值，diff 要再开一次库；空裁剪 0 行删除，代价可忽略。
    if settings
        .get("historyDays")
        .and_then(Value::as_i64)
        .is_some()
    {
        state.prune_history();
    }

    // 归一化开关：改完立即重算音量（不等下一曲）。Actor 持有 gain_db，
    // 只需翻开关 + 把新音量送给引擎。
    if let Some(on) = want_normalize {
        if on != prev_normalize {
            let mut actor = state
                .player
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            actor.set_normalize(on);
            let v = actor.engine_volume();
            drop(actor);
            engine_send(&state, aiya_audio::EngineCommand::SetVolume(v));
        }
    }
    Ok(settings)
}

/// 诊断快照（设置→系统/关于）。只装**有消费方**的字段：UI 读什么就发什么，
/// 没有读者的字段（与 LibraryStats 重复的统计、恒 0 的流计数、真实出口是
/// `audio:mode` 事件的 audioMode）只会让每次拉取白跑 COUNT。
/// "系统媒体键"开关不存在（SMTC 常开），SMTC 健康走"最近错误"台账，
/// 诊断里不报会话状态。
#[tauri::command]
pub(crate) fn app_diagnostics(
    state: State<'_, AppState>,
) -> Result<dto::Diagnostics, dto::ApiError> {
    let db_path = state.db_path.clone();
    Ok(dto::Diagnostics {
        version: env!("CARGO_PKG_VERSION").into(),
        data_dir: db_path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        recent_errors: dto::recent_errors(),
    })
}

/// 在资源管理器中打开数据目录。打不开也不算失败（用户就是想看看文件在哪，
/// 弹个错误框毫无帮助），所以恒返回 `Ok`。
#[tauri::command]
pub(crate) fn app_open_data_dir(state: State<'_, AppState>) -> Result<(), dto::ApiError> {
    if let Some(dir) = state.db_path.parent() {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
    Ok(())
}

/// 在默认浏览器中打开项目主页 / 发布页（关于段的出站链接）。
///
/// URL 走**白名单**：本命令是出站打开的固定出口，不接受运行期任意 URL
/// （`explorer <url>` 会交给默认浏览器，放行任意串等于给 WebView 里的
/// 网页内容一个进程出口）。打不开不算失败——目标地址就显示在 hint 里，
/// 用户可以手动复制。
#[tauri::command]
pub(crate) fn app_open_url(url: String) -> Result<(), dto::ApiError> {
    const ALLOWED: &[&str] = &[
        "https://github.com/yeraph-plus/aiya-music-player",
        "https://github.com/yeraph-plus/aiya-music-player/releases",
        "https://afdian.com",
    ];
    let allowed = ALLOWED
        .iter()
        .any(|base| url == *base || url.starts_with(&format!("{base}/")));
    if !allowed {
        return Err(dto::ApiError::invalid_arg("unsupported link"));
    }
    let _ = std::process::Command::new("explorer").arg(url).spawn();
    Ok(())
}

/* library 命令 */

/// 歌词（P4→docs/81 三层化）：① 同目录同名 .lrc → ② 已下载缓存
/// `<lyrics_dir>/<track_id>.lrc` → ③ 在线获取（网易云 → LRCLIB，可经
/// `lyricsOnline` 设置关）。任何一层命中即返回。
///
/// 返回语义与 UI 负缓存对齐（`ui/src/lib/lyrics-loader.ts`）：
/// - `Ok(empty)` = 确认没有（同位无文件 + 无缓存 + 在线确认无匹配，或
///   在线开关关闭）→ UI 记负缓存，不再重复请求；
/// - `Err(Io)` = 在线获取的传输层失败 → UI 不记负缓存，下次切到可重试。
///
/// trackId 是自有库的 tracks.id；`stream:`/`file:` 临时项查不到行，走
/// `empty`（在线获取需要 title/artist 元数据，临时项没有，不覆盖）。
#[tauri::command]
pub(crate) async fn lyrics_get(
    state: State<'_, AppState>,
    track_id: String,
) -> Result<dto::lyrics::Lyrics, dto::ApiError> {
    // async + spawn_blocking：每次切曲要干等一次 DB 往返 + 一次磁盘 IO，
    // 在线层还有最多 3 次网络请求（6s 超时），换曲瞬间主线程正忙。DbHandle
    // 是克隆型句柄（db.rs §161）。
    let db = state.db().clone();
    let lyrics_dir = state.lyrics_dir.clone();
    let online = state.setting_flag("lyricsOnline", true);
    // DB 查询闭包要 move 走一份 track_id；缓存文件名还要用同一个值
    let track_id_for_db = track_id.clone();
    let lyrics = tauri::async_runtime::spawn_blocking(move || -> Result<_, dto::ApiError> {
        let row: Option<(String, String, String, String, Option<i64>)> = db
            .send(move |conn| {
                Ok(conn
                    .query_row(
                        "SELECT t.path, t.title, \
                         COALESCE(ar.name, ''), COALESCE(al.title, ''), t.duration_ms \
                         FROM tracks t \
                         LEFT JOIN artists ar ON ar.id = t.artist_id \
                         LEFT JOIN albums al ON al.id = t.album_id \
                         WHERE t.id = ?1",
                        [&track_id_for_db],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                    )
                    .ok())
            })
            .map_err(dto::ApiError::from)?;
        let Some((path, title, artist, album, duration_ms)) = row else {
            return Ok(dto::lyrics::Lyrics::empty());
        };
        // ① 同位 .lrc
        if let Some(parsed) = aiya_data::lyrics::read_lyrics(std::path::Path::new(&path)) {
            return Ok(parsed.into());
        }
        // ② 已下载缓存
        let cache = lyrics_dir.join(format!("{track_id}.lrc"));
        if let Ok(bytes) = std::fs::read(&cache) {
            return Ok(aiya_data::lyrics::parse_lrc(&bytes).into());
        }
        // ③ 在线获取（设置可关；默认开）
        if !online {
            return Ok(dto::lyrics::Lyrics::empty());
        }
        let meta = crate::lyrics_online::TrackMeta {
            title,
            artist,
            album,
            duration_ms,
        };
        match crate::lyrics_online::fetch(&meta) {
            Ok(Some(text)) => {
                // 原子写缓存（tmp+rename，与缩略图缓存同款）；失败不影响本次返回
                let tmp = cache.with_extension(format!("tmp.{}", std::process::id()));
                if std::fs::write(&tmp, &text).is_ok() {
                    let _ = std::fs::rename(&tmp, &cache);
                }
                Ok(aiya_data::lyrics::parse_lrc(text.as_bytes()).into())
            }
            // 各源都答了、确认无匹配：UI 可负缓存
            Ok(None) => Ok(dto::lyrics::Lyrics::empty()),
            Err(reason) => {
                // 传输层失败：不缓存，允许下次重试；detail 进最近错误台账
                tracing::warn!(reason = %reason, "在线歌词获取失败");
                let mut err = dto::ApiError::new(
                    dto::ApiErrorCode::Io,
                    "在线歌词获取失败（网络不可用或源不可达）",
                );
                err.detail = Some(reason);
                err.retryable = true;
                Err(err)
            }
        }
    })
    .await
    .map_err(dto::ApiError::internal)??;
    Ok(lyrics)
}

/// 自动刷新的当前配置与最近一次结果（诊断区读）。
#[tauri::command]
pub(crate) fn refresh_state(
    state: State<'_, AppState>,
) -> Result<dto::RefreshState, dto::ApiError> {
    let interval_secs = state
        .settings
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get("refreshSeconds")
        .and_then(Value::as_u64)
        // 与 refresh::interval_secs 同一口径（下限 10 / 上限 1 h），否则
        // 诊断页显示的间隔和定时器实际跑的对不上
        .map(|n| if n == 0 { 0 } else { n.clamp(10, 3600) })
        .unwrap_or(refresh::DEFAULT_INTERVAL_SECS);
    let last = state
        .last_refresh
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    Ok(dto::RefreshState {
        interval_secs,
        focused: refresh::focused(),
        last,
    })
}
