//! player 域命令与播放编排机器（24 条命令 + 状态出口/持久化/队列装配）。

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager, State};

use aiya_data::repo::{self, TrackWindowQuery};

use super::Json;
use crate::dto;
use crate::setting::{setting_get, setting_set};
use crate::state::{AppState, ID_COLLECT_CAP, TRACK_REF_IN_CHUNK};
use crate::{drop, pump, smtc, tray};

/// 频谱 tap 订阅开关（C6：订阅制，关闭时引擎内零开销）。
/// UI 频谱面板打开/关闭时调用。
#[tauri::command]
pub(crate) fn spectrum_set(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<dto::SpectrumToggle, dto::ApiError> {
    engine_send(&state, aiya_audio::EngineCommand::SetSpectrum(enabled));
    Ok(dto::SpectrumToggle { enabled })
}

/// EQ 设置（协议 v6）。持久化独立键 `eq`，落库成功后即时下发。
///
/// 为什么不是 `app_set_settings` 的一部分：EQ 滑杆是高频连续调整（拖动中每
/// 300ms 一次），设置页是低频整体写。混在一起，两边都要做字段级 diff 才能不
/// 互相覆盖；分键之后各写各的，天然无冲突。
#[tauri::command]
pub(crate) fn player_set_eq(
    app_state: State<'_, AppState>,
    eq: Json,
) -> Result<dto::EqSettings, dto::ApiError> {
    let mut v: dto::EqSettings = serde_json::from_value(eq)
        .map_err(|e| dto::ApiError::invalid_arg(format!("invalid EQ settings: {e}")))?;
    if v.bands.len() != aiya_audio::EQ_BAND_HZ.len() {
        return Err(dto::ApiError::invalid_arg(format!(
            "EQ requires {} band gains, got {}",
            aiya_audio::EQ_BAND_HZ.len(),
            v.bands.len()
        )));
    }
    // 入口 clamp：持久化的是生效值，UI 回读不会见到"发了 20 实际 12"的漂移
    // （引擎入口还有一次同样的 clamp，两处一致，脏数据无处可藏）
    for b in &mut v.bands {
        *b = b.clamp(-aiya_audio::EQ_GAIN_LIMIT_DB, aiya_audio::EQ_GAIN_LIMIT_DB);
    }
    v.bass_db = v
        .bass_db
        .clamp(-aiya_audio::EQ_GAIN_LIMIT_DB, aiya_audio::EQ_GAIN_LIMIT_DB);
    v.treble_db = v
        .treble_db
        .clamp(-aiya_audio::EQ_GAIN_LIMIT_DB, aiya_audio::EQ_GAIN_LIMIT_DB);
    v.pregain = v.pregain.clamp(
        -aiya_audio::EQ_PREGAIN_LIMIT_DB,
        aiya_audio::EQ_PREGAIN_LIMIT_DB,
    );

    let value = serde_json::to_value(&v).map_err(|e| dto::ApiError::invalid_arg(e.to_string()))?;
    app_state
        .db()
        .send(move |conn| setting_set(conn, "eq", &value).map_err(aiya_data::DbError::Sql))
        .map_err(dto::ApiError::from)?;
    engine_send(
        &app_state,
        aiya_audio::EngineCommand::SetEq(aiya_audio::EqParams {
            bands: std::array::from_fn(|i| v.bands[i]),
            bass_db: v.bass_db,
            treble_db: v.treble_db,
            pregain: v.pregain,
            enabled: v.enabled,
        }),
    );
    Ok(v)
}

/// 当前 EQ 设置（面板打开时回读一次；低频，直接走 DB 不进缓存）。
/// 没保存过 = 默认（关 + 全 0 dB）。
#[tauri::command]
pub(crate) fn player_get_eq(
    app_state: State<'_, AppState>,
) -> Result<dto::EqSettings, dto::ApiError> {
    let saved = app_state
        .db()
        .send(|conn| Ok(setting_get(conn, "eq")))
        .map_err(dto::ApiError::from)?;
    Ok(saved
        .and_then(|v| serde_json::from_value::<dto::EqSettings>(v).ok())
        .unwrap_or_else(|| dto::EqSettings {
            enabled: false,
            bands: vec![0.0; aiya_audio::EQ_BAND_HZ.len()],
            bass_db: 0.0,
            treble_db: 0.0,
            pregain: 0.0,
        }))
}

/* player：PlayerActor + 引擎适配（P2 真实现） */

/// 把引擎/Actor 的状态推给 UI。所有状态变化都经此出口。
pub(crate) fn emit_player_state(app: &AppHandle, state: &aiya_player::PlayerState) {
    if let Ok(v) = serde_json::to_value(state) {
        let _ = app.emit("player:state", v);
    }
    smtc_notify(app, state);
    tray::sync_playback(app, state);
}

/// 快照 → SMTC 更新。换曲（track id 变化）才重发 metadata（含封面 DB 查询）；
/// 播放态/进度每次都推（SMTC 端自己合并）。
fn smtc_notify(app: &AppHandle, state: &aiya_player::PlayerState) {
    let Some(app_state) = app.try_state::<AppState>() else {
        return;
    };
    let Some(tx) = app_state
        .smtc_tx
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
    else {
        return;
    };
    let playing = state.status == aiya_player::PlaybackStatus::Playing;
    let _ = tx.send(smtc::SmtcUpdate::Progress {
        playing,
        position_ms: state.position_ms,
    });

    let track_id = state
        .current
        .as_ref()
        .map(|c| c.id.clone())
        .unwrap_or_default();
    let mut last = app_state
        .smtc_track_id
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if *last == track_id {
        return;
    }
    *last = track_id;
    drop(last);

    let Some(current) = &state.current else {
        // 队列清空 → SMTC 回 Stopped（推空 Track 由线程侧按 Stopped 处理不了，
        // 直接发 Progress(playing=false) 即可，metadata 保留最后一曲无妨）
        return;
    };
    // 封面：artwork_id → cache_key → originals 文件
    let cover_path = current.artwork_id.as_ref().and_then(|aid| {
        let cache_key: Option<String> = app_state
            .db()
            .send({
                let aid = aid.clone();
                move |conn| {
                    Ok(conn
                        .query_row(
                            "SELECT cache_key FROM artworks WHERE id = ?1",
                            [&aid],
                            |r| r.get(0),
                        )
                        .ok())
                }
            })
            .unwrap_or(None);
        cache_key.map(|k| app_state.artwork_dir.join("originals").join(k))
    });
    let _ = tx.send(smtc::SmtcUpdate::Track {
        title: current.title.clone(),
        artist: current.artist.clone(),
        album: current.album.clone(),
        duration_ms: state.duration_ms,
        cover_path,
    });
}

/* 队列持久化 */

/// 从 Actor 快照持久化状态行（节流落库 / 退出 flush 用）。
///
/// `remember_position` = 设置项；关闭时进度恒写 0，于是下次启动（即使
/// 读库读到旧值）也从 0 开始——比"读的时候再判断"更稳，库里的值与实际
/// 行为永远一致。
pub(crate) fn queue_persist_from_actor(
    actor: &aiya_player::PlayerActor,
    remember_position: bool,
) -> aiya_data::QueuePersist {
    let s = actor.state();
    aiya_data::QueuePersist {
        // PlayerState.index 现在是 Option（空队列=null）；DB 的 -1 哨兵
        // 只在 queue_state 存储层保留，这里做唯一一次换算。
        current_index: s.index.map_or(-1, |i| i as i64),
        position_ms: if remember_position {
            s.position_ms as i64
        } else {
            0
        },
        repeat_mode: match s.repeat {
            aiya_player::RepeatMode::All => "all",
            aiya_player::RepeatMode::One => "one",
            aiya_player::RepeatMode::Off => "off",
        }
        .into(),
        shuffle: s.shuffle,
        volume: s.volume,
        muted: s.muted,
        rate: s.rate,
    }
}

/// 全量落库所需的数据快照。player 锁内取，锁外写——拆成两半是因为
/// `save_queue_full` 走 DbHandle 单 worker 串行，锁内等它会把命令路径、
/// 事件泵、SMTC 全部拖住。
pub(crate) struct QueueFullPersist {
    p: aiya_data::QueuePersist,
    items: Vec<aiya_data::QueueItem>,
}

/* 多态队列：TrackRef ⇄ QueueItem */

/// 临时项（`file:` / `stream:`）落库时要留在 `payload` 里的字段。
///
/// 为什么要自己定一个结构而不是直接序列化 `TrackRef`：`TrackRef.path` 是
/// `skip_serializing`（不发给 UI 的安全约束），而队列恢复**恰恰需要**它；
/// 直接序列化会静默丢路径，重启后临时项就变成空路径。
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransientPayload {
    path: String,
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration_ms: Option<i64>,
}

/// `TrackRef` → 队列表行。库内曲目只存 id；临时项存 payload。
pub(crate) fn queue_item_from_ref(r: &aiya_player::TrackRef) -> aiya_data::QueueItem {
    if !r.is_transient() {
        return aiya_data::QueueItem::track(r.id.clone());
    }
    let payload = TransientPayload {
        path: r.path.clone(),
        title: r.title.clone(),
        artist: r.artist.clone(),
        duration_ms: r.duration_ms,
    };
    let kind = if r.is_stream() {
        aiya_data::QueueKind::Stream
    } else {
        aiya_data::QueueKind::File
    };
    aiya_data::QueueItem::transient(
        kind,
        serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into()),
    )
}

/// 队列表行 → `TrackRef`（临时行）；库内行返回 `None`（由 DB 查询补全）。
fn ref_from_transient(item: &aiya_data::QueueItem) -> Option<aiya_player::TrackRef> {
    let payload = item.payload.as_deref()?;
    let p: TransientPayload = serde_json::from_str(payload).ok()?;
    Some(match item.kind {
        aiya_data::QueueKind::Stream => aiya_player::TrackRef::transient_stream(&p.path, p.title),
        // 未知 kind（脏数据）也按本地文件恢复：至少路径是真的
        _ => {
            let mut r = aiya_player::TrackRef::transient_file(&p.path, p.title);
            r.artist = p.artist;
            r.duration_ms = p.duration_ms;
            r
        }
    })
}

/// 锁内：取全量落库数据（不做 IO）。
pub(crate) fn queue_full_persist_snapshot(
    state: &AppState,
    actor: &aiya_player::PlayerActor,
) -> QueueFullPersist {
    QueueFullPersist {
        p: queue_persist_from_actor(actor, state.setting_flag("rememberPosition", true)),
        // 从 refs 而不是 ids 构造：临时项的标题/路径只在 `TrackRef` 上，
        // 拿 ids 回查库对它们永远是空
        items: actor.queue_refs().iter().map(queue_item_from_ref).collect(),
    }
}

/// 锁外：全量落库（queue_items 重写 + 状态行）。切歌/清空后调用。
pub(crate) fn persist_queue_full_snapshot(state: &AppState, snap: QueueFullPersist) {
    let QueueFullPersist { p, items } = snap;
    let result: aiya_data::DbResult<()> = state
        .db()
        .send(move |conn| aiya_data::save_queue_full(conn, &p, &items));
    if let Err(e) = result {
        tracing::warn!(error = %e, "queue full persist failed");
    }
}

/// 只落状态行（position/音量等，5s 节流）。
pub(crate) fn persist_queue_state_handle(state: &AppState, actor: &aiya_player::PlayerActor) {
    let p = queue_persist_from_actor(actor, state.setting_flag("rememberPosition", true));
    let result: aiya_data::DbResult<()> = state
        .db()
        .send(move |conn| aiya_data::save_queue_state(conn, &p));
    if let Err(e) = result {
        tracing::warn!(error = %e, "queue state persist failed");
    }
}

/// 曲库删除后同步 Actor 队列：把指向已删曲目的条目从播放队列里摘掉。
///
/// queue_items 对 tracks 有外键（ON DELETE CASCADE 只级联库内行），Actor 内存
/// 队列若还持有已删 id，下一次 save_queue_full 原样重插就外键违规、整个事务
/// 回滚——之后每次切歌的队列/进度落库都静默失败，重启后队列/进度回到
/// 旧快照。摘除走既有 Remove 归约（与队列面板删行同一坐标系）：删到当前曲时
/// Actor 自会"跳下一首/回 Idle"，队列面板也同步看到曲目消失。
pub(crate) fn prune_queue_for_deleted(state: &AppState, app: &AppHandle, deleted: &[String]) {
    if deleted.is_empty() {
        return;
    }
    let gone: std::collections::HashSet<&str> = deleted.iter().map(String::as_str).collect();
    let mut actor = state
        .player
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // 快照与归约同临界区：并发改队（SMTC 切歌等）会让算出的下标错位删错歌。
    let indices: Vec<usize> = actor
        .queue_snapshot()
        .ids
        .iter()
        .enumerate()
        .filter(|(_, id)| gone.contains(id.as_str()))
        .map(|(i, _)| i)
        .collect();
    if indices.is_empty() {
        return;
    }
    actor.reduce(aiya_player::PlayerCommand::Queue(
        aiya_player::QueueOp::Remove { indices },
    ));
    // 下发换曲/停止并保存完整队列，使 CASCADE 后的库内行与内存队列一致。
    let _ = apply_engine_intents(state, &mut actor);
    let snap = queue_full_persist_snapshot(state, &actor);
    let snapshot = actor.state();
    drop(actor);
    persist_queue_full_snapshot(state, snap);
    emit_player_state(app, &snapshot);
}

/// 把 Actor 的"装载/停止"意图下发到引擎。
///
/// 三个调用点（命令路径 / 事件泵 / 启动恢复）共用一份实现：起点 `start_ms`
/// 必须随下发走，`let _ =` 丢掉它"记住播放进度"就不成立。下发逻辑本身在
/// `pump::apply_engine_intents`
/// （纯逻辑、可注入出口，有单元测试锁定指令顺序），这里只负责接上引擎通道。
pub(crate) fn apply_engine_intents(state: &AppState, actor: &mut aiya_player::PlayerActor) -> bool {
    pump::apply_engine_intents(&mut |cmd| engine_send(state, cmd), actor)
}

/// Actor 归约后统一收尾：取 pending load → 发引擎；同步音量；推状态。
/// 返回新快照（命令返回值用）。
pub(crate) fn drive_and_emit(
    state: &State<'_, AppState>,
    app: &AppHandle,
) -> aiya_player::PlayerState {
    let mut actor = state
        .player
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let acted = apply_engine_intents(state, &mut actor);
    // 队列结构变更与切歌/停止均触发全量保存；位置广播不触发。
    // 锁内取快照、锁外写库，避免数据库等待阻塞播放命令。
    let persist = acted.then(|| queue_full_persist_snapshot(state, &actor));
    let snapshot = actor.state();
    drop(actor);
    if let Some(snap) = persist {
        persist_queue_full_snapshot(state, snap);
    }
    emit_player_state(app, &snapshot);
    snapshot
}

/// 显示并聚焦主窗口（托盘左键 / 菜单共用）。
pub(crate) fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// 统一退出路径（托盘菜单 / SMTC Quit 共用）：先落队列状态（含最终
/// position）再退出——直接 exit(0) 会丢掉最后几秒进度，所有退出入口都走这里。
pub fn quit_app(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        let actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if actor.state().queue_length > 0 {
            persist_queue_state_handle(&state, &actor);
        }
    }
    app.exit(0);
}

/// 引擎命令统一入口（Engine 在 Mutex 里）。&State 自动 deref 成 &AppState。
pub(crate) fn engine_send(state: &AppState, cmd: aiya_audio::EngineCommand) {
    state
        .engine
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .send(cmd);
}

/// 从 DB 拿 TrackRef 列表（trackIds 保序）。
///
/// **两类 id 都能解**：
/// 1. 库内曲目 → 查 `tracks`（连音频规格一起带出，播放条的徽章靠它）；
/// 2. 临时项（`file:` / `stream:` 前缀）→ 查 `queue_items.payload`：标题/艺人
///    是拖入那一刻写进去的，`tracks` 表里根本没有它们。
///
/// 第 2 条是**队列面板点播**必须的：面板回传的是队列里的原 id，里面可能混着
/// 临时项。只查 `tracks` 会把它们静默丢掉 —— 于是"点第 3 行播的是第 1 行"，
/// 而且队列里只要有一首直播流，整个点播都会因为空列表直接报"没有可播放的曲目"。
///
/// 拿 `State<'_>` 的命令直接调这层；async 命令（spawn_blocking 里）调
/// [`track_refs_by_ids_db`]，避免把命令参数的生命期带进闭包。
fn track_refs_by_ids(state: &AppState, ids: &[String]) -> Vec<aiya_player::TrackRef> {
    track_refs_by_ids_db(&state.db().clone(), ids)
}

/// [`track_refs_by_ids`] 的 DB 层：持有 `DbHandle` 克隆即可跑（克隆是廉价句柄，
/// db.rs §161）。
fn track_refs_by_ids_db(db: &aiya_data::DbHandle, ids: &[String]) -> Vec<aiya_player::TrackRef> {
    let ids = ids.to_vec();
    db.send(move |conn| {
        // 临时项映射：**仅当请求里真有 file:/stream: 前缀 id** 才读队列——
        // 无条件 load_queue 整张表的话，纯库内点播（绝大多数
        // 调用）要为一张用不上的映射付全队列往返。读失败按"没有临时项"处理——
        // 库内曲目那条路不该被它带塌。
        let transient: std::collections::HashMap<String, aiya_player::TrackRef> =
            if ids.iter().any(|id| {
                id.starts_with(aiya_player::FILE_ID_PREFIX)
                    || id.starts_with(aiya_player::STREAM_ID_PREFIX)
            }) {
                aiya_data::queue::load_queue(conn)
                    .ok()
                    .flatten()
                    .map(|(_, items)| {
                        items
                            .iter()
                            .filter(|item| item.kind != aiya_data::QueueKind::Track)
                            .filter_map(|item| {
                                ref_from_transient(item).map(|r| (r.id.clone(), r))
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Default::default()
            };

        // 库内行分批 IN 一次查回：逐 id query_row 的话，"播放全部"5 万首就是
        // 5 万次点查占死 DB 单 worker。900/批远低于 SQLite 变量上限（32766），
        // 5 万首约 56 个往返。命中进映射后按**入参顺序**出——缺失跳过、重复 id
        // 重复出现，与逐条查询语义一致。
        let mut by_id: std::collections::HashMap<String, aiya_player::TrackRef> =
            std::collections::HashMap::new();
        let wanted: Vec<&String> = ids
            .iter()
            .filter(|id| !transient.contains_key(id.as_str()))
            .collect();
        for chunk in wanted.chunks(TRACK_REF_IN_CHUNK) {
            // 音频规格列一并带出：PlayerState.current 是播放条唯一数据源，
            // 徽章/规格/Hi-Res 判定都靠 current.audio（contracts Track.audio）
            let placeholders = (1..=chunk.len())
                .map(|i| format!("?{i}"))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT t.id, t.title, ar.name, al.title, t.duration_ms, t.artwork_id, t.gain_db, t.path,
                        t.codec, t.container, t.sample_rate, t.bits_per_sample, t.bitrate, t.channels,
                        t.artist_id, t.album_id
                 FROM tracks t
                 LEFT JOIN artists ar ON ar.id = t.artist_id
                 LEFT JOIN albums al ON al.id = t.album_id
                 WHERE t.id IN ({placeholders})"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
                let codec: Option<String> = r.get(8)?;
                let container: Option<String> = r.get(9)?;
                let audio = if codec.is_some() || container.is_some() {
                    let lossless =
                        aiya_player::TrackAudio::infer_lossless(codec.as_deref(), container.as_deref());
                    Some(aiya_player::TrackAudio {
                        codec,
                        container,
                        sample_rate: r.get(10)?,
                        bits_per_sample: r.get(11)?,
                        bitrate: r.get(12)?,
                        channels: r.get(13)?,
                        lossless,
                    })
                } else {
                    None
                };
                Ok(aiya_player::TrackRef {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    artist: r.get(2)?,
                    album: r.get(3)?,
                    artist_id: r.get(14)?,
                    album_id: r.get(15)?,
                    duration_ms: r.get(4)?,
                    artwork_id: r.get(5)?,
                    gain_db: r.get(6)?,
                    audio,
                    path: r.get(7)?,
                })
            })?;
            for row in rows {
                let t = row?;
                by_id.insert(t.id.clone(), t);
            }
        }
        let mut out = Vec::with_capacity(ids.len());
        for id in &ids {
            if let Some(hit) = transient.get(id) {
                out.push(hit.clone());
            } else if let Some(t) = by_id.get(id.as_str()) {
                out.push(t.clone());
            }
        }
        Ok(out)
    })
    .unwrap_or_default()
}

/// 队列恢复：多态条目 → `TrackRef` 列表。
///
/// 返回 `(tracks, current_id)`：
/// * `tracks` 按条目顺序，**跳过已在库里被淘汰的**（CASCADE 之后正常不会出现，
///   防御手改库）；
/// * `current_id` 是按 `current_index` 取到的那一项的 ref id（临时项的 id 是
///   前缀派生的，不能直接从条目上读）。
///
/// 为什么不能让宿主"拿 id 列表回查"：临时项不在 `tracks` 表里，回查永远空。
pub(crate) fn build_queue_refs(
    state: &State<'_, AppState>,
    items: &[aiya_data::QueueItem],
    current_index: i64,
) -> (Vec<aiya_player::TrackRef>, Option<String>) {
    let track_ids: Vec<String> = items.iter().filter_map(|i| i.track_id.clone()).collect();
    let mut by_id: std::collections::HashMap<String, aiya_player::TrackRef> =
        track_refs_by_ids(state, &track_ids)
            .into_iter()
            .map(|r| (r.id.clone(), r))
            .collect();
    let mut out: Vec<aiya_player::TrackRef> = Vec::with_capacity(items.len());
    let mut current_id = None;
    for (i, item) in items.iter().enumerate() {
        let r = match &item.track_id {
            Some(id) => by_id.remove(id),
            None => ref_from_transient(item),
        };
        let Some(r) = r else {
            continue; // 曲目已被删：与 CASCADE 的语义一致，静默跳过
        };
        if i as i64 == current_index {
            current_id = Some(r.id.clone());
        }
        out.push(r);
    }
    (out, current_id)
}

#[tauri::command]
pub(crate) fn player_state(
    state: State<'_, AppState>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    let actor = state
        .player
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(actor.state())
}

#[tauri::command]
pub(crate) fn player_queue(
    state: State<'_, AppState>,
) -> Result<aiya_player::QueueSnapshot, dto::ApiError> {
    let actor = state
        .player
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(actor.queue_snapshot())
}

#[tauri::command]
pub(crate) async fn player_play_tracks(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<String>,
    start_index: Option<usize>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    // async + spawn_blocking：点播要逐 id 回查 DB（队列面板整队重播时是
    // 几十上百次点查），等待发生在 tokio 池，主线程全程空闲。
    // track_refs_by_ids 的 DB 层拿 DbHandle 克隆即可跑（db.rs §161）。
    let db = state.db().clone();
    let tracks =
        tauri::async_runtime::spawn_blocking(move || track_refs_by_ids_db(&db, &track_ids))
            .await
            .map_err(dto::ApiError::internal)?;
    if tracks.is_empty() {
        return Err(dto::ApiError::not_found("no playable tracks"));
    }
    let start = start_index.unwrap_or(0);
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Queue(
            aiya_player::QueueOp::ReplaceAll { tracks, start },
        ));
    }
    Ok(drive_and_emit(&state, &app))
}

/// 按 TrackWindowQuery 语义播放查询结果（UI 的"播放全部/播放专辑"）。
#[tauri::command]
pub(crate) async fn player_play_query(
    app: AppHandle,
    state: State<'_, AppState>,
    query: Json,
    start_index: Option<usize>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    let q: aiya_data::TrackWindowQuery = serde_json::from_value(query)
        .map_err(|e| dto::ApiError::invalid_arg(format!("invalid query parameters: {e}")))?;
    // async + spawn_blocking："播放全部"要先后等两次 DB——收最多 5 万个
    // id，再逐 id 回查 TrackRef（5 万次点查），主线程被占住的时间以秒计。
    // 两次 DB 往返都在阻塞池里完成，主线程只在归约/落库那几步参与。
    // DbHandle 是克隆型句柄（db.rs §161）。
    let db = state.db().clone();
    let tracks = tauri::async_runtime::spawn_blocking(move || -> Result<_, dto::ApiError> {
        // 拉全量 id：必须走 collect_track_ids——list_tracks 的 limit 硬钳 500
        // （窗口化列表的正确行为），借它取全量就只会播到前 500 首。
        let (ids, truncated) = db
            .send(move |conn| {
                let c = aiya_data::repo::collect_track_ids(conn, &q, ID_COLLECT_CAP)?;
                Ok((c.ids, c.truncated))
            })
            .map_err(dto::ApiError::from)?;
        if truncated {
            tracing::warn!(cap = ID_COLLECT_CAP, "播放全部：曲目数超过上限，已截断");
        }
        if ids.is_empty() {
            return Err(dto::ApiError::not_found("query returned no results"));
        }
        Ok(track_refs_by_ids_db(&db, &ids))
    })
    .await
    .map_err(dto::ApiError::internal)??;
    let start = start_index.unwrap_or(0);
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Queue(
            aiya_player::QueueOp::ReplaceAll { tracks, start },
        ));
    }
    Ok(drive_and_emit(&state, &app))
}

/// 播放/暂停切换的内部实现（tauri command 与 SMTC 回调共用）。
///
/// 读状态、归约、定引擎命令在**同一临界区**内完成：读-发-写三段分离的话，
/// SMTC 媒体键与 UI 按钮同帧触发时都读到 Playing → 引擎收两条 Pause（幂等，
/// 停住），Actor 却被归约两次回到 Playing → UI 显示播放中、引擎暂停、进度
/// 冻结；泵对引擎状态回显不做对齐，分叉不自愈。归约在前、命令按归约后的
/// 语义定，并发第二次进入读到的已是新状态，天然收敛。
pub(crate) fn cmd_toggle(state: &AppState, app: &AppHandle) -> aiya_player::PlayerState {
    use aiya_player::PlaybackStatus as PS;
    let engine_cmd = {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let status_before = actor.state().status;
        let source_before = actor.state().source;
        actor.reduce(aiya_player::PlayerCommand::TogglePause);
        match (status_before, source_before) {
            // 直播流：暂停 = 断开、播放 = 重连，**都不走 Pause/Resume**。
            // 这两个意图由 Actor 转成 pending_stop / pending_load，和其余引擎
            // 意图同一出口下发——在这里直接发 Pause 会把流留在连着的状态
            // （暂停 30 秒回来听到的是 30 秒前），直接发 Resume 则没有流可放。
            (PS::Playing | PS::Paused, aiya_player::AudioSource::Stream) => None,
            (PS::Playing, _) => Some(aiya_audio::EngineCommand::Pause),
            (PS::Paused, _) => Some(aiya_audio::EngineCommand::Resume),
            // 装载窗口（autoplay 装载已在开流期出声）：意图已翻转入
            // pending_pause，必须同步给引擎——否则 Loaded 落 Paused 后引擎还在
            // 放，用户再按播放又被引擎 `Resume if paused` 守卫吞掉（"暂停键
            // 失灵一次"）。
            (PS::Loading, _) => Some(if actor.pending_pause() {
                aiya_audio::EngineCommand::Pause
            } else {
                aiya_audio::EngineCommand::Resume
            }),
            // Idle/Error：从当前位置重播（Actor 决定 load，走 pending_load 出口）
            (PS::Idle | PS::Error, _) => None,
        }
    };
    if let Some(cmd) = engine_cmd {
        engine_send(state, cmd);
    }
    drive_and_emit_inner(state, app)
}

#[tauri::command]
pub(crate) fn player_toggle(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    Ok(cmd_toggle(&state, &app))
}

/// Seek 的内部实现（tauri command 与 SMTC 回调共用）。
pub(crate) fn cmd_seek(
    state: &AppState,
    app: &AppHandle,
    position_ms: u64,
) -> aiya_player::PlayerState {
    engine_send(state, aiya_audio::EngineCommand::Seek(position_ms));
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Seek(position_ms));
    }
    drive_and_emit_inner(state, app)
}

/// `drive_and_emit` 的 AppState 版本（SMTC 回调拿不到 `State<'_>`，语义相同）。
///
/// 与前者唯一的差别是入参类型，所以逻辑必须**逐行一致**——两处一旦分叉，
/// 走媒体键触发的那次状态更新就会少落一次库。改这里时记得同步改上面。
fn drive_and_emit_inner(state: &AppState, app: &AppHandle) -> aiya_player::PlayerState {
    let mut actor = state
        .player
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let acted = apply_engine_intents(state, &mut actor);
    // 队列结构变更与切歌/停止均触发全量保存，快照在锁外写库。
    let persist = acted.then(|| queue_full_persist_snapshot(state, &actor));
    let snapshot = actor.state();
    drop(actor);
    if let Some(snap) = persist {
        persist_queue_full_snapshot(state, snap);
    }
    emit_player_state(app, &snapshot);
    snapshot
}

#[tauri::command]
pub(crate) fn player_next(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Next);
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_prev(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Prev);
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_seek(
    app: AppHandle,
    state: State<'_, AppState>,
    position_ms: u64,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    Ok(cmd_seek(&state, &app, position_ms))
}

#[tauri::command]
pub(crate) fn player_set_volume(
    app: AppHandle,
    state: State<'_, AppState>,
    volume: f64,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // 调音量不动静音开关：硬写 muted:false 的话，静音中拖音量条会**静默
        // 解除静音**（UI 上静音图标还亮着，声音却出来了）。当前 muted 必须在
        // 同一把锁里先读再用——分两次锁，中间夹进 toggle_mute 就会互相覆盖。
        let (_, muted) = actor.volume();
        actor.reduce(aiya_player::PlayerCommand::SetVolume { volume, muted });
        let v = actor.engine_volume();
        engine_send(&state, aiya_audio::EngineCommand::SetVolume(v));
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_toggle_mute(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (v, muted) = actor.volume();
        actor.reduce(aiya_player::PlayerCommand::SetVolume {
            volume: v,
            muted: !muted,
        });
        let v = actor.engine_volume();
        engine_send(&state, aiya_audio::EngineCommand::SetVolume(v));
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_set_rate(
    app: AppHandle,
    state: State<'_, AppState>,
    rate: f64,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    // 引擎侧线性插值变速（0.5–2.0，v1 变速变调；WSOLA 不变调后补）
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::SetRate(rate));
        engine_send(
            &state,
            aiya_audio::EngineCommand::SetRate(actor.state().rate as f32),
        );
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_set_repeat(
    app: AppHandle,
    state: State<'_, AppState>,
    repeat: String,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // `cycle` 是契约（contracts/ipc.ts）里的"轮转"语义：UI 只发 cycle，由后端按 顺序 → 列表 → 单曲 推进；cycle 落到
        // Off 分支且 Off 幂等的话，循环按钮永远停在"顺序播放"。
        let mode = match repeat.as_str() {
            "cycle" => match actor.state().repeat {
                aiya_player::RepeatMode::Off => aiya_player::RepeatMode::All,
                aiya_player::RepeatMode::All => aiya_player::RepeatMode::One,
                aiya_player::RepeatMode::One => aiya_player::RepeatMode::Off,
            },
            "all" => aiya_player::RepeatMode::All,
            "one" => aiya_player::RepeatMode::One,
            "off" => aiya_player::RepeatMode::Off,
            other => {
                return Err(dto::ApiError::invalid_arg(format!(
                    "unknown repeat value: {other}"
                )));
            }
        };
        actor.reduce(aiya_player::PlayerCommand::SetRepeat(mode));
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_set_shuffle(
    app: AppHandle,
    state: State<'_, AppState>,
    shuffle: bool,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let cur = actor.state().shuffle;
        if cur != shuffle {
            actor.reduce(aiya_player::PlayerCommand::ToggleShuffle);
        }
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_enqueue(
    app: AppHandle,
    state: State<'_, AppState>,
    track_ids: Vec<String>,
    options: Option<Json>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    let tracks = track_refs_by_ids(&state, &track_ids);
    if tracks.is_empty() {
        return Err(dto::ApiError::not_found("no playable tracks"));
    }
    // options: { mode: "next" | "end" }（contracts QueueInsertMode）
    let mode = options
        .as_ref()
        .and_then(|o| o.get("mode"))
        .and_then(|m| m.as_str())
        .unwrap_or("end");
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Queue(if mode == "next" {
            aiya_player::QueueOp::PlayNext { tracks }
        } else {
            aiya_player::QueueOp::Append { tracks }
        }));
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_insert_next(
    app: AppHandle,
    state: State<'_, AppState>,
    track_id: String,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    let tracks = track_refs_by_ids(&state, &[track_id]);
    if tracks.is_empty() {
        return Err(dto::ApiError::not_found("track not found"));
    }
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Queue(
            aiya_player::QueueOp::PlayNext { tracks },
        ));
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_remove_at(
    app: AppHandle,
    state: State<'_, AppState>,
    index: usize,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Queue(
            aiya_player::QueueOp::Remove {
                indices: vec![index],
            },
        ));
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_move(
    app: AppHandle,
    state: State<'_, AppState>,
    from: usize,
    to: usize,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Queue(
            aiya_player::QueueOp::Move { from, to },
        ));
    }
    Ok(drive_and_emit(&state, &app))
}

#[tauri::command]
pub(crate) fn player_clear(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    engine_send(&state, aiya_audio::EngineCommand::Stop);
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Queue(
            aiya_player::QueueOp::ReplaceAll {
                tracks: vec![],
                start: 0,
            },
        ));
    }
    Ok(drive_and_emit(&state, &app))
}

/* 拖放 / 直播 */

/// 拖入条目的可播形态（分类之后的中间态）。
enum DropCandidate {
    /// 本地音频文件（可能已在曲库里）
    Audio(String),
    /// HLS 清单（本地路径）
    Hls(String),
}

/// 把一批路径展开成"可播条目"：音频直接过、HLS 直接过、老式 m3u 展开后再过。
/// 目录与不支持的格式进 `skipped`（可读说明，UI 直接展示在吐司里）。
fn expand_dropped(paths: &[String], skipped: &mut Vec<String>) -> Vec<DropCandidate> {
    let mut out = Vec::new();
    for path in paths {
        let item = drop::classify(std::path::Path::new(path));
        match item.kind {
            drop::DroppedKind::Audio => out.push(DropCandidate::Audio(item.path)),
            drop::DroppedKind::HlsPlaylist => out.push(DropCandidate::Hls(item.path)),
            drop::DroppedKind::Playlist => {
                // 歌单展开一层（不再递归：歌单套歌单是病，且容易成环）
                match drop::expand_playlist(std::path::Path::new(&item.path)) {
                    Ok(entries) => {
                        for entry in entries {
                            let sub = drop::classify(std::path::Path::new(&entry));
                            match sub.kind {
                                drop::DroppedKind::Audio => {
                                    out.push(DropCandidate::Audio(sub.path))
                                }
                                drop::DroppedKind::HlsPlaylist => {
                                    out.push(DropCandidate::Hls(sub.path))
                                }
                                _ => skipped.push(format!("{} ({})", sub.label, sub.note)),
                            }
                        }
                    }
                    Err(e) => skipped.push(format!("{} ({e})", item.label)),
                }
            }
            drop::DroppedKind::Directory => skipped.push(format!(
                "{} (folders are not expanded, import them via Settings > Library)",
                item.label
            )),
            drop::DroppedKind::Unsupported => {
                skipped.push(format!("{}（{}）", item.label, item.note))
            }
        }
    }
    out
}

/// 路径分类（拖放与"打开文件…"共用；分类器唯一实现在 `drop` 模块）。
///
/// UI 用它决定 overlay 上显示什么、跳过项怎么提示——**判定不重复写一份**，
/// `is_http_url` 双实现口径分叉（大小写）就是既定反例。
#[tauri::command]
pub(crate) fn classify_paths(paths: Vec<String>) -> Vec<drop::DroppedItem> {
    paths
        .iter()
        .map(|p| drop::classify(std::path::Path::new(p)))
        .collect()
}

/// 拖入 / 选中一批文件 → **替换队列并播放第一项**。
///
/// "识别 → 进入播放列表"就是这句话：不追加、不进曲库、不触发扫描。
/// 已在曲库里的音频文件走库内行（封面/艺人/时长齐全），不在库里的按临时项
/// （`file:` 前缀）进队列——两种混在同一个队列里，next/prev/队列面板零分支。
#[tauri::command]
pub(crate) async fn player_open_paths(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<dto::OpenPathsReceipt, dto::ApiError> {
    // async + spawn_blocking：拖一把文件要依次做读 m3u 展开列表（磁盘 IO，
    // 网络盘/杀软下几十毫秒起步）与两次 DB 往返（路径解析 + TrackRef 回查），
    // 以上全部发生在阻塞池，主线程只在归约/落库那几步参与。
    // DbHandle 是克隆型句柄（db.rs §161）。
    let db = state.db().clone();
    let (tracks, opened, skipped) = tauri::async_runtime::spawn_blocking(
        move || -> Result<(Vec<aiya_player::TrackRef>, usize, Vec<String>), dto::ApiError> {
            let mut skipped: Vec<String> = Vec::new();
            let candidates = expand_dropped(&paths, &mut skipped);
            if candidates.is_empty() {
                // 全部跳过时说清为什么（比"没有可播放的文件"有用）
                return Err(dto::ApiError::invalid_arg(if skipped.is_empty() {
                    "no playable files".to_string()
                } else {
                    format!("no playable files: {}", skipped.join("; "))
                }));
            }

            // 库内解析一次问完（逐条查库是 N 次往返，曲子多的歌单会明显卡）
            let audio_paths: Vec<String> = candidates
                .iter()
                .filter_map(|c| match c {
                    DropCandidate::Audio(p) => Some(p.clone()),
                    DropCandidate::Hls(_) => None,
                })
                .collect();
            let resolved: Vec<Option<String>> = if audio_paths.is_empty() {
                Vec::new()
            } else {
                db.send(move |conn| aiya_data::repo::resolve_paths_aligned(conn, &audio_paths))
                    .map_err(dto::ApiError::from)?
            };
            let library_ids: Vec<String> = resolved.iter().flatten().cloned().collect();
            let library = if library_ids.is_empty() {
                Vec::new()
            } else {
                track_refs_by_ids_db(&db, &library_ids)
            };

            let mut tracks: Vec<aiya_player::TrackRef> = Vec::with_capacity(candidates.len());
            let mut audio_i = 0usize;
            for candidate in candidates {
                match candidate {
                    DropCandidate::Audio(path) => {
                        let hit = resolved.get(audio_i).and_then(|o| o.as_ref()).cloned();
                        audio_i += 1;
                        match hit {
                            Some(id) => {
                                if let Some(r) = library.iter().find(|r| r.id == id) {
                                    tracks.push(r.clone());
                                }
                            }
                            None => {
                                let title = std::path::Path::new(&path)
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| path.clone());
                                tracks.push(aiya_player::TrackRef::transient_file(&path, title));
                            }
                        }
                    }
                    DropCandidate::Hls(path) => {
                        let title = std::path::Path::new(&path)
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.clone());
                        tracks.push(aiya_player::TrackRef::transient_stream(&path, title));
                    }
                }
            }
            if tracks.is_empty() {
                return Err(dto::ApiError::not_found("queue is empty"));
            }
            let opened = tracks.len();
            Ok((tracks, opened, skipped))
        },
    )
    .await
    .map_err(dto::ApiError::internal)??;
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Queue(
            aiya_player::QueueOp::ReplaceAll { tracks, start: 0 },
        ));
    }
    drive_and_emit(&state, &app);
    Ok(dto::OpenPathsReceipt { opened, skipped })
}

/// 打开一个 HLS 地址（直播页地址框）。标题缺省取 URL 末段，再不行取主机名。
#[tauri::command]
pub(crate) fn live_open(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    title: Option<String>,
) -> Result<aiya_player::PlayerState, dto::ApiError> {
    let url = url.trim().to_string();
    if !aiya_player::is_stream_path(&url) {
        return Err(dto::ApiError::invalid_arg(
            "only http(s) URLs are supported (use Open File for local files)",
        ));
    }
    let title = title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| default_stream_title(&url));
    let track = aiya_player::TrackRef::transient_stream(&url, title);
    {
        let mut actor = state
            .player
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        actor.reduce(aiya_player::PlayerCommand::Queue(
            aiya_player::QueueOp::ReplaceAll {
                tracks: vec![track],
                start: 0,
            },
        ));
    }
    Ok(drive_and_emit(&state, &app))
}

/// 地址框留空时的标题：URL 末段文件名 → 主机名 → 原样。
fn default_stream_title(url: &str) -> String {
    let stripped = url.split(['?', '#']).next().unwrap_or(url);
    let tail = stripped
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    if !tail.is_empty() && tail.contains('.') && !tail.starts_with("http") {
        // 末段像文件名（`index.m3u8`）：去掉扩展名更像"台名"
        let stem = tail.split('.').next().unwrap_or(tail);
        if !stem.is_empty() {
            return stem.to_string();
        }
    }
    stripped
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .filter(|h| !h.is_empty())
        .unwrap_or(url)
        .to_string()
}

/// 选一个本地播放列表文件（直播页「打开文件…」）。
///
/// 与 `pick_folder` 同样的线程约束：`blocking_pick_file` 在主线程有死锁风险，
/// 卸到工作线程。取消返回 `None`（取消是正常操作，不是错误）。
#[tauri::command]
pub(crate) async fn live_pick_playlist(app: AppHandle) -> Result<Option<String>, dto::ApiError> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("Playlists", &["m3u8", "m3u"])
            .blocking_pick_file()
            .and_then(|p| p.as_path().map(|pp| pp.to_path_buf()))
    })
    .await
    .unwrap_or(None);
    Ok(picked.map(|p| p.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pump::position_emit_due;

    /// P0-1 回归：节流基准必须是泵私有变量，不能被任何"刚刚被归约"的
    /// 时间戳影响。这里锁住三条性质。
    #[test]
    fn position_throttle_is_based_on_last_emit_only() {
        // 首个事件（last=0）必须立刻放行，否则 UI 要空等 500ms
        assert!(position_emit_due(1_000, 0));
        // 同一毫秒内再来一次（last 已置为当前时刻）：压掉（节流生效）
        assert!(!position_emit_due(1_000, 1_000));
        // 距上次广播不足 500ms 全部压掉
        assert!(!position_emit_due(1_400, 1_000));
        // 满 500ms 放行
        assert!(position_emit_due(1_500, 1_000));
        // 时钟回拨（now < last）不 panic、也不放开节流：saturating 兜住溢出，
        // 结果维持"不广播"，等时间追上再说。
        assert!(!position_emit_due(0, u64::MAX));
    }
}
