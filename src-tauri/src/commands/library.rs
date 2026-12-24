//! library 域命令：曲库浏览/扫描/曲库根/整理/历史（21 条）。

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use serde_json::Value;

use aiya_data::repo::{self, TrackWindowQuery};
use aiya_data::scanner;

use super::Json;
use crate::commands::player::prune_queue_for_deleted;
use crate::dto;
use crate::proc;
use crate::refresh;
use crate::setting::{setting_get, setting_set};
use crate::state::{now_secs, AppState, ID_COLLECT_CAP};
use serde_json::json;

#[tauri::command]
pub(crate) async fn library_list(
    state: State<'_, AppState>,
    query: Json,
) -> Result<aiya_data::repo::TrackPage, dto::ApiError> {
    // 参数仍然是 Value + 手动反序列化：形状不对时由我们给出 `invalidArg`
    // 分类，而不是把 Tauri 自己的反序列化文案抛给 UI（分类权要留在自己手里）。
    let q: TrackWindowQuery = serde_json::from_value(query)
        .map_err(|e| dto::ApiError::invalid_arg(format!("invalid query parameters: {e}")))?;
    // async + spawn_blocking：同步命令跑在主线程，等待必须发生在 tokio 池
    // 而不是主线程——5 万行深页回包 10–35ms，快速滚动时多页请求会在主线程
    // 排成连续冻结段。DbHandle 是克隆型句柄（db.rs §161）。
    let db = state.db().clone();
    let page = tauri::async_runtime::spawn_blocking(move || {
        db.send(move |conn| repo::list_tracks(conn, &q))
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(dto::ApiError::from)?;
    Ok(page)
}

/// 单曲/多曲查询（播放条数据源）：带出音频规格。列表查询不带（契约约定）。
#[tauri::command]
pub(crate) async fn library_tracks(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<Vec<dto::TrackDetail>, dto::ApiError> {
    // async + spawn_blocking：同步命令要逐 id 点查、几十首就是几十次串行
    // 回包，等待发生在 tokio 池，主线程全程空闲。DbHandle 是克隆型句柄
    // （db.rs §161）。
    let db = state.db().clone();
    let out = tauri::async_runtime::spawn_blocking(move || {
        db.send(move |conn| {
            let mut out = Vec::with_capacity(ids.len());
            for id in &ids {
                // 列顺序必须与 `aiya_data::repo::row_to_track` 逐位对齐
                // （0..=18：genre@17、container@18），音频规格接在 19..=24——
                // 列序与 r.get 下标错一位就是"参数整体错位"，且完全静默
                // （SELECT 列表与取值下标必须同批改）。
                let row = conn.query_row(
                    "SELECT t.id, t.title, t.artist_id, ar.name, t.album_id, al.title, al_ar.name,
                            t.duration_ms, t.track_no, t.disc_no, t.year, t.added_at, t.artwork_id,
                            t.play_count, t.last_played_at, t.gain_db, t.availability, t.genre,
                            t.codec, t.container, t.sample_rate, t.bits_per_sample, t.bitrate, t.channels
                     FROM tracks t
                     LEFT JOIN artists ar ON ar.id = t.artist_id
                     LEFT JOIN albums al ON al.id = t.album_id
                     LEFT JOIN artists al_ar ON al_ar.id = al.artist_id
                     WHERE t.id = ?1",
                    [id],
                    |r| {
                        let track = aiya_data::repo::row_to_track(r)?;
                        let codec: Option<String> = r.get(18)?;
                        let container: Option<String> = r.get(19)?;
                        let sample_rate: Option<i64> = r.get(20)?;
                        // 全空 → None（标签里没有规格信息），而不是发一堆 null
                        let audio = if codec.is_none() && sample_rate.is_none() {
                            None
                        } else {
                            let lossless =
                                aiya_player::TrackAudio::infer_lossless(codec.as_deref(), container.as_deref());
                            Some(aiya_player::TrackAudio {
                                codec,
                                container,
                                sample_rate,
                                bits_per_sample: r.get::<_, Option<i64>>(21)?,
                                bitrate: r.get::<_, Option<i64>>(22)?,
                                channels: r.get::<_, Option<i64>>(23)?,
                                lossless,
                            })
                        };
                        Ok(dto::TrackDetail::new(track, audio))
                    },
                );
                match row {
                    Ok(v) => out.push(v),
                    // 查不到先跳过：批量查询里缺一首不该让整页失败
                    Err(rusqlite::Error::QueryReturnedNoRows) => {}
                    Err(e) => return Err(aiya_data::DbError::Sql(e)),
                }
            }
            Ok(out)
        })
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(dto::ApiError::from)?;
    Ok(out)
}

#[tauri::command]
pub(crate) fn library_stats(
    state: State<'_, AppState>,
) -> Result<dto::LibraryStats, dto::ApiError> {
    let db_path = state.db_path.clone();
    state
        .db()
        .send(move |conn| {
            let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
            let db_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0) as i64;
            Ok(dto::LibraryStats {
                tracks: count("SELECT COUNT(*) FROM tracks"),
                albums: count("SELECT COUNT(*) FROM albums"),
                artists: count("SELECT COUNT(*) FROM artists"),
                // locations / missingLocations：schema 把"文件位置"并进
                // tracks（一曲一位置），所以 locations = 曲目数，
                // missingLocations = 非 online 的位置数。两个数写死的话
                // 侧栏永远不提示"位置缺失"，用户看着满列表的歌，其实
                // 一半文件已经不在盘上了。
                locations: count("SELECT COUNT(*) FROM tracks"),
                missing_locations: count(
                    "SELECT COUNT(*) FROM tracks WHERE availability <> 'online'",
                ),
                total_duration_ms: count("SELECT COALESCE(SUM(duration_ms),0) FROM tracks"),
                // 文件容量：曲目文件字节之和（DB 存 unix 秒、size 是扫描时的
                // meta.len()）。离线曲目仍按入库时的大小计入——它回答的是 "这个库装了多少音乐"，不是"现在盘上还剩多少"。
                total_bytes: count("SELECT COALESCE(SUM(size_bytes),0) FROM tracks"),
                db_bytes,
                schema_version: conn
                    .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                    .unwrap_or(0),
            })
        })
        .map_err(dto::ApiError::from)
}

/// 专辑浏览聚合。只含实际有曲目的专辑，
/// 一次性返回前 N（`facets::FACET_LIMIT`），无游标——聚合本身是全表
/// GROUP BY，5 万行量级个位数毫秒，分页反而多余。
#[tauri::command]
pub(crate) async fn library_albums(
    state: State<'_, AppState>,
    search: Option<String>,
) -> Result<aiya_data::facets::AlbumPage, dto::ApiError> {
    // 与 library_list 同理：宫格滚动/搜索每键一次，不能占主线程等 DB。
    // GROUP BY 本身个位数毫秒，卸载是零成本保险。
    let db = state.db().clone();
    let page = tauri::async_runtime::spawn_blocking(move || {
        db.send(move |conn| aiya_data::facets::list_albums(conn, search.as_deref()))
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(dto::ApiError::from)?;
    Ok(page)
}

/// 艺人浏览聚合。与 `library_albums` 同形状（拆两条命令的理由见 facets.rs 头注释）。
#[tauri::command]
pub(crate) async fn library_artists(
    state: State<'_, AppState>,
    search: Option<String>,
) -> Result<aiya_data::facets::ArtistPage, dto::ApiError> {
    // 与 library_albums 同理。
    let db = state.db().clone();
    let page = tauri::async_runtime::spawn_blocking(move || {
        db.send(move |conn| aiya_data::facets::list_artists(conn, search.as_deref()))
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(dto::ApiError::from)?;
    Ok(page)
}

/// 曲库现有流派列表（动态歌单"流派"条件的下拉数据源）。
#[tauri::command]
pub(crate) async fn library_genres(
    state: State<'_, AppState>,
) -> Result<Vec<String>, dto::ApiError> {
    let db = state.db().clone();
    let genres = tauri::async_runtime::spawn_blocking(move || {
        db.send(move |conn| aiya_data::facets::distinct_genres(conn))
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(dto::ApiError::from)?;
    Ok(genres)
}

/// 扫描：阻塞直到完成（进度经 `scan:progress` 事件推送，UI 侧节流渲染）。
/// 用独立连接（WAL 下与主 DB 线程并行），不占用 DbHandle。
/// Tauri 要求 async 命令带引用参数（`State<'_, _>`）必须返回 Result。
#[tauri::command]
pub(crate) async fn library_scan(
    app: AppHandle,
    state: State<'_, AppState>,
    options: Option<Json>,
) -> Result<aiya_data::scanner::ScanResult, dto::ApiError> {
    library_scan_body(app, &state, options).await
}

async fn library_scan_body(
    app: AppHandle,
    state: &State<'_, AppState>,
    options: Option<Json>,
) -> Result<aiya_data::scanner::ScanResult, dto::ApiError> {
    if state.scanning.swap(true, Ordering::SeqCst) {
        return Err(dto::ApiError::busy("a scan is already in progress"));
    }
    // 置位成功即挂 RAII 兜底：本函数有多个提前 return（DB 故障、根全无效、
    // spawn_blocking 的 join 失败），闭包里还可能 panic——手工 store 复位时
    // 任何一条路径漏掉，`scanning` 就永真，之后所有扫描报 busy，用户只能
    // 重启应用。FlagGuard 的 Drop（含 unwind）保证所有退出路径必复位
    // （refresh.rs 的同名 guard 同款防线）。
    let _scanning_guard = refresh::FlagGuard(Arc::clone(&state.scanning));

    // 根列表优先级：
    // 显式 options.roots > 设置里的根。
    //
    // 设置那份解析交给 `refresh::roots_from_settings` 统一做：手动扫描与
    // 自动刷新必须扫同一批目录，两处各写一遍的话迟早会不一样
    // （症状：手动扫得到新歌，30 秒定时扫不到）。
    let mut roots: Vec<PathBuf> = if let Some(list) = options
        .as_ref()
        .and_then(|o| o.get("roots"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        })
        .filter(|v: &Vec<PathBuf>| !v.is_empty())
    {
        list
    } else {
        // DB 故障要如实报 internal，不能吞成"未配置扫描目录"（那会把用户
        // 引去改配置，而配置根本没坏）。
        match state
            .db()
            .send(|conn| Ok(refresh::roots_from_settings(conn)))
        {
            Ok(roots) => roots,
            Err(e) => return Err(dto::ApiError::internal(e)),
        }
    };

    // 逐个验证：无效根跳过（不中断扫描），全部无效才报错——报错信息带上每个根，
    // 让用户能对照 textarea 修
    let invalid: Vec<String> = roots
        .iter()
        .filter(|r| !r.is_dir())
        .map(|r| r.to_string_lossy().into_owned())
        .collect();
    roots.retain(|r| r.is_dir());
    if roots.is_empty() {
        let detail = if invalid.is_empty() {
            "no scan folders are configured".to_string()
        } else {
            format!("folders do not exist: {}", invalid.join(", "))
        };
        return Err(dto::ApiError::invalid_arg(detail));
    }
    if !invalid.is_empty() {
        tracing::warn!(skipped = %invalid.join("、"), "扫描跳过不存在的根目录");
    }

    let db_path = state.db_path.clone();
    let artwork_dir = state.artwork_dir.clone();
    let handle = app.clone();
    // 取消标志：新扫描开始前清掉上一次的残留请求
    state.scan_cancel.store(false, Ordering::SeqCst);
    let scan_cancel = state.scan_cancel.clone();

    let result = tauri::async_runtime::spawn_blocking(
        move || -> Result<aiya_data::scanner::ScanResult, dto::ApiError> {
            let mut conn = aiya_data::open_conn(&db_path).map_err(dto::ApiError::internal)?;
            let app2 = handle.clone();
            // 宿主侧 100ms 节流（每条目一次跨进程 emit 的话 10 万文件 =
            // 10 万次 IPC 序列化；UI 侧节流只省渲染不省传输）
            let last_emit_ms = std::sync::atomic::AtomicU64::new(0);
            let scan_result = scanner::scan_roots_ext(
                &mut conn,
                &roots,
                Some(&artwork_dir),
                || scan_cancel.load(Ordering::Relaxed),
                move |p| {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64;
                    let last = last_emit_ms.load(Ordering::Relaxed);
                    if matches!(p.phase.as_str(), "done" | "cancelled" | "failed")
                        || now >= last + 100
                    {
                        last_emit_ms.store(now, Ordering::Relaxed);
                        if let Ok(v) = serde_json::to_value(&p) {
                            let _ = app2.emit("scan:progress", v);
                        }
                    }
                },
            );
            let _ = conn.close();
            scan_result.map_err(dto::ApiError::internal)
        },
    )
    .await
    .map_err(dto::ApiError::internal)?;

    // 互斥的放开由 `_scanning_guard` 的 Drop 负责：成功、失败、panic 三条路
    // 走的都是同一个出口，不存在"漏复位"分支。
    result
}

#[tauri::command]
pub(crate) fn library_scan_cancel(
    state: State<'_, AppState>,
) -> Result<dto::library::ScanCancel, dto::ApiError> {
    // 置位取消请求，扫描循环在 walk 每条目 / 每批事务边界自行收尾
    //（取消路径不执行 mark_missing，防止误标在线文件）。
    if state.scanning.load(Ordering::SeqCst) {
        state.scan_cancel.store(true, Ordering::SeqCst);
        Ok(dto::library::ScanCancel { cancelled: true })
    } else {
        Ok(dto::library::ScanCancel { cancelled: false })
    }
}

/// 选一个文件夹，**只回路径，不写任何设置**。
///
/// 为什么不能拿 `library_choose_root` 顶替：那条会把选中的目录**追加进
/// `library.roots`**（它是"加一个曲库目录"的动作）。用它来选「待整理目录」
/// 会把待整理目录变成曲库根——copy 模式下原件留在 inbox，扫描器再扫一遍就是
/// 重复曲目；更要命的是紧接着 `beets_set_inbox` 的重叠校验会拒绝这个选择，
/// 用户看到的是"待整理目录不能与曲库目录重叠"，完全猜不到是自己
/// 刚才那一下把它加进去的。整理落点同理（落点校验比的是"在不在曲库里"）。
///
/// `beets_preview` 的源、`beets_set_inbox` 的值、`beets_set_target` 的值都用这条。
#[tauri::command]
pub(crate) async fn pick_folder(app: AppHandle) -> Result<Option<String>, dto::ApiError> {
    use tauri_plugin_dialog::DialogExt;
    // blocking_pick_folder 在主线程调用有死锁风险（tauri-plugin-dialog 警告），
    // 与 library_choose_root 同样卸到工作线程
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.as_path().map(|pp| pp.to_path_buf()))
    })
    .await
    .unwrap_or(None);
    Ok(picked.map(|p| p.to_string_lossy().into_owned()))
}

/// 选目录并**追加**进 `library.roots`（多目录并集单库）。
/// UI 的 startScan 不带 roots，扫描时从这里取。
/// blocking_pick_folder 在主线程调用有死锁风险（tauri-plugin-dialog
/// 明确警告），spawn_blocking 卸载到工作线程。
///
/// 用户取消选择返回 `Ok(None)`（→ null），不是错误：取消是正常操作。
#[tauri::command]
pub(crate) async fn library_choose_root(
    app: AppHandle,
) -> Result<Option<dto::library::ChosenRoot>, dto::ApiError> {
    use tauri_plugin_dialog::DialogExt;
    let dialog_app = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        dialog_app
            .dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.as_path().map(|pp| pp.to_path_buf()))
    })
    .await
    .unwrap_or(None);
    let Some(p) = picked else {
        return Ok(None);
    };
    let path_str = p.to_string_lossy().into_owned();
    let Some(state) = app.try_state::<AppState>() else {
        return Err(dto::ApiError::internal("app state unavailable"));
    };
    let chosen = path_str.clone();
    let saved: aiya_data::DbResult<(Vec<String>, Vec<String>)> = state.db().send(move |conn| {
        let mut roots = read_roots(conn);
        // 大小写不敏感去重（Windows 路径）：重复选择同一目录不动列表
        let chosen_lower = chosen.to_lowercase();
        if !roots.iter().any(|r| r.to_lowercase() == chosen_lower) {
            roots.push(chosen);
        }
        setting_set(conn, "library.roots", &json!(roots))?;
        // 同一目录若停在停用组，加入监听即移出：两组不并存
        let paused: Vec<String> = read_paused_roots(conn)
            .into_iter()
            .filter(|p| p.to_lowercase() != chosen_lower)
            .collect();
        setting_set(conn, "library.roots.paused", &json!(paused))?;
        Ok((roots, paused))
    });
    let (roots, paused) = saved
        .map_err(|e| dto::ApiError::internal(format!("failed to save library folders: {e}")))?;
    Ok(Some(dto::library::ChosenRoot {
        path: path_str,
        roots,
        paused,
    }))
}

/// 读 settings 里的根列表：`library.roots` 数组优先，旧 `library.root` 单串兜底。
/// 仅在持有连接的调用里用（内部 helper）。
pub(crate) fn read_roots(conn: &rusqlite::Connection) -> Vec<String> {
    setting_get(conn, "library.roots")
        .and_then(|v| v.as_array().cloned())
        .map(|a| {
            a.into_iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .filter(|s| !s.trim().is_empty())
                .collect()
        })
        .or_else(|| {
            setting_get(conn, "library.root")
                .and_then(|v| v.as_str().map(str::to_string))
                .map(|s| vec![s])
        })
        .unwrap_or_default()
}

/// 读停用的根列表（`library.roots.paused`）。仅是 UI 行上的记忆，扫描器
/// 不读它——监听中的目录由 `read_roots` 单独回答。
pub(crate) fn read_paused_roots(conn: &rusqlite::Connection) -> Vec<String> {
    setting_get(conn, "library.roots.paused")
        .and_then(|v| v.as_array().cloned())
        .map(|a| {
            a.into_iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .filter(|s| !s.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// 目录条目归一化：trim、去空行、去引号、大小写不敏感去重（Windows 路径）。
fn normalize_root_list(items: Vec<String>) -> Vec<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for item in items {
        let s = item.trim();
        if s.is_empty() {
            continue;
        }
        // 去掉从别处复制路径时可能带上的引号
        let s = s.trim_matches('"').trim_matches('\'').trim().to_string();
        let lower = s.to_lowercase();
        if !cleaned.iter().any(|r| r.to_lowercase() == lower) {
            cleaned.push(s);
        }
    }
    cleaned
}

/// 读扫描根列表（目录条目列表的数据源，含停用组）。
#[tauri::command]
pub(crate) fn library_roots_get(
    state: State<'_, AppState>,
) -> Result<dto::library::LibraryRoots, dto::ApiError> {
    let (roots, paused) = state
        .db()
        .send(|conn| Ok((read_roots(conn), read_paused_roots(conn))))
        .map_err(|e| dto::ApiError::internal(format!("failed to read scan folders: {e}")))?;
    Ok(dto::library::LibraryRoots { roots, paused })
}

/// 覆盖写扫描根列表（监听中 + 停用两组，目录条目列表的保存动作）。
///
/// 参数收 `Vec<String>` 强类型而不是 `Json`：客户端传的就是数组本身
/// （Tauri 按参数名 `roots` 取值）——`Json` + `.get("roots")` 是把"参数对象"
/// 和"参数值"搞混，实测每次都报「缺少 roots 数组」。
/// 归一化在服务端再做一遍：trim、去空行、去引号、大小写不敏感去重；
/// 同一目录不允许两组并存（以监听中为准，从停用组剔除）。
#[tauri::command]
pub(crate) fn library_roots_set(
    state: State<'_, AppState>,
    roots: Vec<String>,
    paused: Vec<String>,
) -> Result<dto::library::LibraryRoots, dto::ApiError> {
    let cleaned = normalize_root_list(roots);
    let watched: std::collections::HashSet<String> =
        cleaned.iter().map(|r| r.to_lowercase()).collect();
    let paused_cleaned: Vec<String> = normalize_root_list(paused)
        .into_iter()
        .filter(|p| !watched.contains(&p.to_lowercase()))
        .collect();
    let to_save = cleaned.clone();
    let to_save_paused = paused_cleaned.clone();
    state
        .db()
        .send(move |conn| {
            setting_set(conn, "library.roots", &json!(to_save))?;
            setting_set(conn, "library.roots.paused", &json!(to_save_paused))?;
            // 目录列表变了：整理输出根若被移除就清掉（回退首根）
            Ok(())
        })
        .map_err(|e| dto::ApiError::internal(format!("failed to save scan folders: {e}")))?;
    Ok(dto::library::LibraryRoots {
        roots: cleaned,
        paused: paused_cleaned,
    })
}

/// 把用户输入的目录归一化成 `path_lower` 前缀（带尾部分隔符）。
///
/// 扫描器落库时 `path_lower = path.to_lowercase()`（scanner.rs），这里必须
/// 用同一归一化。尾部分隔符必须有：不带的话 `D:\Music` 会误伤 `D:\Music Backup`。
/// 盘根（`D:\`）本身就以分隔符结尾，不动。
fn root_prefix_lower(path: &str) -> String {
    let s = path.trim().to_lowercase();
    if s.ends_with('\\') || s.ends_with('/') || s.is_empty() {
        s
    } else {
        format!("{s}\\")
    }
}

/// 前缀命中数。用 `substr` 前缀比较而不是 LIKE：路径里的 `%`/`_` 得转义，
/// 得不偿失。全表扫不走索引，但这是低频用户操作，5 万行也是毫秒级。
fn count_tracks_under_prefix(conn: &rusqlite::Connection, prefix: &str) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM tracks WHERE substr(path_lower, 1, ?2) = ?1",
        rusqlite::params![prefix, prefix.chars().count() as i64],
        |r| r.get(0),
    )
}

/// 删除这些目录会波及多少曲目（删除确认气泡用，只读不删）。
#[tauri::command]
pub(crate) fn library_roots_count(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<dto::library::RootsTrackCount, dto::ApiError> {
    let count = state
        .db()
        .send(move |conn| {
            let mut total = 0i64;
            for p in &paths {
                let prefix = root_prefix_lower(p);
                if prefix == "\\" {
                    continue;
                }
                total += count_tracks_under_prefix(conn, &prefix)?;
            }
            Ok(total)
        })
        .map_err(|e| dto::ApiError::internal(format!("failed to count tracks in folders: {e}")))?;
    Ok(dto::library::RootsTrackCount { count })
}

/// 从曲库删除这些目录下的曲目（**只删索引，不动磁盘文件**，与
/// `library_remove_tracks` 同一语义；playlist_items / queue_items / history
/// 靠外键级联清理）。逐目录自洽提交：中途失败已删的部分保留，重试幂等
/// （前缀已删空再删是 0 行）。
#[tauri::command]
pub(crate) fn library_roots_prune(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<dto::library::RemoveTracks, dto::ApiError> {
    let (removed, deleted) = state
        .db()
        .send(move |conn| {
            let mut removed = 0i64;
            let mut deleted = Vec::new();
            for p in &paths {
                let prefix = root_prefix_lower(p);
                if prefix == "\\" {
                    continue;
                }
                // 先取将被删除的 id 再删：外键 CASCADE 删完就查不到了，
                // 而队列同步（prune_queue_for_deleted）需要这份名单
                {
                    let mut stmt =
                        conn.prepare("SELECT id FROM tracks WHERE substr(path_lower, 1, ?2) = ?1")?;
                    deleted.extend(
                        stmt.query_map(
                            rusqlite::params![prefix, prefix.chars().count() as i64],
                            |r| r.get::<_, String>(0),
                        )?
                        .collect::<Result<Vec<_>, _>>()?,
                    );
                }
                removed += conn.execute(
                    "DELETE FROM tracks WHERE substr(path_lower, 1, ?2) = ?1",
                    rusqlite::params![prefix, prefix.chars().count() as i64],
                )? as i64;
            }
            Ok((removed, deleted))
        })
        .map_err(|e| dto::ApiError::internal(format!("failed to remove folder tracks: {e}")))?;
    prune_queue_for_deleted(&state, &app, &deleted);
    Ok(dto::library::RemoveTracks { removed })
}

/// 清空整个曲库记录（**只删索引，不动磁盘文件**）。歌单条目 / 队列 / 播放
/// 历史靠外键级联清空，歌单壳（名称/规则）保留。用户重建曲库的入口：
/// 目录换盘、索引损坏重扫，都比逐目录删除省事。
#[tauri::command]
pub(crate) fn library_clear(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<dto::library::RemoveTracks, dto::ApiError> {
    let (removed, deleted) = state
        .db()
        .send(|conn| {
            let ids: Vec<String> = conn
                .prepare("SELECT id FROM tracks")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let n = conn.execute("DELETE FROM tracks", [])? as i64;
            Ok((n, ids))
        })
        .map_err(|e| dto::ApiError::internal(format!("failed to clear the library: {e}")))?;
    prune_queue_for_deleted(&state, &app, &deleted);
    Ok(dto::library::RemoveTracks { removed })
}

#[tauri::command]
pub(crate) fn library_reveal_track(
    state: State<'_, AppState>,
    track_id: String,
) -> Result<dto::library::RevealResult, dto::ApiError> {
    let result: aiya_data::DbResult<Option<String>> = state.db().send(move |conn| {
        conn.query_row("SELECT path FROM tracks WHERE id = ?1", [track_id], |r| {
            r.get(0)
        })
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(aiya_data::DbError::Sql(other)),
        })
    });
    match result {
        Ok(Some(path)) => {
            let revealed = proc::reveal_in_explorer(std::path::Path::new(&path));
            Ok(dto::library::RevealResult {
                revealed,
                reason: if revealed {
                    None
                } else {
                    Some("failed to launch explorer".into())
                },
            })
        }
        Ok(None) => Ok(dto::library::RevealResult {
            revealed: false,
            reason: Some("track is not in the library".into()),
        }),
        Err(e) => Err(dto::ApiError::from(e)),
    }
}

/// `indices` 的两种形态：字符串 `"all"` 或 0 基下标数组。
///
/// 用 untagged 枚举接住而不是 `Value` 里手工试：解析失败会直接给出
/// `invalidArg`，而不是"传错了就当没选"——后者会让多选删歌静默变成
/// "一条都没选"（用户以为删掉了，其实什么都没发生）。
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum SelectionIndices {
    Tag(String),
    List(Vec<usize>),
}

/// 批量选择请求。`query` 形状是 `TrackWindowQuery`，与 `library_list` 共用。
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SelectionRequest {
    #[serde(default)]
    query: Json,
    #[serde(default)]
    indices: Option<SelectionIndices>,
}

/// 批量选择 → ID。indices 为字符串 "all" 或下标数组。
#[tauri::command]
pub(crate) async fn library_ids_for_selection(
    state: State<'_, AppState>,
    request: Json,
) -> Result<Vec<String>, dto::ApiError> {
    let req: SelectionRequest = serde_json::from_value(request)
        .map_err(|e| dto::ApiError::invalid_arg(format!("invalid selection request: {e}")))?;
    let query: TrackWindowQuery = serde_json::from_value(req.query)
        .map_err(|e| dto::ApiError::invalid_arg(format!("invalid query parameters: {e}")))?;
    let (select_all, indices) = match req.indices {
        None => (false, Vec::new()),
        Some(SelectionIndices::Tag(tag)) if tag == "all" => (true, Vec::new()),
        Some(SelectionIndices::Tag(other)) => {
            return Err(dto::ApiError::invalid_arg(format!(
                "indices accepts only \"all\" or an index array, got \"{other}\""
            )))
        }
        Some(SelectionIndices::List(v)) => (false, v),
    };

    // async + spawn_blocking："全选"要收最多 5 万个 id（几十毫秒量级，叠加
    // 排序还会更长），等待发生在 tokio 池，主线程全程空闲。DbHandle 是
    // 克隆型句柄（db.rs §161）。
    let db = state.db().clone();
    let ids = tauri::async_runtime::spawn_blocking(move || {
        db.send(move |conn| {
            // 批量取全量 ID 统一走 collect_track_ids：它按来源选择推进方式
            // （library=游标 / 歌单等=offset）。只写 `q.cursor` 不够——offset 型
            // 来源不推进游标，每轮取回同一页 → 死循环占死 DB 线程，任何一次
            // 多选批量操作都会冻死整个 App。
            let collected = repo::collect_track_ids(conn, &query, ID_COLLECT_CAP)?;
            if collected.truncated {
                tracing::warn!(cap = ID_COLLECT_CAP, "选区 ID 收集达到上限，已截断");
            }
            Ok(if select_all {
                collected.ids
            } else {
                indices
                    .into_iter()
                    .filter_map(|i| collected.ids.get(i).cloned())
                    .collect()
            })
        })
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(dto::ApiError::from)?;
    Ok(ids)
}

/// 从曲库移除这些曲目（**只删索引，不动磁盘文件**）。playlist_items /
/// history 靠外键级联清理；队列不同——Actor 内存里还拿着这些 id，写回会
/// 外键违规，所以删完立刻 `prune_queue_for_deleted` 同步摘除。
#[tauri::command]
pub(crate) fn library_remove_tracks(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<String>,
) -> Result<dto::library::RemoveTracks, dto::ApiError> {
    let (removed, deleted) = state
        .db()
        .send(move |conn| {
            let mut removed = 0i64;
            let mut deleted = Vec::new();
            for id in &track_ids {
                match conn.execute("DELETE FROM tracks WHERE id = ?1", [id]) {
                    Ok(n) if n > 0 => {
                        removed += n as i64;
                        deleted.push(id.clone());
                    }
                    // 已不存在：幂等重试，不算删也不进队列同步
                    _ => {}
                }
            }
            Ok((removed, deleted))
        })
        .map_err(dto::ApiError::from)?;
    prune_queue_for_deleted(&state, &app, &deleted);
    Ok(dto::library::RemoveTracks { removed })
}

/* 路径解析：另一个库的路径 → 本库曲目 id */

/// 一批文件路径逐条解析成曲目 id（`null` = 曲库里没有这个文件）。
///
/// 谁在用：beets 查询页。它读的是**另一个库**（beets 的 `library.db`），那边
/// 只有文件路径，也没有本应用的 `track_id`——而且刻意不该有，两个库的身份
/// 不该互相泄漏。所以"这个命中对应曲库里哪首歌"必须由宿主回答。
///
/// 返回同序等长：调用方要按行标注（"这行不在曲库，存歌单时会跳过"），
/// 错位就等于标错了歌。空数组进 → 空数组出，不报错。
///
/// 未命中的路径**不造行**：另一个库可能收录了还没扫描进曲库的文件。
#[tauri::command]
pub(crate) fn tracks_resolve_paths(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<Option<String>>, dto::ApiError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    state
        .db()
        .send(move |conn| aiya_data::repo::resolve_paths_aligned(conn, &paths))
        .map_err(dto::ApiError::from)
}

/* playlist 命令 */

/// 播放历史：一曲播完（EngineEvent::Eof，自然结束或用户切走）记一条。
/// seconds_played = 该曲播放时长（v1 记整曲；中途跳过不细分百分比）。
///
/// 具体写法在 `aiya_data::history::record`（history 行与 tracks 的
/// play_count / last_played_at 同事务——play_count 只在这里跟着记，
/// 不记的话 mostPlayed 列表永远是空的）。
pub(crate) fn record_history(state: &AppState, track_id: &str, seconds_played: u64) {
    // 临时项（拖入的本地文件 / 直播流）不在 `tracks` 表里：history.track_id 是
    // `NOT NULL REFERENCES tracks(id)`，写进去整笔事务会外键失败。
    // 历史是"曲目"语义，这类条目不记账——不需要改表，一个闸门就够。
    if track_id.starts_with(aiya_player::FILE_ID_PREFIX)
        || track_id.starts_with(aiya_player::STREAM_ID_PREFIX)
    {
        return;
    }
    let track_id = track_id.to_string();
    let played_at = now_secs();
    let result: aiya_data::DbResult<()> = state
        .db()
        .send(move |conn| aiya_data::history::record(conn, &track_id, played_at, seconds_played));
    if let Err(e) = result {
        tracing::warn!(error = %e, "history 写入失败");
    }
    // 每次写历史顺带裁剪：写是 history 唯一的增长点，增长点带清理就不会膨胀
    state.prune_history();
}

#[tauri::command]
pub(crate) fn history_stats(
    state: State<'_, AppState>,
) -> Result<dto::history::HistoryStats, dto::ApiError> {
    // 包一层闭包：`send` 给的是 `&mut Connection`，而 SQL 主体只要 `&Connection`
    state
        .db()
        .send(|conn| history_stats_from(conn))
        .map_err(dto::ApiError::from)
}

/// `history_stats` 的 SQL 主体。
///
/// 抽成独立函数是为了能直接喂一个内存库跑测试。SQL 必须对真 schema 跑得通：
/// 列名对不上（如 `t.artist`——tracks 表根本没有这一列）prepare 阶段就报
/// "no such column"，命令恒返回 internal、历史页永远是空态；
/// 而浏览器预览走 mock 有数据，界面上完全看不出来。
fn history_stats_from(
    conn: &rusqlite::Connection,
) -> aiya_data::DbResult<dto::history::HistoryStats> {
    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
    let total_plays = count("SELECT COUNT(*) FROM history");
    // completed：至少听了 1 秒；skipped：0 秒就切走的
    let completed = count("SELECT COUNT(*) FROM history WHERE seconds_played >= 1");
    // topTracks：按播放次数前 10（已删曲目不计）。
    // 艺人名必须 JOIN artists —— tracks 表**没有** artist 列。
    let mut stmt = conn.prepare(
        "SELECT h.track_id, t.title, ar.name, COUNT(*) AS plays
         FROM history h
         JOIN tracks t ON t.id = h.track_id
         LEFT JOIN artists ar ON ar.id = t.artist_id
         GROUP BY h.track_id ORDER BY plays DESC LIMIT 10",
    )?;
    let top: Vec<dto::history::HistoryTopTrack> = stmt
        .query_map([], |r| {
            Ok(dto::history::HistoryTopTrack {
                id: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
                play_count: r.get(3)?,
            })
        })?
        .filter_map(|r| r.ok())
        .collect();
    // played_at 存 unix 秒，出口换毫秒（与 totalMs 同单位）
    let first = conn
        .query_row("SELECT MIN(played_at) FROM history", [], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .unwrap_or(None);
    let last = conn
        .query_row("SELECT MAX(played_at) FROM history", [], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .unwrap_or(None);
    Ok(dto::history::HistoryStats {
        total_plays,
        total_ms: count("SELECT COALESCE(SUM(seconds_played),0) FROM history") * 1000,
        completed,
        skipped: total_plays - completed,
        first_play_at_ms: first.map(|s| s * 1000),
        last_play_at_ms: last.map(|s| s * 1000),
        top_tracks: top,
    })
}

#[tauri::command]
pub(crate) fn history_clear(
    state: State<'_, AppState>,
) -> Result<dto::history::HistoryCleared, dto::ApiError> {
    // 清历史必须与曲目统计列归零同事务（见 aiya_data::history::clear）
    state
        .db()
        .send(aiya_data::history::clear)
        .map_err(dto::ApiError::from)?;
    Ok(dto::history::HistoryCleared { cleared: true })
}

/* aiya-artwork 协议 */

#[cfg(test)]
mod tests {
    use super::*;

    /// 目录前缀归一化：小写 + 尾部分隔符。尾分隔符是命门——不带的话
    /// `D:\Music` 会误伤 `D:\Music Backup`（前缀字符串包含关系）。
    #[test]
    fn root_prefix_normalizes_case_and_separator() {
        assert_eq!(
            super::root_prefix_lower("D:\\CkMsr\\Music"),
            "d:\\ckmsr\\music\\"
        );
        assert_eq!(super::root_prefix_lower("d:/music/"), "d:/music/");
        assert_eq!(super::root_prefix_lower("  D:\\X  "), "d:\\x\\");
        assert_eq!(super::root_prefix_lower("D:\\"), "d:\\", "盘根不再补分隔符");
    }

    /// 前缀清除的完整语义：只删该目录下、不误伤兄弟目录（Music Backup）、
    #[test]
    fn prefix_prune_deletes_only_under_root_with_cascade() {
        let mut conn = aiya_data::db::open_in_memory().expect("内存库");
        for (id, path) in [
            ("t1", "D:\\CkMsr\\Music\\a.flac"),
            ("t2", "D:\\CkMsr\\Music Backup\\b.flac"),
            ("t3", "D:\\FM_Stations\\x.flac"),
        ] {
            conn.execute(
                "INSERT INTO tracks (id, title, title_norm, added_at, path, path_lower)
                 VALUES (?1, ?1, ?1, 0, ?2, ?3)",
                rusqlite::params![id, path, path.to_lowercase()],
            )
            .unwrap();
        }
        // t1 被歌单、队列、历史三方引用；t3 只进歌单（对照组）
        conn.execute("INSERT INTO playlists (id, name, name_norm, created_at, updated_at) VALUES ('p1','歌单','歌单',0,0)", [])
            .unwrap();
        for (pid, pos, tid) in [(1, 0, "t1"), (2, 1, "t3")] {
            conn.execute(
                "INSERT INTO playlist_items (id, playlist_id, track_id, position, added_at)
                 VALUES (?1, 'p1', ?2, ?3, 0)",
                rusqlite::params![format!("pi{pid}"), tid, pos],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO queue_items (position, track_id) VALUES (0, 't1')",
            [],
        )
        .unwrap();
        aiya_data::history::record(&mut conn, "t1", 1_700_000_000, 30).unwrap();

        // 统计：只有 t1 在 D:\CkMsr\Music 下
        let prefix = super::root_prefix_lower("D:\\CkMsr\\Music");
        assert_eq!(super::count_tracks_under_prefix(&conn, &prefix).unwrap(), 1);

        // 删除：1 行，t2/t3 幸存
        let removed = conn
            .execute(
                "DELETE FROM tracks WHERE substr(path_lower, 1, ?2) = ?1",
                rusqlite::params![prefix, prefix.chars().count() as i64],
            )
            .unwrap();
        assert_eq!(removed, 1);
        let left: Vec<String> = {
            let mut st = conn.prepare("SELECT id FROM tracks ORDER BY id").unwrap();
            let rows = st.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.map(|r| r.unwrap()).collect()
        };
        assert_eq!(left, vec!["t2".to_string(), "t3".to_string()]);

        // 级联：t1 的歌单项/队列项/历史都没了，t3 的歌单项还在
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM playlist_items WHERE track_id = 't1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM queue_items", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "队列项随曲目级联清除");
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "播放历史随曲目级联清除");
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM playlist_items WHERE track_id = 't3'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "不受影响的曲目歌单项必须保留");
    }

    /// 历史统计的 SQL 必须对真 schema 跑得通：列名对不上（tracks 表没有
    /// `t.artist` 这种列）prepare 直接报 "no such column"，命令恒返回
    /// internal，历史页永远是空态。这条测试锁住"能查出来 + 艺人名走 JOIN +
    /// 时间换毫秒"。
    #[test]
    fn history_stats_query_works_against_real_schema() {
        let mut conn = aiya_data::db::open_in_memory().expect("内存库");
        conn.execute(
            "INSERT INTO artists (id, name, name_norm) VALUES ('ar1','艺人','艺人')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tracks (id, title, title_norm, artist_id, added_at, path, path_lower)
             VALUES ('t1','标题','标题','ar1', 0, 'D:/m/a.flac', 'd:/m/a.flac')",
            [],
        )
        .unwrap();
        // 两条：一条听完、一条 0 秒切走
        aiya_data::history::record(&mut conn, "t1", 1_700_000_000, 30).unwrap();
        aiya_data::history::record(&mut conn, "t1", 1_700_000_600, 0).unwrap();

        let s = super::history_stats_from(&conn).expect("历史统计不能报错");
        assert_eq!(s.total_plays, 2);
        assert_eq!(s.completed, 1, "seconds_played >= 1 才算完成");
        assert_eq!(s.skipped, 1);
        // played_at 存秒、出口毫秒 —— 换算只在这一处
        assert_eq!(s.first_play_at_ms, Some(1_700_000_000_000));
        assert_eq!(s.last_play_at_ms, Some(1_700_000_600_000));
        assert_eq!(s.total_ms, 30_000);
        assert_eq!(s.top_tracks.len(), 1, "同一首曲目只占一行");
        assert_eq!(
            s.top_tracks[0].artist.as_deref(),
            Some("艺人"),
            "艺人名必须来自 JOIN"
        );
        assert_eq!(s.top_tracks[0].play_count, 2);
    }

    /// 空库也必须能查（初次启动、还没听过任何歌）：MIN/MAX 空结果集的
    /// `unwrap_or(None)` 兜底与 prepare 失败上抛两条路径，这条一起锚住。
    #[test]
    fn history_stats_handles_empty_library() {
        let conn = aiya_data::db::open_in_memory().expect("内存库");
        let s = super::history_stats_from(&conn).expect("空库也要能查");
        assert_eq!(s.total_plays, 0);
        assert_eq!(s.total_ms, 0);
        assert!(s.first_play_at_ms.is_none());
        assert!(s.top_tracks.is_empty());
    }
}
