//! playlist 域命令：歌单 CRUD/排序/导入导出（14 条）。

use std::path::PathBuf;

use tauri::{AppHandle, Manager, State};

use aiya_data::ids;
use aiya_data::playlist as playlist_repo;

use super::Json;
use crate::dto;
use crate::state::{now_secs, AppState};
use serde_json::json;

/// 摘要查询：行字段 + 3 个聚合子查询（曲目数 / 总时长 / 首个有封面的曲目）。
/// 顺序由 `sort_position`（0002 迁移新增）承载 —— 侧栏拖动排序要能持久化，
/// 靠 created_at 假装顺序的话重启就回到创建顺序。
///
/// 动态歌单（0003）：末两列带出 kind / rule_json，聚合子查询的结果由
/// 歌单摘要查询：末两列带出 kind / rule_json，聚合子查询按 playlist_items
/// 与手动歌单走完全相同的统计口径。
const PLAYLIST_SELECT: &str = "SELECT p.id, p.name, p.created_at, p.updated_at, p.sort_position, p.kind, p.rule_json,
       (SELECT COUNT(*) FROM playlist_items pi JOIN tracks t ON t.id = pi.track_id
         WHERE pi.playlist_id = p.id),
       (SELECT COALESCE(SUM(t.duration_ms),0) FROM playlist_items pi JOIN tracks t ON t.id = pi.track_id
         WHERE pi.playlist_id = p.id),
       (SELECT t2.artwork_id FROM playlist_items pi2 JOIN tracks t2 ON t2.id = pi2.track_id
         WHERE pi2.playlist_id = p.id ORDER BY pi2.position LIMIT 1)
  FROM playlists p";

/// 一行 → 摘要。时间列是 **unix 秒**，在出口处换毫秒并改名
/// （`createdAtMs`）——DB 不动，换算只发生在这一处。
fn playlist_row(r: &rusqlite::Row) -> rusqlite::Result<dto::playlist::PlaylistSummary> {
    Ok(dto::playlist::PlaylistSummary {
        id: r.get(0)?,
        name: r.get(1)?,
        // schema v1 没有 description 列，恒 null（字段留着是为了形状不变）
        description: None,
        kind: r.get(5)?,
        rule_json: r.get(6)?,
        created_at_ms: r.get::<_, i64>(2)? * 1000,
        updated_at_ms: r.get::<_, i64>(3)? * 1000,
        sort_position: r.get(4)?,
        track_count: r.get(7)?,
        duration_ms: r.get(8)?,
        artwork_id: r.get(9)?,
    })
}

fn playlist_summary_by_id(
    conn: &rusqlite::Connection,
    id: &str,
) -> rusqlite::Result<Option<dto::playlist::PlaylistSummary>> {
    let sql = format!("{PLAYLIST_SELECT} WHERE p.id = ?1");
    match conn.query_row(&sql, [id], playlist_row) {
        Ok(v) => Ok(Some(v)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

fn playlist_list_all(
    conn: &rusqlite::Connection,
) -> aiya_data::DbResult<Vec<dto::playlist::PlaylistSummary>> {
    let sql = format!("{PLAYLIST_SELECT} ORDER BY p.sort_position ASC, p.created_at ASC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], playlist_row)?;
    let mut out = Vec::new();
    for r in rows {
        let summary = r?;
        out.push(summary);
    }
    Ok(out)
}

/// 写命令统一骨架：闭包 `None` 表示"歌单不存在" → `notFound`。
///
/// 歌单不存在是**可预期**的结果（另一个窗口删掉了、拖拽时列表过期），
/// 所以走 `Err` 而不是 `Ok(null)`：UI 那边据此提示"歌单已被删除"，
/// 而不是把 null 当成空歌单渲染出一堆 `undefined`。
fn playlist_write<T, F>(state: &State<'_, AppState>, f: F) -> Result<T, dto::ApiError>
where
    F: FnOnce(&mut rusqlite::Connection) -> aiya_data::DbResult<Option<T>> + Send + 'static,
    T: Send + 'static,
{
    match state.db().send(f) {
        Ok(Some(v)) => Ok(v),
        Ok(None) => Err(dto::ApiError::not_found("playlist not found")),
        Err(e) => Err(dto::ApiError::from(e)),
    }
}

#[tauri::command]
pub(crate) fn playlist_list(
    state: State<'_, AppState>,
) -> Result<Vec<dto::playlist::PlaylistSummary>, dto::ApiError> {
    state
        .db()
        .send(|conn| playlist_list_all(conn))
        .map_err(dto::ApiError::from)
}

#[tauri::command]
pub(crate) fn playlist_detail(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<dto::playlist::PlaylistSummary>, dto::ApiError> {
    state
        .db()
        .send(move |conn| playlist_summary_by_id(conn, &id).map_err(aiya_data::DbError::Sql))
        .map_err(dto::ApiError::from)
}

#[tauri::command]
pub(crate) fn playlist_create(
    state: State<'_, AppState>,
    name: String,
    track_ids: Option<Vec<String>>,
    rule: Option<Json>,
) -> Result<dto::playlist::PlaylistSummary, dto::ApiError> {
    let name = playlist_repo::sanitize_name(&name)
        .map_err(|e| dto::ApiError::invalid_arg(e.to_string()))?;
    // 歌单 id 由名字派生（同名即同一歌单，重复创建不重复建行）
    let pid = ids::playlist_id(&name);
    let now = now_secs();
    // 带 rule = 动态歌单：规则入库前编译校验；track_ids 忽略
    // （动态歌单不物化曲目，UI 也不会同时给）
    if let Some(rule) = rule {
        playlist_write(&state, move |conn| {
            playlist_repo::create_smart(conn, &pid, &name, &rule, now)?;
            Ok(Some(
                playlist_summary_by_id(conn, &pid)
                    .map_err(aiya_data::DbError::Sql)?
                    .ok_or_else(|| {
                        aiya_data::DbError::Custom("playlist not readable after creation".into())
                    })?,
            ))
        })
    } else {
        let track_ids = track_ids.unwrap_or_default();
        let pid_for_db = pid.clone();
        playlist_write(&state, move |conn| {
            playlist_repo::create(conn, &pid_for_db, &name, &track_ids, now)?;
            // 建完读不到 = 事务里出了意料之外的事，不是"歌单不存在"
            Ok(Some(
                playlist_summary_by_id(conn, &pid_for_db)
                    .map_err(aiya_data::DbError::Sql)?
                    .ok_or_else(|| {
                        aiya_data::DbError::Custom("playlist not readable after creation".into())
                    })?,
            ))
        })
    }
}

/// 更新动态歌单的规则（统一模态框"编辑"的保存动作之一）。
#[tauri::command]
pub(crate) fn playlist_set_rule(
    state: State<'_, AppState>,
    id: String,
    rule: Json,
) -> Result<dto::playlist::PlaylistSummary, dto::ApiError> {
    let now = now_secs();
    playlist_write(&state, move |conn| {
        match playlist_repo::set_rule(conn, &id, &rule, now) {
            Ok(true) => {}
            Ok(false) => return Ok(None),
            // 手动歌单设规则是 UI 的 bug（编辑入口只对动态歌单开），明确报错
            Err(e) => return Err(e),
        }
        playlist_summary_by_id(conn, &id).map_err(aiya_data::DbError::Sql)
    })
}

/// 刷新动态歌单：重跑规则，只追加新命中的曲目（已在表内的原位不动，
/// 已不匹配的也不删）。返回本次新增数与刷新后总数。
#[tauri::command]
pub(crate) fn playlist_refresh(
    state: State<'_, AppState>,
    id: String,
) -> Result<dto::playlist::PlaylistRefresh, dto::ApiError> {
    let now = now_secs();
    state
        .db()
        .send(move |conn| {
            let Some(outcome) = playlist_repo::refresh_smart(conn, &id, now)? else {
                return Ok(None);
            };
            Ok(Some(dto::playlist::PlaylistRefresh {
                added: outcome.added,
                total: outcome.total,
            }))
        })
        .map_err(dto::ApiError::from)
        .and_then(|inner| match inner {
            Some(v) => Ok(v),
            None => Err(dto::ApiError::not_found("smart playlist not found")),
        })
}

#[tauri::command]
pub(crate) fn playlist_rename(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<dto::playlist::PlaylistSummary, dto::ApiError> {
    let name = playlist_repo::sanitize_name(&name)
        .map_err(|e| dto::ApiError::invalid_arg(e.to_string()))?;
    let now = now_secs();
    playlist_write(&state, move |conn| {
        if !playlist_repo::rename(conn, &id, &name, now)? {
            return Ok(None);
        }
        playlist_summary_by_id(conn, &id).map_err(aiya_data::DbError::Sql)
    })
}

#[tauri::command]
pub(crate) fn playlist_delete(
    state: State<'_, AppState>,
    id: String,
) -> Result<dto::playlist::PlaylistDeleted, dto::ApiError> {
    state
        .db()
        .send(move |conn| {
            let deleted = playlist_repo::delete(conn, &id)?;
            Ok(dto::playlist::PlaylistDeleted { deleted })
        })
        .map_err(dto::ApiError::from)
}

/// 侧栏拖动排序。返回排序后的完整列表（UI 直接替换，省一次 roundtrip）。
#[tauri::command]
pub(crate) fn playlist_reorder(
    state: State<'_, AppState>,
    from: i64,
    to: i64,
) -> Result<Vec<dto::playlist::PlaylistSummary>, dto::ApiError> {
    state
        .db()
        .send(move |conn| {
            playlist_repo::reorder_playlists(conn, from, to)?;
            playlist_list_all(conn)
        })
        .map_err(dto::ApiError::from)
}

#[tauri::command]
pub(crate) fn playlist_add_tracks(
    state: State<'_, AppState>,
    id: String,
    track_ids: Vec<String>,
) -> Result<dto::playlist::PlaylistAddResult, dto::ApiError> {
    let now = now_secs();
    playlist_write(&state, move |conn| {
        let Some(outcome) = playlist_repo::add_tracks(conn, &id, &track_ids, now)? else {
            return Ok(None);
        };
        let summary = playlist_summary_by_id(conn, &id)
            .map_err(aiya_data::DbError::Sql)?
            .ok_or_else(|| {
                aiya_data::DbError::Custom("playlist row missing after transaction".into())
            })?;
        Ok(Some(dto::playlist::PlaylistAddResult {
            added: outcome.added,
            skipped: outcome.skipped,
            summary,
        }))
    })
}

#[tauri::command]
pub(crate) fn playlist_remove_at(
    state: State<'_, AppState>,
    id: String,
    position: i64,
) -> Result<dto::playlist::PlaylistSummary, dto::ApiError> {
    let now = now_secs();
    playlist_write(&state, move |conn| {
        if playlist_repo::remove_at(conn, &id, position, now)?.is_none() {
            return Ok(None);
        }
        playlist_summary_by_id(conn, &id).map_err(aiya_data::DbError::Sql)
    })
}

#[tauri::command]
pub(crate) fn playlist_move(
    state: State<'_, AppState>,
    id: String,
    from: i64,
    to: i64,
) -> Result<dto::playlist::PlaylistSummary, dto::ApiError> {
    let now = now_secs();
    playlist_write(&state, move |conn| {
        if playlist_repo::move_item(conn, &id, from, to, now)?.is_none() {
            return Ok(None);
        }
        playlist_summary_by_id(conn, &id).map_err(aiya_data::DbError::Sql)
    })
}

#[tauri::command]
pub(crate) fn playlist_clear(
    state: State<'_, AppState>,
    id: String,
) -> Result<dto::playlist::PlaylistSummary, dto::ApiError> {
    let now = now_secs();
    playlist_write(&state, move |conn| {
        if !playlist_repo::clear(conn, &id, now)? {
            return Ok(None);
        }
        playlist_summary_by_id(conn, &id).map_err(aiya_data::DbError::Sql)
    })
}

/* m3u / m3u8 导入导出 */

/// 导入 m3u/m3u8 为歌单。`path = None` 时弹系统文件选择框（UI 默认路径），
/// `Some(path)` 直接导入（测试与恢复用）。歌单名 = 文件名去扩展名，
/// 与 `playlist_create` 同规则派生 id——同名重复导入 = 追加 + 去重，不重复建行。
///
/// 错误语义：
/// - 非 UTF-8 → `unsupported`（GBK 不做自动探测）
/// - 含 `#EXT-X-` 标签 → `unsupported`（HLS 流媒体 manifest 不是静态歌单，
///   该走 FM 频道功能）
/// - 一条都匹配不上 → **不是错误**，回 `playlist = null` + 完整 unmatched 清单
///   （清单是用户唯一的排查依据，塞进 ApiError 的 detail 就送不到结构化字段了）。
///   库里没扫过、路径全错、含 `..` 之类陷阱的，都走这一条。
#[tauri::command]
pub(crate) async fn playlist_import(
    app: AppHandle,
    path: Option<String>,
) -> Result<dto::playlist::PlaylistImportResult, dto::ApiError> {
    use tauri_plugin_dialog::DialogExt;

    // 文件选择必须离开主线程（tauri-plugin-dialog 的 blocking API 主线程死锁，
    // 同 library_choose_root 的 P1 修正）
    let picked = match path {
        Some(p) => Some(PathBuf::from(p)),
        None => {
            let dialog_app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                dialog_app
                    .dialog()
                    .file()
                    .add_filter("Playlists (m3u/m3u8)", &["m3u", "m3u8"])
                    .blocking_pick_file()
                    .and_then(|p| p.as_path().map(|pp| pp.to_path_buf()))
            })
            .await
            .unwrap_or(None)
        }
    };
    let Some(file) = picked else {
        return Ok(dto::playlist::PlaylistImportResult {
            playlist: None,
            matched: 0,
            duplicates: 0,
            unmatched: Vec::new(),
        });
    };

    let bytes = std::fs::read(&file).map_err(|e| {
        dto::ApiError::new(
            dto::ApiErrorCode::Io,
            format!("failed to read playlist file: {e}"),
        )
    })?;
    let text = String::from_utf8(bytes).map_err(|_| {
        dto::ApiError::new(
            dto::ApiErrorCode::Unsupported,
            "file is not UTF-8 encoded; save it as UTF-8",
        )
    })?;

    let base_dir = file
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();
    let entries =
        aiya_data::playlist_io::parse_playlist(&text, &base_dir).map_err(|e| match e {
            aiya_data::playlist_io::ParseFailure::HlsManifest { tag } => dto::ApiError::new(
                dto::ApiErrorCode::Unsupported,
                format!("HLS stream manifest: open it from the Live page (#{tag})"),
            ),
            aiya_data::playlist_io::ParseFailure::Empty => {
                dto::ApiError::invalid_arg("playlist file is empty")
            }
        })?;

    // 匹配：path_lower 精确对账（对账键与扫描器一致，见 0003 迁移）。斜杠方向都收：m3u 里常见的 "D:/m/a.flac"
    // 与扫描落库的 "D:\m\a.flac" 是同一个文件，失败在斜杠上等于白匹配。
    let state = app
        .try_state::<AppState>()
        .ok_or_else(|| dto::ApiError::internal("app state unavailable"))?;
    let file_for_ids = file.to_string_lossy().into_owned();
    let result: aiya_data::DbResult<dto::playlist::PlaylistImportResult> =
        state.db().send(move |conn| {
            let mut by_path_lower: std::collections::HashMap<String, String> =
                std::collections::HashMap::new();
            {
                let mut stmt = conn.prepare("SELECT path_lower, id FROM tracks")?;
                let rows =
                    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
                for row in rows {
                    let (k, v) = row?;
                    by_path_lower.insert(k, v);
                }
            }
            let lookup = |target: &std::path::Path| -> Option<String> {
                let s = target.to_string_lossy();
                by_path_lower
                    .get(&s.to_lowercase())
                    .cloned()
                    .or_else(|| {
                        by_path_lower
                            .get(&s.replace('/', "\\").to_lowercase())
                            .cloned()
                    })
                    .or_else(|| {
                        by_path_lower
                            .get(&s.replace('\\', "/").to_lowercase())
                            .cloned()
                    })
            };

            let mut matched_ids: Vec<String> = Vec::new();
            let mut unmatched = Vec::new();
            for e in &entries {
                match lookup(&e.target) {
                    Some(id) => matched_ids.push(id),
                    None => unmatched.push(dto::playlist::PlaylistImportUnmatched {
                        line: e.line as i64,
                        raw: e.raw.clone(),
                        reason: "notFound".into(),
                    }),
                }
            }
            if matched_ids.is_empty() {
                // 一条都没匹配上：这是**正常结果**不是库错误（早期版本借 DbError::Custom 的文案再 contains 判回来，等于自己造了个
                // "解析文案"的反模式）。不建空歌单，清单原样带回去让 UI 说话。
                return Ok(dto::playlist::PlaylistImportResult {
                    playlist: None,
                    matched: 0,
                    duplicates: 0,
                    unmatched,
                });
            }

            // 歌单名 = 文件名去扩展名（create 内部已做去重/幂等）
            let name = file_stem_name(&file_for_ids);
            let pid = ids::playlist_id(&name);
            let now = now_secs();
            let outcome = playlist_repo::create(conn, &pid, &name, &matched_ids, now)?;
            let summary = playlist_summary_by_id(conn, &pid)
                .map_err(aiya_data::DbError::Sql)?
                .ok_or_else(|| {
                    aiya_data::DbError::Custom("playlist not readable after import".into())
                })?;
            Ok(dto::playlist::PlaylistImportResult {
                playlist: Some(summary),
                matched: outcome.added,
                duplicates: outcome.skipped,
                unmatched,
            })
        });
    result.map_err(dto::ApiError::from)
}

/// 文件名去扩展名，导入歌单名的唯一来源。
fn file_stem_name(file_path: &str) -> String {
    std::path::Path::new(file_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Imported playlist".into())
}

/// 导出歌单为 m3u/m3u8。
/// - `format`: "m3u8"（默认）| "m3u" —— 内容相同，都是 UTF-8（D5 不做 GBK），
///   只有扩展名约定不同，所以作者自己在 `path` 里给扩展名
/// - `style`: "absolute"（默认）| "relative" —— 相对路径锚定导出文件所在目录
/// - `encoding`: 只收 "utf8"（参数位留给将来 GBK，D5）
///
/// 越界值一律 `invalid_arg`（静默回默认更害人：用户以为导出成了 m3u8）。
///
/// 为什么是 `async`：Tauri 的同步命令在**主线程**执行（命令宏默认
/// `ExecutionContext::Blocking`），而这个命令要跨线程等 DB worker 再写盘——
/// 扫描跑着的时候点导出会把窗口冻住。改成 async 就落到达 async runtime 上。
#[tauri::command]
pub(crate) async fn playlist_export(
    state: State<'_, AppState>,
    id: String,
    path: String,
    format: Option<String>,
    style: Option<String>,
    encoding: Option<String>,
) -> Result<dto::playlist::PlaylistExportResult, dto::ApiError> {
    if let Some(enc) = encoding.as_deref() {
        if enc != "utf8" {
            return Err(dto::ApiError::invalid_arg(format!(
                "unsupported export encoding: {enc}"
            )));
        }
    }
    let relative = match style.as_deref() {
        None | Some("absolute") => false,
        Some("relative") => true,
        Some(other) => {
            return Err(dto::ApiError::invalid_arg(format!(
                "unknown export style: {other}"
            )))
        }
    };
    match format.as_deref() {
        None | Some("m3u8") | Some("m3u") => (),
        Some(other) => {
            return Err(dto::ApiError::invalid_arg(format!(
                "unknown export format: {other}"
            )))
        }
    };

    let out_path = PathBuf::from(&path);
    let base_dir = out_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let items: Vec<aiya_data::playlist_io::ExportItem> = state
        .db()
        .send(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT t.path, t.title, t.duration_ms, ar.name
                 FROM playlist_items pi
                 JOIN tracks t ON t.id = pi.track_id
                 LEFT JOIN artists ar ON ar.id = t.artist_id
                 WHERE pi.playlist_id = ?1
                 ORDER BY pi.position ASC, pi.id ASC",
            )?;
            let rows = stmt.query_map([id], |r| {
                Ok(aiya_data::playlist_io::ExportItem {
                    path: r.get(0)?,
                    title: r.get(1)?,
                    duration_ms: r.get(2)?,
                    artist: r.get(3)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .map_err(dto::ApiError::from)?;

    if items.is_empty() {
        return Err(dto::ApiError::invalid_arg("playlist is empty"));
    }
    let text = aiya_data::playlist_io::render_playlist(&items, &base_dir, relative);
    let count = items.len() as i64;
    std::fs::write(&out_path, text).map_err(|e| {
        dto::ApiError::new(
            dto::ApiErrorCode::Io,
            format!("failed to write export file: {e}"),
        )
    })?;
    Ok(dto::playlist::PlaylistExportResult { path, count })
}


#[cfg(test)]
mod tests {
    use super::*;

    /// 歌单摘要的三个聚合子查询 + 秒→毫秒换算。
    ///
    /// 秒→毫秒换算写反的话 UI 会把 1970 年显示成"创建时间"，而且是静默的；
    /// 字段与换算一起锁在断言里。
    #[test]
    fn playlist_summary_counts_items_and_converts_to_ms() {
        let mut conn = aiya_data::db::open_in_memory().expect("内存库");
        for (id, dur, art) in [("t1", 100_000i64, Some("art1")), ("t2", 20_000, None)] {
            conn.execute(
                "INSERT INTO tracks (id, title, title_norm, duration_ms, added_at, artwork_id,
                                     path, path_lower)
                 VALUES (?1, ?1, ?1, ?2, 0, ?3, ?4, ?4)",
                rusqlite::params![id, dur, art, format!("D:/m/{id}.flac")],
            )
            .unwrap();
        }
        let now = 1_700_000_000i64; // unix 秒
        aiya_data::playlist::create(
            &mut conn,
            "pl1",
            "通勤",
            &["t1".to_string(), "t2".to_string()],
            now,
        )
        .unwrap();

        let all = crate::playlist_list_all(&conn).expect("歌单列表不能报错");
        assert_eq!(all.len(), 1);
        let p = &all[0];
        assert_eq!(p.name, "通勤");
        // 聚合：两首、时长求和、封面取第一首有的那张
        assert_eq!(p.track_count, 2);
        assert_eq!(p.duration_ms, 120_000);
        assert_eq!(p.artwork_id.as_deref(), Some("art1"));
        // 时间：DB 存秒、出口毫秒
        assert_eq!(p.created_at_ms, now * 1000);
        assert!(p.updated_at_ms >= p.created_at_ms);

        let one = super::playlist_summary_by_id(&conn, "pl1")
            .expect("单查不能报错")
            .expect("歌单存在");
        assert_eq!(one.id, "pl1");
        // 不存在返回 None（命令层映射成 null，不是错误）
        assert!(super::playlist_summary_by_id(&conn, "nope")
            .unwrap()
            .is_none());
    }

    /// 零匹配是动态歌单的常态（规则先建、曲目后进）：摘要读取不得因
    /// 封面子查询空结果集而报 QueryReturnedNoRows——那会把"创建成功
    /// 但摘要失败"炸成整个命令的内部错误，歌单建了 UI 却不刷新
    #[test]
    fn smart_summary_survives_zero_matches() {
        let mut conn = aiya_data::db::open_in_memory().expect("内存库");
        let rule = serde_json::json!({
            "all": [{"field": "album", "op": "contains", "value": "不存在的专辑"}],
            "sort": "title",
            "direction": "asc"
        });
        aiya_data::playlist::create_smart(&mut conn, "sp0", "空结果歌单", &rule, 0).unwrap();
        let summary = super::playlist_summary_by_id(&conn, "sp0")
            .expect("零匹配不得报错")
            .expect("歌单行必须存在");
        assert_eq!(summary.track_count, 0);
        assert_eq!(summary.duration_ms, 0);
        assert_eq!(summary.artwork_id, None);
    }

    /// 有匹配时摘要口径正确：计数来自规则实时查询，封面取排序后第一个
    /// （本例曲目无封面 → None 而不是报错）。
    #[test]
    fn smart_summary_counts_real_matches() {
        let mut conn = aiya_data::db::open_in_memory().expect("内存库");
        conn.execute(
            "INSERT INTO tracks (id, title, title_norm, added_at, path, path_lower, genre_norm, duration_ms)
             VALUES ('t1', 'A', 'a', 0, 'D:/m/a.flac', 'd:/m/a.flac', 'pop', 120000)",
            [],
        )
        .unwrap();
        let rule = serde_json::json!({
            "all": [{"field": "genre", "op": "eq", "value": "Pop"}],
            "sort": "title",
            "direction": "asc"
        });
        aiya_data::playlist::create_smart(&mut conn, "sp1", "流行", &rule, 0).unwrap();
        let summary = super::playlist_summary_by_id(&conn, "sp1")
            .expect("有匹配不得报错")
            .expect("歌单行必须存在");
        assert_eq!(summary.track_count, 1);
        assert_eq!(summary.duration_ms, 120000);
        assert_eq!(summary.artwork_id, None);
    }
}
