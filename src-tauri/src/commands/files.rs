//! files 域命令：歌单/多选文件搬运（移动/拷贝，docs/84）。
//!
//! 引擎在 `aiya-data::transfer`（Linux CI 双平台真测），这里只做三件事：
//! ① scope 解析（DB 取路径清单，missing 条目交给引擎计 skip）；② 任务槽
//! 占用/摘牌（全局单任务真源，重复 start 回 `Busy`）；③ spawn_blocking
//! 执行 + 进度/终态事件。
//!
//! 事件通道：`files:progress`（每文件一帧）/ `files:done`（终态 receipt），
//! 形状在 `dto::files`。移动完成后**不**自动触发扫描——前端收到 `files:done`
//! 且 mode=move 时调既有 `library_scan`（docs/84 §1-3，relocate 对账在扫描里）。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::Value;
use tauri::{AppHandle, Emitter, State};

use aiya_data::transfer as engine;

use super::Json;
use crate::dto;
use crate::state::{AppState, FileJob};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 搬运动作。越界值一律 invalid_arg（与 playlist_export 同口径：静默回默认
/// 更害人——用户以为导出成了移动）。
fn parse_mode(v: Option<&str>) -> Result<engine::TransferMode, dto::ApiError> {
    match v {
        None | Some("copy") => Ok(engine::TransferMode::Copy),
        Some("move") => Ok(engine::TransferMode::Move),
        Some(other) => Err(dto::ApiError::invalid_arg(format!(
            "unknown transfer mode: {other}"
        ))),
    }
}

/// 同名冲突策略。默认 rename（顺序追加）：比静默跳过更接近"整理完成"的预期。
fn parse_policy(v: Option<&str>) -> Result<engine::NamePolicy, dto::ApiError> {
    match v {
        None | Some("rename") => Ok(engine::NamePolicy::Rename),
        Some("skip") => Ok(engine::NamePolicy::Skip),
        Some(other) => Err(dto::ApiError::invalid_arg(format!(
            "unknown name policy: {other}"
        ))),
    }
}

enum Scope {
    Playlist(String),
    Tracks(Vec<String>),
}

fn parse_scope(v: &Json) -> Result<Scope, dto::ApiError> {
    let kind = v
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| dto::ApiError::invalid_arg("scope.kind missing"))?;
    match kind {
        "playlist" => {
            let id = v
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| dto::ApiError::invalid_arg("scope.id missing"))?;
            Ok(Scope::Playlist(id.to_string()))
        }
        "tracks" => {
            let ids = v
                .get("ids")
                .and_then(Value::as_array)
                .ok_or_else(|| dto::ApiError::invalid_arg("scope.ids missing"))?;
            let ids: Vec<String> = ids
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            if ids.is_empty() {
                return Err(dto::ApiError::invalid_arg("scope.ids is empty"));
            }
            Ok(Scope::Tracks(ids))
        }
        other => Err(dto::ApiError::invalid_arg(format!(
            "unknown scope kind: {other}"
        ))),
    }
}

/// scope → 源路径清单。歌单按物化顺序（动态歌单也是 playlist_items，
/// 语义 = "这一份当下"）；tracks 逐 id 点查，库里没有的 id 直接略过
/// （missing 口径归引擎统一计 skip）。
fn resolve_paths(state: &AppState, scope: &Scope) -> Result<Vec<PathBuf>, dto::ApiError> {
    match scope {
        Scope::Playlist(id) => {
            let id = id.clone();
            let paths: Vec<String> = state
                .db()
                .send(move |conn| {
                    let mut stmt = conn.prepare(
                        "SELECT t.path FROM playlist_items pi
                         JOIN tracks t ON t.id = pi.track_id
                         WHERE pi.playlist_id = ?1
                         ORDER BY pi.position ASC, pi.id ASC",
                    )?;
                    let rows = stmt.query_map([id.as_str()], |r| r.get::<_, String>(0))?;
                    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
                })
                .map_err(dto::ApiError::from)?;
            Ok(paths.into_iter().map(PathBuf::from).collect())
        }
        Scope::Tracks(ids) => {
            let ids = ids.clone();
            let paths: Vec<Option<String>> = state
                .db()
                .send(move |conn| {
                    Ok(ids
                        .iter()
                        .map(|id| {
                            conn.query_row(
                                "SELECT path FROM tracks WHERE id = ?1",
                                [id.as_str()],
                                |r| r.get::<_, String>(0),
                            )
                            .ok()
                        })
                        .collect())
                })
                .map_err(dto::ApiError::from)?;
            Ok(paths.into_iter().flatten().map(PathBuf::from).collect())
        }
    }
}

/// 受理一个搬运任务。目录选择在 UI 侧走 `tauri-plugin-dialog` 的 JS API
/// （capabilities 已放行 `dialog:default`），这里只收最终路径——不复制
/// playlist_import 的 Rust 侧 blocking dialog 范式（那是主线程死锁逼出来的，
/// 本命令没有这个约束）。
///
/// 可选项收 `Json`（仓库参数约定：复合对象不进命令签名，见 client.ts 头注），
/// 也顺带避开 too_many_arguments：mode / includeLyrics / namePolicy / folder
/// 本来就是同一组 options。
#[tauri::command]
pub(crate) async fn file_transfer_start(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: Json,
    target_dir: String,
    options: Option<Json>,
) -> Result<dto::files::FileTransferStarted, dto::ApiError> {
    let options = options.unwrap_or(Value::Null);
    let get_str = |key: &str| options.get(key).and_then(Value::as_str).map(str::to_string);
    let engine_mode = parse_mode(get_str("mode").as_deref())?;
    let policy = parse_policy(get_str("namePolicy").as_deref())?;
    let include_lyrics = options
        .get("includeLyrics")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let folder = get_str("folder");
    if target_dir.trim().is_empty() {
        return Err(dto::ApiError::invalid_arg("target directory is empty"));
    }
    let scope = parse_scope(&scope)?;

    let paths = resolve_paths(&state, &scope)?;

    // 全局单任务闸：check + insert 必须同一持锁段（分两段的话，并发 start
    // 会互相顶掉对方的牌，出现两个执行线程、一个槽）。计划构建也放在持锁段
    // 里：build_plan 有落盘副作用（create_dir_all），放在闸外的话，并发第二
    // 个 start 回了 Busy 却已经在目标盘建出空文件夹（审查发现 ③）。持锁期间
    // 只有纯内存 + 快速 fs 存在性检查，cancel/state 不会被挡出可感知延迟。
    // 占用失败回 Busy，前端据此把弹窗切"占用视图"。
    let job_slot = Arc::clone(&state.file_job);
    let (job_id, cancel, progress, planned, folder_out, plan) = {
        let mut slot = lock(&job_slot);
        if slot.is_some() {
            return Err(dto::ApiError::new(
                dto::ApiErrorCode::Busy,
                "another file transfer is already running",
            ));
        }
        let plan = engine::build_plan(
            engine_mode,
            policy,
            &paths,
            Path::new(&target_dir),
            include_lyrics,
            folder.as_deref(),
        )
        .map_err(|e| match e {
            engine::TransferError::EmptyName => {
                dto::ApiError::invalid_arg("playlist name is empty after sanitizing")
            }
            engine::TransferError::Target(m) => dto::ApiError::new(dto::ApiErrorCode::Io, m),
        })?;
        if plan.entries.is_empty() {
            return Err(dto::ApiError::invalid_arg(
                "nothing to transfer: all sources missing or conflicting",
            ));
        }
        // 回传给 UI 的是**清洗后**的一级文件夹名（取自 plan.root，与实际落盘
        // 一致；DTO 注释承诺的就是它——原始入参可能含非法字符）
        let folder_out = folder.as_ref().and_then(|_| {
            plan.root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        });
        let job_id = aiya_data::ids::job_id();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(dto::files::FileTransferState {
            job_id: job_id.clone(),
            done: 0,
            total: plan.entries.len() as i64,
            current_file: None,
        }));
        *slot = Some(FileJob {
            id: job_id.clone(),
            cancel: Arc::clone(&cancel),
            progress: Arc::clone(&progress),
        });
        (
            job_id,
            cancel,
            progress,
            plan.entries.len() as i64,
            folder_out,
            plan,
        )
    };

    let app2 = app.clone();
    let slot_for_thread = Arc::clone(&job_slot);
    let id_for_thread = job_id.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let summary = engine::run_transfer(
            &plan,
            |p| {
                let snap = dto::files::FileTransferState {
                    job_id: id_for_thread.clone(),
                    done: p.done as i64,
                    total: p.total as i64,
                    current_file: if p.current.is_empty() {
                        None
                    } else {
                        Some(p.current.clone())
                    },
                };
                *lock(&progress) = snap.clone();
                let _ = app2.emit("files:progress", snap);
            },
            &cancel,
        );
        // 摘牌：只摘自己的牌（防御式比对 id；单任务设计下不可能被顶掉）
        {
            let mut slot = lock(&slot_for_thread);
            if slot.as_ref().map(|j| j.id.as_str()) == Some(id_for_thread.as_str()) {
                *slot = None;
            }
        }
        let receipt = dto::files::FileTransferDone {
            job_id: id_for_thread.clone(),
            mode: match plan.mode {
                engine::TransferMode::Copy => "copy",
                engine::TransferMode::Move => "move",
            }
            .to_string(),
            target_dir: plan.root.display().to_string(),
            transferred: summary.transferred as i64,
            lrc_transferred: summary.lrc_transferred as i64,
            renamed: summary
                .renamed_files
                .into_iter()
                .map(|r| dto::files::FileTransferRename {
                    from: r.from,
                    to: r.to,
                })
                .collect(),
            skipped: summary.skipped_files,
            cancelled: summary.cancelled,
            failures: summary
                .failed
                .into_iter()
                .map(|f| dto::files::FileTransferFailure {
                    path: f.path,
                    reason: f.reason,
                })
                .collect(),
        };
        let _ = app2.emit("files:done", receipt);
    });

    Ok(dto::files::FileTransferStarted {
        job_id,
        planned,
        folder: folder_out,
    })
}

/// 请求取消。任务已结束 / id 不符 = 幂等成功（`cancelled: false`），
/// UI 不需要为竞态兜底。
#[tauri::command]
pub(crate) async fn file_transfer_cancel(
    state: State<'_, AppState>,
    job_id: String,
) -> Result<dto::files::FileTransferCancelled, dto::ApiError> {
    let slot = lock(&state.file_job);
    let cancelled = slot.as_ref().is_some_and(|j| j.id == job_id);
    if let Some(job) = slot.as_ref().filter(|j| j.id == job_id) {
        job.cancel.store(true, Ordering::Relaxed);
    }
    Ok(dto::files::FileTransferCancelled { cancelled })
}

/// 进度快照。空闲返回 null（UI 据此开新任务面板而不是续显旧任务）。
#[tauri::command]
pub(crate) async fn file_transfer_state(
    state: State<'_, AppState>,
) -> Result<Option<dto::files::FileTransferState>, dto::ApiError> {
    let slot = lock(&state.file_job);
    Ok(slot.as_ref().map(|j| lock(&j.progress).clone()))
}

/// 打开搬运目标文件夹（完成汇总的"打开目标文件夹"，docs/84 §2-3）。
/// 不走错误通道：打开失败不该弹错误框，`revealed: false` + reason 话说明白
/// 即可（与 library_reveal_track 同口径）。target_dir 来自 files:done 的
/// receipt，但命令侧不信任它——落盘校验目录存在后才拉 explorer。
#[tauri::command]
pub(crate) async fn file_transfer_open_target(
    target_dir: String,
) -> Result<dto::library::RevealResult, dto::ApiError> {
    let dir = PathBuf::from(&target_dir);
    if !dir.is_dir() {
        return Err(dto::ApiError::invalid_arg(
            "target directory does not exist",
        ));
    }
    let revealed = crate::proc::open_in_explorer(&dir);
    Ok(dto::library::RevealResult {
        revealed,
        reason: if revealed {
            None
        } else {
            Some("failed to launch explorer".into())
        },
    })
}

/// 回收站删除（docs/85）：曲目菜单「删除文件」。同步短任务——回收站删除
/// 是同卷 rename 级操作（几百首也在秒级），不进搬运任务槽、无进度事件；
/// 与搬运互不干扰（搬运弹窗进行中也可以删）。
///
/// 语义（用户拍板 docs/85 §0）：仅回收站（`trash` crate，Windows 走
/// IFileOperation，资源管理器 Delete 键同款）；删除成功的文件**同时移出
/// 曲库**（删 tracks 行，playlist_items/history 外键级联 + 队列摘除，镜像
/// `library_remove_tracks`）。
///
/// 正在播放的曲目在删除集里：先摘队列再动回收站。`QueueOp::Remove` 命中
/// 当前曲的归约语义就是主流播放器的行为——自动切到下一曲（队列清空则
/// 停止）。不先切走必败于占用锁：audio host 的 `std::fs::File::open`
/// share mode 不含 FILE_SHARE_DELETE（os error 32）。切歌是异步的（停流→
/// 关句柄在 audio host 侧），第一拍可能仍锁着，对刚才是当前曲的那首重试
/// 一拍；仍失败进失败明细、保留库行，不静默。失败但队列已摘的边角：该曲
/// 从队列消失却还在库里，下次切歌/重扫自然对齐——比反过来（先删行再切，
/// 失败了行没了文件还在）代价小得多。
#[tauri::command]
pub(crate) async fn file_delete_tracks(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<String>,
) -> Result<dto::files::FileDeleteDone, dto::ApiError> {
    if track_ids.is_empty() {
        return Err(dto::ApiError::invalid_arg("no track ids given"));
    }

    // 当前曲在删除集里 → 先摘队列（Remove 命中当前曲 = 自动下一曲/停止，
    // 引擎随之松开旧文件），见本命令 doc 注释。快照取 `queue_snapshot()`
    // 的 `index`（= cursor，播放顺序下标）——ids 是按播放顺序给的，两处
    // 必须同坐标系；`state().index` 是队列原序下标，混用会找错歌。
    // 只有真装载过（Playing/Paused/Loading）引擎才持有文件句柄；Idle 下
    // cursor 指着队首但什么都没开，摘队列只会无端触发一次暂停态装载。
    let was_playing_id: Option<String> = {
        let actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let snap = actor.queue_snapshot();
        let loaded = matches!(
            actor.state().status,
            aiya_player::PlaybackStatus::Playing
                | aiya_player::PlaybackStatus::Paused
                | aiya_player::PlaybackStatus::Loading
        );
        if loaded {
            snap.ids.get(snap.index).cloned()
        } else {
            None
        }
    }
    .filter(|id| track_ids.contains(id));
    if let Some(id) = &was_playing_id {
        crate::commands::player::prune_queue_for_deleted(&state, &app, std::slice::from_ref(id));
    }

    // id -> path（只取仍存在的行；已不在库里的 id 幂等跳过，不算失败）
    let pairs: Vec<(String, PathBuf)> = state
        .db()
        .send(move |conn| {
            Ok(track_ids
                .iter()
                .filter_map(|id| {
                    conn.query_row(
                        "SELECT path FROM tracks WHERE id = ?1",
                        [id.as_str()],
                        |r| r.get::<_, String>(0),
                    )
                    .ok()
                    .map(|p| (id.clone(), PathBuf::from(p)))
                })
                .collect())
        })
        .map_err(dto::ApiError::from)?;

    // 逐文件进回收站（不用 `delete_all`：一批里一个失败不该拖累其余）。
    // COM 调用不该堵命令线程，spawn_blocking 与搬运执行同款。
    let (moved_ids, failures) = tauri::async_runtime::spawn_blocking(move || {
        let mut ok = Vec::new();
        let mut failed = Vec::new();
        for (id, path) in pairs {
            // 刚才是当前曲的那首：引擎停流→关句柄有毫秒级延迟，第一拍可能
            // 仍锁着，等一拍重试一次；仍失败才进明细。
            let mut retriable = was_playing_id.as_deref() == Some(id.as_str());
            let result = loop {
                match trash::delete(&path) {
                    Ok(()) => break Ok(()),
                    Err(_) if retriable => {
                        retriable = false;
                        std::thread::sleep(std::time::Duration::from_millis(400));
                    }
                    Err(e) => break Err(e),
                }
            };
            match result {
                Ok(()) => ok.push(id),
                Err(e) => failed.push(dto::files::FileDeleteFailure {
                    path: path.display().to_string(),
                    message: e.to_string(),
                }),
            }
        }
        (ok, failed)
    })
    .await
    .map_err(|e| dto::ApiError::internal(format!("delete task join failed: {e}")))?;

    // 删行（拍板：删除成功 = 同时移出曲库）。一个事务保证原子——文件已进
    // 回收站，行必须删干净；万一事务失败，行还在但文件已 missing，扫描后
    // 标灰，不会出现"文件没了库里还当它能播"的中间态。
    let moved_n = moved_ids.len() as i64;
    let removed = if moved_ids.is_empty() {
        0
    } else {
        let ids_for_db = moved_ids.clone();
        let removed: usize = state
            .db()
            .send(move |conn| {
                let tx = conn.transaction()?;
                let mut n = 0usize;
                for id in &ids_for_db {
                    n += tx.execute("DELETE FROM tracks WHERE id = ?1", [id.as_str()])?;
                }
                tx.commit()?;
                Ok(n)
            })
            .map_err(dto::ApiError::from)?;
        // 队列里还拿着这些 id 会外键违规，删完同步摘除（与 remove_tracks 同款）
        crate::commands::player::prune_queue_for_deleted(&state, &app, &moved_ids);
        removed as i64
    };

    Ok(dto::files::FileDeleteDone {
        deleted: moved_n,
        removed,
        failures,
    })
}
