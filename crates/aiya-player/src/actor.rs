//! PlayerActor：播放状态机唯一真相。
//!
//! 纯逻辑（不碰线程/引擎）：命令进 → 状态变 + 零或一跳出 → 音频出口指令出。
//! 引擎适配层（src-tauri）负责把跳出的指令翻译成 aiya-audio 的 EngineCommand，
//! 并把 EngineEvent 反喂成 PlayerCommand。
//!
//! 顺序模型（对齐 contracts）：`queue` 是原序，`order` 是播放顺序
//! （shuffle 开启时打乱）。`cursor` 在 order 里走，`index` 是 order[cursor]。

use std::sync::atomic::{AtomicU64, Ordering};

use crate::state::{
    AudioError, AudioErrorCode, AudioSource, PlayHistory, PlaybackStatus, PlayerCommand,
    PlayerState, QueueOp, QueueSnapshot, RepeatMode, TrackRef,
};

pub struct PlayerActor {
    queue: Vec<TrackRef>,
    order: Vec<usize>,
    cursor: usize,
    repeat: RepeatMode,
    shuffle: bool,
    status: PlaybackStatus,
    position_ms: u64,
    duration_ms: Option<u64>,
    volume: f64,
    muted: bool,
    rate: f64,
    error: Option<AudioError>,
    queue_version: u64,
    queue_changed: bool,
    token: u64,
    /// 最近一次需要发出的引擎指令（Actor 不直接驱动线程）
    pending_load: Option<(u64, String, u64, bool)>, // (token, path, startMs, autoplay)
    /// 需要下发 EngineCommand::Stop（队尾停住/删掉当前曲且队列空）。
    /// 没有它，这两种迁移对引擎完全静默：UI 显示已停、
    /// 声音继续放到本曲结束。
    pending_stop: bool,
    /// Loading 期间用户按过暂停（不暂存该命令会被静默吞掉）：Loaded 到达且
    /// token 匹配时直接落 Paused 而不是 Playing。
    pending_pause: bool,
    /// 本次 Stop 是"直播暂停 = 断开"引起的，**不是曲终**。
    ///
    /// 引擎对 Stop 的回报是 `Eof`（它没法区分"停"和"放完了"），而 `Ended`
    /// 的默认语义是"推进队列"。不认领的话，直播暂停会跟着跳到下一首。
    disconnecting: bool,
    /// 随机模式的播放历史栈（Prev 的"上一首"来源）。存 queue 下标。
    history: PlayHistory,
    /// Actor 自己维护的单调位置估计（无引擎回报时给 UI）
    last_reported_ms: u64,
    /// 当前曲目音源类别。instruct_load 时按路径前缀判定：
    /// http(s) = Stream（FM 推流），否则 File。
    source: AudioSource,
    /// ReplayGain 归一化开关（设置项 normalizeVolume）。放在 Actor 里而不是
    /// 宿主里：音量是 Actor 的状态，gain_db 也在 Actor 手里（current），
    /// 分两处算会重复且容易不同步（旧 UI 的 setNormalization 已废弃为 no-op）。
    normalize: bool,
    /// 连续装载失败计数（失败自动跳过的防死循环闸）。Failed 里递增，
    /// Loaded（token 匹配）清零——正常切歌不积累，只有"整个队列都是坏
    /// 文件"才会让它涨过队列长度。超过即停机报错，不再无限空转。
    consecutive_failures: u32,
}

impl Default for PlayerActor {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerActor {
    pub fn new() -> Self {
        Self {
            queue: Vec::new(),
            order: Vec::new(),
            cursor: 0,
            repeat: RepeatMode::Off,
            shuffle: false,
            status: PlaybackStatus::Idle,
            position_ms: 0,
            duration_ms: None,
            volume: 0.85,
            muted: false,
            rate: 1.0,
            error: None,
            queue_version: 0,
            queue_changed: false,
            token: 0,
            pending_load: None,
            pending_stop: false,
            pending_pause: false,
            disconnecting: false,
            history: PlayHistory::default(),
            last_reported_ms: 0,
            source: AudioSource::File,
            normalize: false,
            consecutive_failures: 0,
        }
    }

    /* 对外查询 */

    pub fn state(&self) -> PlayerState {
        // 空队列 → index/cursor 都是 None（不用 -1 哨兵，见 PlayerState 注释）。队列非空时 order 与 queue 同步重建，order[cursor]
        // 必然存在；仍用 get() 防御而不是 unwrap，让"不可能"只降级成 null 而不是 panic。
        let has_queue = !self.queue.is_empty();
        let index = if has_queue {
            self.order.get(self.cursor).copied()
        } else {
            None
        };
        let cursor = if has_queue { Some(self.cursor) } else { None };
        PlayerState {
            queue_length: self.queue.len(),
            queue_version: self.queue_version,
            index,
            cursor,
            repeat: self.repeat,
            shuffle: self.shuffle,
            status: self.status,
            source: self.source,
            // 不再 max(last_reported_ms)：那是"上一曲末尾"的残留值，
            // 切曲瞬间会把旧进度挂到新曲上（时长对不上，进度条跳回）。
            position_ms: self.position_ms,
            duration_ms: self.duration_ms,
            volume: self.volume,
            muted: self.muted,
            rate: self.rate,
            error: self.error.clone(),
            current: self.current_track().cloned(),
            token: self.token,
            updated_at_ms: now_ms(),
        }
    }

    pub fn queue_snapshot(&self) -> QueueSnapshot {
        QueueSnapshot {
            ids: self
                .order
                .iter()
                .map(|&i| self.queue[i].id.clone())
                .collect(),
            index: self.cursor,
            cursor: self.cursor,
            // 只挑临时项：库内行由 UI 走 library_tracks 批量补元数据
            transient: self
                .queue
                .iter()
                .filter(|t| t.is_transient())
                .cloned()
                .collect(),
            version: self.queue_version,
            took_ms: 0,
        }
    }

    /// 装载窗口的暂停意图（true = 装载完成后应处于暂停）。
    ///
    /// 命令路径在归约**之后**读它决定引擎侧 Pause/Resume：引擎在 autoplay
    /// 装载的开流期就开始出声，意图只落 Actor 不下发引擎，就会"UI 已暂停、
    /// 声音继续放"，随后的 Resume 又被引擎 `Resume if paused` 守卫吞掉。
    pub fn pending_pause(&self) -> bool {
        self.pending_pause
    }

    pub fn take_pending_load(&mut self) -> Option<(u64, String, u64, bool)> {
        self.pending_load.take()
    }

    /// 取走"需要停引擎"的标记（队尾停住 / 队列清空）。
    pub fn take_pending_stop(&mut self) -> bool {
        std::mem::take(&mut self.pending_stop)
    }

    /// 取走队列结构变更标记，供宿主触发全量持久化。
    pub fn take_queue_changed(&mut self) -> bool {
        std::mem::take(&mut self.queue_changed)
    }

    pub fn volume(&self) -> (f64, bool) {
        (self.volume, self.muted)
    }

    /// 归一化开关（宿主从设置里同步；换曲不用重设，gain_db 从 current 现取）
    pub fn set_normalize(&mut self, on: bool) {
        self.normalize = on;
    }

    /// ReplayGain 线性增益倍数。关闭 / 曲目无 `gain_db` 时为 1.0。
    ///
    /// 限幅 ±12 dB：`gain_db` 来自标签，坏标签能写出 −40 dB
    /// 这种值，直接乘会把声音"搞没"。上限 +12 dB 实际还会被引擎的音量
    /// 上限（1.0）夹住——我们不承诺"响度拉平"，只承诺"按标签补偿"。
    pub fn norm_factor(&self) -> f32 {
        if !self.normalize {
            return 1.0;
        }
        let db = self
            .current_track()
            .and_then(|t| t.gain_db)
            .unwrap_or(0.0)
            .clamp(-12.0, 12.0);
        10f32.powf((db / 20.0) as f32)
    }

    /// 实际送给引擎的音量：静音为 0，否则用户音量 × 归一化倍数，夹到 [0,1]。
    /// **唯一**计算点——宿主三处下发（装载/拖动/静音）都走这里，避免各算一遍。
    pub fn engine_volume(&self) -> f32 {
        if self.muted {
            return 0.0;
        }
        (self.volume as f32 * self.norm_factor()).clamp(0.0, 1.0)
    }

    /// 启动恢复：按持久化状态重建 Actor 并装载到引擎（装载但暂停）。
    ///
    /// - 恢复成 `Paused`：不自动播放，用户点播放继续
    /// - shuffle 开启时重新洗牌（排列不落库，对齐持久化决策），当前曲保持在 cursor 位
    /// - `current_track_id` 按曲目 ID 定位（不传下标：DB 队列里被删曲目会让下标错位）
    /// - 恢复前调用方负责用 DB 队列重建 tracks（缺失曲目已静默剔除）
    // 这些参数是一次「会话恢复」的完整快照（DB 里的队列/模式/音量/位置），
    // 打包成结构体只是同一批字段换个位置，且本仓只有一个调用点。
    #[allow(clippy::too_many_arguments)]
    pub fn hydrate(
        &mut self,
        tracks: Vec<TrackRef>,
        repeat: RepeatMode,
        shuffle: bool,
        volume: f64,
        muted: bool,
        rate: f64,
        position_ms: u64,
        current_track_id: Option<&str>,
    ) {
        self.queue = tracks;
        self.repeat = repeat;
        self.shuffle = shuffle;
        self.volume = volume.clamp(0.0, 1.0);
        self.muted = muted;
        self.rate = rate.clamp(0.5, 2.0);
        self.position_ms = position_ms;
        self.last_reported_ms = position_ms;
        // 排列不落库 → 历史也不恢复（历史跟着"这一次的随机排列"走）
        self.history.clear();
        let target = current_track_id
            .and_then(|id| self.queue.iter().position(|t| t.id == id))
            .unwrap_or(0);
        // keep 策略与 ToggleShuffle 一致（同一实现）：洗牌时当前曲钉到 order
        // 位 0，不打断当前歌
        self.rebuild_order(Some(target));
        self.bump_queue_version();
        if self.queue.is_empty() {
            self.go_idle();
        } else {
            // 装载到引擎但暂停（autoplay=false → status=Paused）
            self.instruct_load(false, position_ms);
        }
    }

    /// 队列原序 ids（持久化用，非播放顺序 —— 随机排列不落库）。
    pub fn queue_ids(&self) -> Vec<String> {
        self.queue.iter().map(|t| t.id.clone()).collect()
    }

    /// 队列原序的完整 `TrackRef`（宿主落库 / 恢复时用）。
    ///
    /// 为什么不是"让宿主拿 ids 回查库"：`file:` / `stream:` 这些临时项**不在
    /// 库里**，回查只会查空。多态队列的落库必须带着 ref 本身。
    pub fn queue_refs(&self) -> Vec<TrackRef> {
        self.queue.clone()
    }

    /* 内部工具 */

    fn current_track(&self) -> Option<&TrackRef> {
        self.order.get(self.cursor).and_then(|&i| self.queue.get(i))
    }

    fn bump_queue_version(&mut self) {
        self.queue_version += 1;
        self.queue_changed = true;
    }

    fn wants_playback(&self) -> bool {
        self.status == PlaybackStatus::Playing
            || (self.status == PlaybackStatus::Loading && !self.pending_pause)
    }

    /// 非随机模式下，显式编辑后的播放顺序也是持久化原序。
    fn commit_order(&mut self) {
        if !self.shuffle {
            self.queue = self.order.iter().map(|&i| self.queue[i].clone()).collect();
            self.order = (0..self.queue.len()).collect();
        }
    }

    fn next_token(&mut self) -> u64 {
        self.token += 1;
        self.token
    }

    /// cursor 沿 order 前进一步（repeat=all 环绕）。返回是否成功。
    ///
    /// 随机模式下把**离开的曲目**压进历史栈——Next / 自动连播 / repeat-all
    /// 回绕都走这里，Prev 靠它才有"上一首"可回。前进失败（队尾且 repeat=off）
    /// 不算"到过下一曲"，不入栈。
    fn advance(&mut self) -> bool {
        let len = self.order.len();
        if len == 0 {
            return false;
        }
        let leaving = if self.shuffle {
            self.order.get(self.cursor).copied()
        } else {
            None
        };
        let moved = if self.cursor + 1 < len {
            self.cursor += 1;
            true
        } else {
            match self.repeat {
                RepeatMode::All => {
                    self.cursor = 0;
                    true
                }
                _ => false,
            }
        };
        if moved {
            if let Some(qi) = leaving {
                self.history.push(qi);
            }
        }
        moved
    }

    /// cursor 后退一步（repeat=all 环绕）。
    fn rewind(&mut self) -> bool {
        let len = self.order.len();
        if len == 0 {
            return false;
        }
        if self.cursor > 0 {
            self.cursor -= 1;
            true
        } else {
            match self.repeat {
                RepeatMode::All => {
                    self.cursor = len - 1;
                    true
                }
                _ => false,
            }
        }
    }

    /// 指挥装载当前曲目。autoplay 决定装载后是否起播。
    fn instruct_load(&mut self, autoplay: bool, start_ms: u64) {
        let track = self.current_track().cloned();
        if let Some(track) = track {
            let token = self.next_token();
            self.pending_load = Some((token, track.path.clone(), start_ms, autoplay));
            // 流项身份优先；http(s) 路径兼容未带流前缀的队列项。
            self.source = if track.is_stream() || crate::state::is_stream_path(&track.path) {
                AudioSource::Stream
            } else {
                AudioSource::File
            };
            self.status = if autoplay {
                PlaybackStatus::Loading
            } else {
                PlaybackStatus::Paused
            };
            self.position_ms = start_ms;
            self.last_reported_ms = start_ms; // 换曲必须重置，否则快照带上上一曲的残留进度
            self.pending_stop = false; // 新的装载取代旧的停止意图
            self.pending_pause = false; // 新的装载取代旧的暂停意图
            self.disconnecting = false; // 新的装载也取代"这次停是断开"的旧语境
            self.duration_ms = track.duration_ms.map(|d| d.max(0) as u64);
            self.error = None;
        } else {
            self.go_idle();
        }
    }

    /// 回到"没有当前曲目"：状态 Idle，**音源类别也复位**。
    ///
    /// 不复位就会留下一个假象：停掉一路 FM 之后队列空了，界面还按
    /// `source = stream` 渲染（进度条只读、时长位写"直播中"），
    /// 和一个已经不存在的主播绑在一起。
    fn go_idle(&mut self) {
        self.status = PlaybackStatus::Idle;
        self.source = AudioSource::File;
        self.pending_pause = false;
        self.disconnecting = false;
    }

    /* 命令归约 */

    pub fn reduce(&mut self, cmd: PlayerCommand) {
        match cmd {
            PlayerCommand::TogglePause => match self.status {
                PlaybackStatus::Playing => {
                    self.status = PlaybackStatus::Paused;
                    // 直播语义：**暂停 = 断开**。
                    // 直播没有"位置"，留着连接只会攒一段延迟——回来听到的是
                    // 30 秒前而不是现在，还得自己追。所以这里真的停引擎（丢掉
                    // HlsStream 连预取线程一起退出），用户按播放时重连。
                    if self.source == AudioSource::Stream {
                        self.pending_stop = true;
                        // 这次 Stop 不是"曲终"，随之而来的 Eof 要认领掉
                        self.disconnecting = true;
                        self.position_ms = 0; // 已收听时长从新连接重新算
                        self.last_reported_ms = 0;
                    }
                }
                PlaybackStatus::Paused => {
                    if self.source == AudioSource::Stream {
                        // 直播语义：播放 = 重连（重新拉 playlist、跳到最新段）
                        self.instruct_load(true, 0);
                    } else {
                        self.status = PlaybackStatus::Playing;
                    }
                }
                PlaybackStatus::Idle | PlaybackStatus::Error => {
                    if !self.queue.is_empty() {
                        self.instruct_load(true, 0);
                    }
                }
                // Loading 中按暂停/恢复不再静默吞掉：意图**翻转**入 pending_pause，
                // Loaded 到达时按它落终态。翻转而不是置 true：装载窗口里按了又按
                // （暂停→恢复）要回到"装载完接着放"，置 true 会把恢复意图卡死。
                // 引擎此刻可能已在出声（autoplay 装载的开流期），意图必须同时
                // 到达引擎——命令路径归约后读 pending_pause 翻译成 Pause/Resume，
                // 只记不发就会出现"UI 已暂停、声音继续放"。
                PlaybackStatus::Loading => {
                    self.pending_pause = !self.pending_pause;
                }
            },

            PlayerCommand::Next => {
                // 切歌继承播放意图，包括装载期间的暂停选择。
                let autoplay = self.wants_playback();
                if self.advance() {
                    self.instruct_load(autoplay, 0);
                } else {
                    // 队列尽头：停住 —— 必须下发 Stop，否则引擎继续把这首放完
                    self.go_idle();
                    self.position_ms = 0;
                    self.last_reported_ms = 0;
                    self.pending_stop = true;
                }
            }

            PlayerCommand::Prev => {
                let autoplay = self.wants_playback();
                // 播放超过 3 秒 → 回到本曲开头（通用播放器惯例）
                if self.position_ms > 3_000 && self.current_track().is_some() {
                    self.instruct_load(autoplay, 0);
                } else if self.shuffle {
                    // 随机模式：历史栈优先——随机排列下"order 里的上一首"不是用户来的那条路。跳过已失效的队列下标；栈空才回退沿
                    // order 后退的老行为（非随机模式完全不走这条分支）。
                    match self.history.pop(self.queue.len()) {
                        Some(qi) => {
                            self.cursor = self
                                .order
                                .iter()
                                .position(|&i| i == qi)
                                .unwrap_or(self.cursor);
                            self.instruct_load(autoplay, 0);
                        }
                        None => {
                            // 到队首且 repeat=off 时 rewind 失败，仍按"重播本曲"处理
                            let _ = self.rewind();
                            self.instruct_load(autoplay, 0);
                        }
                    }
                } else {
                    // 到队首且 repeat=off 时 rewind 失败，仍按"重播本曲"处理
                    let _ = self.rewind();
                    self.instruct_load(autoplay, 0);
                }
            }

            PlayerCommand::Seek(ms) => {
                self.position_ms = ms;
                self.last_reported_ms = ms;
                // Seek 只作用于当前装载；引擎适配层直接收到独立 Seek 指令
            }

            PlayerCommand::SetVolume { volume, muted } => {
                self.volume = volume.clamp(0.0, 1.0);
                self.muted = muted;
            }

            PlayerCommand::SetRepeat(mode) => self.repeat = mode,

            PlayerCommand::SetRate(rate) => {
                // 0.5–2.0，0.1 网格外 clamp；引擎侧变速 P2 后期接 DSP
                self.rate = rate.clamp(0.5, 2.0);
            }

            PlayerCommand::ToggleShuffle => {
                self.shuffle = !self.shuffle;
                let current_queue_index = self.order.get(self.cursor).copied();
                self.rebuild_order(current_queue_index);
                // 关掉洗牌：历史跟着旧排列一起作废（排列不落库，历史不跨排列存活）
                if !self.shuffle {
                    self.history.clear();
                }
                self.bump_queue_version();
            }

            PlayerCommand::Queue(op) => match op {
                QueueOp::ReplaceAll { tracks, start } => {
                    // 整队替换：旧队列下标全部作废，历史一并清空
                    self.history.clear();
                    self.queue = tracks;
                    let n = self.queue.len();
                    if n == 0 {
                        self.go_idle();
                        // 只清 queue 的话 order 里还留着旧下标，宿主随后调 queue_snapshot() 时 self.queue[i] 对空 vec 取下标直接
                        // panic——且命令跑在 WebView2 回调里（cannot unwind），panic = 整个应用 abort。
                        self.order.clear();
                        self.cursor = 0;
                        self.position_ms = 0;
                        self.last_reported_ms = 0;
                        self.pending_stop = true;
                        self.bump_queue_version();
                        return;
                    }
                    let start = start.min(n - 1);
                    self.rebuild_order(None);
                    // start 是"队列原序"下标，必须换算成 order 里的位置 ——
                    // 洗牌后 cursor 直接用 start 会播到另一首
                    self.cursor = self.order.iter().position(|&i| i == start).unwrap_or(0);
                    self.bump_queue_version();
                    self.instruct_load(true, 0);
                }
                QueueOp::Append { tracks } => {
                    if tracks.is_empty() {
                        return;
                    }
                    let first_new = self.queue.len();
                    self.queue.extend(tracks);
                    // 洗牌开启时不再整队重洗（删一首不打乱全部，加一首也不该）：
                    // 新曲插进"未播尾部"的随机位置，当前曲与已播前缀不动
                    if self.shuffle {
                        self.append_shuffled(first_new);
                    } else {
                        self.order.extend(first_new..self.queue.len());
                    }
                    self.bump_queue_version();
                    // 空队列追加后自动开始播放
                    if self.status == PlaybackStatus::Idle && !self.order.is_empty() {
                        self.cursor = self.order.iter().position(|&i| i == first_new).unwrap_or(0);
                        self.instruct_load(true, 0);
                    }
                }
                QueueOp::PlayNext { tracks } => {
                    if tracks.is_empty() {
                        return;
                    }
                    let insert_at = self.cursor + 1;
                    let first_new = self.order.len().min(insert_at);
                    for (k, t) in tracks.into_iter().enumerate() {
                        let queue_idx = self.queue.len();
                        self.queue.push(t);
                        self.order.insert(first_new + k, queue_idx);
                    }
                    self.commit_order();
                    self.bump_queue_version();
                    // 与 Append 同一条空队列自动起播分支（写法照抄，语义对齐）：
                    // PlayNext 的"下一首"只是插入位置依赖当前曲，没有当前曲时
                    // 插入的这首就是播放起点——Idle 下不自动起播的话，用户点了
                    // "下一首播放"却毫无反应，曲目静躺在队列里，和空队列 Append
                    // 的行为也不一致。
                    if self.status == PlaybackStatus::Idle && !self.order.is_empty() {
                        self.cursor = first_new;
                        self.instruct_load(true, 0);
                    }
                }
                QueueOp::Remove { indices } => {
                    let was_playing = self.wants_playback();
                    // indices 是**播放顺序里的位置**（UI 拿到的是 queue_snapshot().ids 的下标）。当成 queue 下标用的话：洗牌时删错歌，且
                    // rebuild_order(None) 会把整队重洗 —— 删一首就打乱全部顺序。
                    let mut positions: Vec<usize> = indices
                        .into_iter()
                        .filter(|&p| p < self.order.len())
                        .collect();
                    positions.sort_unstable();
                    positions.dedup();
                    if positions.is_empty() {
                        return;
                    }
                    let cur_pos = self.cursor;
                    let cur_queue_idx = self.order.get(cur_pos).copied();
                    let removed_before_cursor = positions.iter().filter(|&&p| p < cur_pos).count();
                    let current_removed = cur_queue_idx
                        .map(|c| positions.iter().any(|&p| self.order[p] == c))
                        .unwrap_or(false);

                    // 位置 → queue 下标
                    let mut queue_idx: Vec<usize> =
                        positions.iter().map(|&p| self.order[p]).collect();
                    queue_idx.sort_unstable();
                    queue_idx.dedup();
                    self.history.remove_indices(&queue_idx);
                    for &qi in queue_idx.iter().rev() {
                        if qi < self.queue.len() {
                            self.queue.remove(qi);
                        }
                    }
                    // 重建 order：过滤被删位置、剩余下标按删除数量平移，
                    // 保持相对顺序（不重洗）
                    let mut new_order = Vec::with_capacity(self.order.len() - positions.len());
                    for (pos, &qi) in self.order.iter().enumerate() {
                        if positions.binary_search(&pos).is_ok() {
                            continue;
                        }
                        let shift = queue_idx.iter().filter(|&&d| d < qi).count();
                        new_order.push(qi - shift);
                    }
                    self.order = new_order;
                    self.bump_queue_version();

                    if current_removed {
                        // cursor 原地指向"下一首"；删的是末尾则回退一格
                        self.cursor = cur_pos.min(self.order.len().saturating_sub(1));
                        if self.order.is_empty() {
                            self.go_idle();
                            self.position_ms = 0;
                            self.last_reported_ms = 0;
                            self.pending_stop = true;
                            // 队列清空：历史栈里的下标已全部失效
                            self.history.clear();
                        } else {
                            self.instruct_load(was_playing, 0);
                        }
                    } else {
                        self.cursor = cur_pos.saturating_sub(removed_before_cursor);
                    }
                }
                QueueOp::Move { from, to } => {
                    // 与 Remove 同一坐标系：order 里的位置
                    if from >= self.order.len() || to >= self.order.len() || from == to {
                        return;
                    }
                    let cur_queue_idx = self.order.get(self.cursor).copied();
                    let moved = self.order.remove(from);
                    self.order.insert(to, moved);
                    // cursor 跟着"当前这首"走
                    if let Some(c) = cur_queue_idx {
                        if let Some(pos) = self.order.iter().position(|&i| i == c) {
                            self.cursor = pos;
                        }
                    }
                    self.commit_order();
                    self.bump_queue_version();
                }
            },

            PlayerCommand::Loaded { token, duration_ms } => {
                if token == self.token {
                    // 装载成功 = 上一首的失败已翻篇：防环计数清零、错误复位
                    self.consecutive_failures = 0;
                    self.error = None;
                    // 0 = 直播流没有总时长：对 UI 呈现 None
                    // 而不是 Some(0)——进度条按 source=stream 显示"直播中"
                    self.duration_ms = if duration_ms == 0 {
                        None
                    } else {
                        Some(duration_ms)
                    };
                    if self.status == PlaybackStatus::Loading {
                        // Loading 期间用户按过暂停 → 落 Paused（不接住这个意图就会被静默吞掉）
                        let want_pause = std::mem::take(&mut self.pending_pause);
                        self.status = if want_pause {
                            PlaybackStatus::Paused
                        } else {
                            PlaybackStatus::Playing
                        };
                    }
                }
            }

            PlayerCommand::Position { position_ms } => {
                self.last_reported_ms = position_ms;
                self.position_ms = position_ms;
            }

            PlayerCommand::Ended { token } => {
                if token != self.token {
                    return; // 过期回报丢弃
                }
                // 直播暂停时主动断开的"曲终"确认（见 TogglePause）：那一 Stop 是
                // 我们自己发的，不是播放结束。不认领的话会当场跳到下一首。
                if std::mem::take(&mut self.disconnecting) {
                    return;
                }
                // repeat=one：重播本曲
                if self.repeat == RepeatMode::One && self.current_track().is_some() {
                    self.instruct_load(true, 0);
                    return;
                }
                if self.advance() {
                    self.instruct_load(true, 0);
                } else {
                    self.go_idle();
                    self.position_ms = 0;
                    self.last_reported_ms = 0;
                    self.pending_stop = true; // 队尾：引擎必须真的停
                }
            }

            PlayerCommand::Failed { error } => {
                // 曲目自身问题（文件缺失 / IO / 解码 / 编码不支持）+ 仍有播放
                // 意图 → **自动跳下一曲**（主流播放器行为：foobar/VLC 都跳坏
                // 文件继续放）。设备级问题（DeviceLost/UnsupportedFormat/
                // Unknown）跳过没意义——重试还是同一台设备——维持停机报错。
                let skippable = matches!(
                    error.code,
                    AudioErrorCode::FileMissing
                        | AudioErrorCode::Io
                        | AudioErrorCode::Decode
                        | AudioErrorCode::CodecUnsupported
                );
                if skippable && self.wants_playback() {
                    self.error = Some(error);
                    self.consecutive_failures += 1;
                    if self.consecutive_failures > self.queue.len().max(1) as u32 {
                        // 整队坏文件防死循环：repeat-all 下 advance 会无限绕，
                        // 连续失败超过队列长度 → 停机（错误已在 error，UI 呈现）
                        self.status = PlaybackStatus::Error;
                        self.pending_stop = true;
                    } else if self.advance() {
                        self.instruct_load(true, 0);
                    } else {
                        // 队尾且 repeat=off：真的停住（引擎必须收到 Stop），
                        // 错误留给 UI 呈现
                        self.go_idle();
                        self.position_ms = 0;
                        self.last_reported_ms = 0;
                        self.pending_stop = true;
                        self.status = PlaybackStatus::Error;
                    }
                } else {
                    self.error = Some(error);
                    self.status = PlaybackStatus::Error;
                }
            }
        }
    }

    /// 重建播放顺序。`keep` 指定要保持在 cursor 位置的原 queue 下标。
    fn rebuild_order(&mut self, keep: Option<usize>) {
        let n = self.queue.len();
        let mut order: Vec<usize> = (0..n).collect();
        if self.shuffle && n > 1 {
            Self::shuffle_order(&mut order, keep, self.shuffle_seed());
        }
        self.order = order;
        // cursor 指向 keep 的位置
        if let Some(k) = keep {
            if let Some(pos) = self.order.iter().position(|&i| i == k) {
                self.cursor = pos;
                return;
            }
        }
        if self.cursor >= self.order.len() {
            self.cursor = 0;
        }
    }

    /// 洗牌核心（ToggleShuffle 与 hydrate 共用同一策略）：Fisher-Yates 全量
    /// 打乱后把 keep 的曲换到 order 位 0 —— shuffle 不打断当前歌，从它开始
    /// 随机往后播。
    fn shuffle_order(order: &mut [usize], keep: Option<usize>, seed: u64) {
        let n = order.len();
        // xorshift（种子强制奇数：全零状态是 xorshift 的不动点）
        let mut x = seed | 1;
        for i in (1..n).rev() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let j = (x % (i as u64 + 1)) as usize;
            order.swap(i, j);
        }
        if let Some(k) = keep {
            if let Some(pos) = order.iter().position(|&i| i == k) {
                if pos != 0 {
                    order.swap(pos, 0);
                }
            }
        }
    }

    /// 洗牌开启时的追加：把新曲逐个插进"未播尾部"（cursor 之后的区段）的
    /// 随机位置。当前曲与已播前缀的 order 位置不动——Append 不再整队重洗。
    fn append_shuffled(&mut self, first_new: usize) {
        let mut x = self.shuffle_seed() | 1;
        // 空队列（无当前曲）没有"已播前缀"可让，但首曲仍按 keep 语义钉在 order[0]——与 ToggleShuffle/hydrate 的"当前曲在
        // order 头部"不变量一致。否则后续随机插入可能落到首曲前面，cursor 跟着漂到 1。
        let pinned = self.order.is_empty();
        if pinned {
            self.order.push(first_new);
        }
        let tail_start = if pinned {
            1
        } else {
            (self.cursor + 1).min(self.order.len())
        };
        for qi in first_new..self.queue.len() {
            if pinned && qi == first_new {
                continue; // 首曲已钉，不再重复插入
            }
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            // 插入点 ∈ [tail_start, order.len()]（含末尾）；尾段随插入增长，
            // 且插入位置恒在 cursor 之后 → cursor 与已播前缀的下标不变
            let tail_len = self.order.len() - tail_start;
            let at = tail_start + (x % (tail_len as u64 + 1)) as usize;
            self.order.insert(at, qi);
        }
    }

    /// 洗牌种子：时间熵 + cursor + queue_version + 进程级自增熵。
    /// 只用毫秒会在同一毫秒内连续两次重排时得到同一种子 → 相同排列；
    /// 掺入进程内单调递增的 tick 后，同毫秒内必然不同（XOR 同源掩码相消）。
    fn shuffle_seed(&self) -> u64 {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let tick = TICK.fetch_add(1, Ordering::Relaxed);
        now_ms()
            ^ (self.cursor as u64).rotate_left(17)
            ^ self.queue_version.rotate_left(31)
            ^ tick.rotate_left(7)
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> TrackRef {
        TrackRef {
            id: id.into(),
            title: format!("T{id}"),
            artist: None,
            album: None,
            artist_id: None,
            album_id: None,
            duration_ms: Some(180_000),
            artwork_id: None,
            gain_db: None,
            audio: None,
            path: format!("D:/m/{id}.flac"),
        }
    }

    fn stream_track(url: &str) -> TrackRef {
        TrackRef::transient_stream(url, "某直播")
    }

    /// 播放一个流：队列就一项，autoplay=true。
    fn play_stream(p: &mut PlayerActor, url: &str) {
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![stream_track(url)],
            start: 0,
        }));
        p.take_pending_load().expect("装载意图");
    }

    /// `HTTP://` 也要标成流（引擎那边大小写不敏感，两处判定同规则）
    #[test]
    fn uppercase_scheme_is_still_a_stream() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![stream_track("HTTP://fm.test/live.m3u8")],
            start: 0,
        }));
        assert_eq!(p.state().source, AudioSource::Stream);
        assert_eq!(p.state().duration_ms, None, "直播没有总时长");
    }

    /// 直播暂停 = 断开：状态落 Paused、下发 Stop、已收听时长归零
    #[test]
    fn pausing_a_stream_disconnects() {
        let mut p = PlayerActor::new();
        play_stream(&mut p, "https://fm.test/live.m3u8");
        // 装载完成 → 正在播；播了 42 秒
        let token = p.state().token;
        p.reduce(PlayerCommand::Loaded {
            token,
            duration_ms: 0,
        });
        p.reduce(PlayerCommand::Position {
            position_ms: 42_000,
        });
        assert_eq!(p.state().status, PlaybackStatus::Playing);

        p.reduce(PlayerCommand::TogglePause);
        assert_eq!(p.state().status, PlaybackStatus::Paused);
        assert_eq!(p.state().position_ms, 0, "断开后已收听时长归零");
        assert!(p.take_pending_stop(), "直播暂停必须真的停引擎（断流）");
        assert!(!p.take_pending_stop(), "Stop 只发一次");
    }

    /// 断开引起的 Eof 不是曲终：队列里还有下一首，也必须留在原曲
    #[test]
    fn eof_from_disconnect_does_not_advance_queue() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![stream_track("https://fm.test/a.m3u8"), track("b")],
            start: 0,
        }));
        p.take_pending_load().unwrap();
        let token = p.state().token;
        p.reduce(PlayerCommand::Loaded {
            token,
            duration_ms: 0,
        });
        p.reduce(PlayerCommand::TogglePause);
        assert!(p.take_pending_stop());

        p.reduce(PlayerCommand::Ended { token });
        assert_eq!(p.state().index, Some(0), "不许推进到第二项");
        assert_eq!(p.state().status, PlaybackStatus::Paused);
        assert!(p.take_pending_load().is_none(), "也不许重新装载");

        // 认领之后，真正的曲终照常推进（标志只吃一次）
        p.reduce(PlayerCommand::Ended { token });
        p.take_pending_load().expect("这次应当前进到 b 并装载");
        assert_eq!(p.state().index, Some(1));
    }

    /// 直播恢复播放 = 重连：重新下发 Load（而不是把状态翻回 Playing 了事）
    #[test]
    fn resuming_a_stream_reconnects() {
        let mut p = PlayerActor::new();
        play_stream(&mut p, "https://fm.test/live.m3u8");
        let token = p.state().token;
        p.reduce(PlayerCommand::Loaded {
            token,
            duration_ms: 0,
        });
        p.reduce(PlayerCommand::TogglePause);
        assert_eq!(p.state().status, PlaybackStatus::Paused);

        p.reduce(PlayerCommand::TogglePause);
        let (token2, path, start_ms, autoplay) = p.take_pending_load().expect("重连必须重新装载");
        assert_eq!(path, "https://fm.test/live.m3u8");
        assert_eq!(start_ms, 0, "直播没有断点续听");
        assert!(autoplay);
        assert!(token2 > token, "新装载要有新 token，旧回调才会被丢弃");
        assert_eq!(p.state().status, PlaybackStatus::Loading);
    }

    /// 普通文件的暂停语义不变：不停止引擎、位置保留
    #[test]
    fn pausing_a_file_keeps_the_engine_loaded() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a")],
            start: 0,
        }));
        p.take_pending_load().unwrap();
        let token = p.state().token;
        p.reduce(PlayerCommand::Loaded {
            token,
            duration_ms: 180_000,
        });
        p.reduce(PlayerCommand::Position {
            position_ms: 30_000,
        });
        p.reduce(PlayerCommand::TogglePause);
        assert_eq!(p.state().status, PlaybackStatus::Paused);
        assert_eq!(p.state().position_ms, 30_000);
        assert!(!p.take_pending_stop(), "文件暂停不该停引擎");
        p.reduce(PlayerCommand::TogglePause);
        assert_eq!(p.state().status, PlaybackStatus::Playing);
        assert!(p.take_pending_load().is_none(), "文件恢复不重新装载");
    }

    #[test]
    fn empty_queue_state_uses_none_not_minus_one() {
        let p = PlayerActor::new();
        let s = p.state();
        assert_eq!(s.index, None, "空队列 index=null（不用 -1 哨兵）");
        assert_eq!(s.cursor, None, "空队列 cursor=null");
        assert!(s.current.is_none());
        assert_eq!(s.queue_length, 0);
    }

    #[test]
    fn stream_source_resets_when_queue_is_cleared() {
        // 队列里放一路 FM（http 路径）→ source=Stream
        let mut fm = track("fm");
        fm.path = "http://fm.test/live/stream.m3u8".into();
        fm.duration_ms = None;
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![fm],
            start: 0,
        }));
        assert_eq!(p.state().source, AudioSource::Stream, "http 路径必须判成流");

        // 清空队列 → 不能继续声称自己是 stream（否则 UI 一直"直播中"）
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![],
            start: 0,
        }));
        let s = p.state();
        assert_eq!(s.status, PlaybackStatus::Idle);
        assert_eq!(s.source, AudioSource::File, "队列空了，source 必须复位");

        // queue_snapshot() 里 self.queue[i] 对空 vec 取下标直接 panic，
        // 且 panic 发生在 WebView2 回调（cannot unwind）= 整个应用闪退。
        let snap = p.queue_snapshot();
        assert!(snap.ids.is_empty(), "清空后快照必须是空列表");
        assert_eq!(snap.index, 0, "清空后 cursor 必须复位");
    }

    #[test]
    fn replace_all_plays_first_track() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b"), track("c")],
            start: 0,
        }));
        let (token, path, start, autoplay) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/a.flac");
        assert!(autoplay);
        assert_eq!(start, 0);
        let s = p.state();
        assert_eq!(s.index, Some(0));
        assert_eq!(s.status, PlaybackStatus::Loading);
        assert_eq!(s.token, token);

        p.reduce(PlayerCommand::Loaded {
            token,
            duration_ms: 180_000,
        });
        assert_eq!(p.state().status, PlaybackStatus::Playing);
    }

    /// 直播的 `Loaded.duration_ms = 0` 必须呈现成 `duration_ms = null`：
    /// UI 靠"有时长才画进度条"决定进度条形态，`Some(0)` 会画出一条永远 0% 的条。
    #[test]
    fn loaded_zero_duration_becomes_none_for_streams() {
        let mut fm = track("fm");
        fm.path = "http://fm.test/live/stream.m3u8".into();
        fm.duration_ms = None;
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![fm],
            start: 0,
        }));
        let (token, _, _, _) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token,
            duration_ms: 0,
        });
        let s = p.state();
        assert_eq!(s.duration_ms, None, "直播无总时长 → null");
        assert_eq!(s.source, AudioSource::Stream);
    }

    #[test]
    fn eof_advances_repeat_off_stops_at_end() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        let (t1, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: t1,
            duration_ms: 1,
        });

        p.reduce(PlayerCommand::Ended { token: t1 });
        let (_, path, ..) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/b.flac");

        let t2 = p.take_pending_load(); // 不存在第二次 load
        assert!(t2.is_none());
        let token_now = p.state().token;
        p.reduce(PlayerCommand::Ended { token: token_now });
        assert_eq!(
            p.state().status,
            PlaybackStatus::Idle,
            "repeat=off 队尾停住"
        );
        assert!(p.take_pending_load().is_none());
    }

    #[test]
    fn repeat_one_replays() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        let (t1, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: t1,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::SetRepeat(RepeatMode::One));

        p.reduce(PlayerCommand::Ended { token: t1 });
        let (t2, path, start, autoplay) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/a.flac", "repeat=one 重播本曲");
        assert_eq!(start, 0);
        assert!(autoplay);
        assert_ne!(t2, t1, "token 递增");
    }

    #[test]
    fn repeat_all_wraps() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        let (t1, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: t1,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::SetRepeat(RepeatMode::All));

        p.reduce(PlayerCommand::Ended { token: t1 });
        let (_, path, ..) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/b.flac");

        p.reduce(PlayerCommand::Ended {
            token: p.state().token,
        });
        let (_, path, ..) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/a.flac", "repeat=all 环绕回第一首");
    }

    #[test]
    fn prev_restarts_after_three_seconds() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        let (t1, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: t1,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::Position { position_ms: 5_000 });

        p.reduce(PlayerCommand::Prev);
        let (_, path, start, _) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/a.flac", "5 秒处 prev 回本曲开头");
        assert_eq!(start, 0);
    }

    #[test]
    fn shuffle_keeps_current_then_restores_order() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: (0..10).map(|i| track(&format!("t{i}"))).collect(),
            start: 3,
        }));
        let _ = p.take_pending_load().unwrap();
        assert_eq!(p.state().index, Some(3));

        p.reduce(PlayerCommand::ToggleShuffle);
        let s = p.state();
        assert!(s.shuffle);
        // shuffle 后当前曲目仍在播放（同一首）
        assert_eq!(s.current.unwrap().id, "t3");
        // 洗牌后顺序应是原 10 首的排列
        let snap = p.queue_snapshot();
        let mut ids = snap.ids.clone();
        ids.sort();
        assert_eq!(ids.len(), 10);

        p.reduce(PlayerCommand::ToggleShuffle);
        let snap2 = p.queue_snapshot();
        assert_eq!(snap2.ids[0], "t0", "关闭 shuffle 恢复原序");
        // 当前曲目还是 t3
        assert_eq!(p.state().current.unwrap().id, "t3");
    }

    #[test]
    fn append_preserves_edits_and_hydrated_order() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b"), track("c")],
            start: 1,
        }));
        p.reduce(PlayerCommand::Queue(QueueOp::Move { from: 2, to: 1 }));
        p.reduce(PlayerCommand::Queue(QueueOp::PlayNext {
            tracks: vec![track("x")],
        }));
        p.reduce(PlayerCommand::Queue(QueueOp::Append {
            tracks: vec![track("d")],
        }));
        let expected = vec!["a", "c", "b", "x", "d"];
        assert_eq!(p.queue_snapshot().ids, expected);
        assert_eq!(p.state().current.unwrap().id, "b");

        let saved = p.state();
        let mut restored = PlayerActor::new();
        restored.hydrate(
            p.queue_refs(),
            saved.repeat,
            saved.shuffle,
            saved.volume,
            saved.muted,
            saved.rate,
            saved.position_ms,
            saved.current.as_ref().map(|t| t.id.as_str()),
        );
        assert_eq!(restored.queue_snapshot().ids, expected);
        assert_eq!(restored.state().current.unwrap().id, "b");
    }

    #[test]
    fn switching_during_loading_preserves_playback_intent() {
        for pauses in 0..=2 {
            for command in [
                PlayerCommand::Next,
                PlayerCommand::Prev,
                PlayerCommand::Queue(QueueOp::Remove { indices: vec![1] }),
            ] {
                let mut p = PlayerActor::new();
                p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
                    tracks: vec![track("a"), track("b"), track("c")],
                    start: 0,
                }));
                let first_token = p.state().token;
                p.take_pending_load();
                p.reduce(PlayerCommand::Next);
                p.take_pending_load();
                for _ in 0..pauses {
                    p.reduce(PlayerCommand::TogglePause);
                }
                p.reduce(command.clone());
                let (token, _, _, autoplay) = p.take_pending_load().unwrap();
                assert_eq!(autoplay, pauses != 1, "{command:?}, pauses={pauses}");
                p.reduce(PlayerCommand::Loaded {
                    token: first_token,
                    duration_ms: 1,
                });
                p.reduce(PlayerCommand::Loaded {
                    token,
                    duration_ms: 10_000,
                });
                assert_eq!(
                    p.state().status,
                    if autoplay {
                        PlaybackStatus::Playing
                    } else {
                        PlaybackStatus::Paused
                    }
                );
            }
        }
    }

    #[test]
    fn switching_while_paused_keeps_pause() {
        let mut p = PlayerActor::new();
        p.hydrate(
            vec![track("a"), track("b"), track("c")],
            RepeatMode::Off,
            false,
            0.5,
            false,
            1.0,
            0,
            Some("a"),
        );
        p.take_pending_load();
        for command in [
            PlayerCommand::Next,
            PlayerCommand::Prev,
            PlayerCommand::Queue(QueueOp::Remove { indices: vec![0] }),
        ] {
            p.reduce(command);
            let (token, _, _, autoplay) = p.take_pending_load().unwrap();
            assert!(!autoplay);
            p.reduce(PlayerCommand::Loaded {
                token,
                duration_ms: 10_000,
            });
            assert_eq!(p.state().status, PlaybackStatus::Paused);
        }
    }

    #[test]
    fn shuffle_history_survives_queue_deletions() {
        for (steps, removed, expected) in [
            (2, vec![0], "b"),
            (2, vec![1], "a"),
            (3, vec![0], "c"),
            (3, vec![0, 1], "c"),
            (3, vec![1], "c"),
        ] {
            let mut p = PlayerActor::new();
            p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
                tracks: vec![track("a"), track("b"), track("c"), track("d")],
                start: 0,
            }));
            p.reduce(PlayerCommand::ToggleShuffle);
            for (to, id) in ["a", "b", "c", "d"].iter().enumerate() {
                let from = p.queue_snapshot().ids.iter().position(|s| s == id).unwrap();
                p.reduce(PlayerCommand::Queue(QueueOp::Move { from, to }));
            }
            for _ in 0..steps {
                p.reduce(PlayerCommand::Next);
            }
            p.reduce(PlayerCommand::Queue(QueueOp::Remove {
                indices: removed.clone(),
            }));
            p.reduce(PlayerCommand::Prev);
            assert_eq!(
                p.state().current.unwrap().id,
                expected,
                "removed={removed:?}"
            );
            if steps == 3 && removed == vec![0] {
                p.reduce(PlayerCommand::Prev);
                assert_eq!(p.state().current.unwrap().id, "b");
            }
        }
    }

    #[test]
    fn empty_insertions_do_not_change_shuffled_queue() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::ToggleShuffle);
        p.take_queue_changed();
        p.reduce(PlayerCommand::Queue(QueueOp::Append { tracks: vec![] }));
        p.reduce(PlayerCommand::Queue(QueueOp::PlayNext { tracks: vec![] }));
        assert!(p.queue_snapshot().ids.is_empty());
        assert!(!p.take_queue_changed());
    }

    #[test]
    fn play_next_inserts_after_current() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        let _ = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Queue(QueueOp::PlayNext {
            tracks: vec![track("x")],
        }));

        let snap = p.queue_snapshot();
        assert_eq!(snap.ids, vec!["a", "x", "b"], "PlayNext 插到当前之后");

        p.reduce(PlayerCommand::Ended {
            token: p.state().token,
        });
        let (_, path, ..) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/x.flac", "播完当前播插入曲");
    }

    #[test]
    fn remove_current_advances_to_next() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b"), track("c")],
            start: 1,
        }));
        let _ = p.take_pending_load().unwrap();

        p.reduce(PlayerCommand::Queue(QueueOp::Remove { indices: vec![1] }));
        let (_, path, ..) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/c.flac", "删除当前曲后播下一首（原 c）");
        assert_eq!(p.queue_snapshot().ids, vec!["a", "c"]);
    }

    #[test]
    fn stale_tokens_are_dropped() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a")],
            start: 0,
        }));
        let (t1, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: t1,
            duration_ms: 1,
        });

        // 用旧 token 报 Ended 应被丢弃
        p.reduce(PlayerCommand::Ended { token: t1 - 1 });
        assert!(p.take_pending_load().is_none(), "过期 token 不触发推进");
        assert_eq!(p.state().status, PlaybackStatus::Playing);
    }

    #[test]
    fn append_to_empty_autoplays() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::Append {
            tracks: vec![track("a")],
        }));
        let (_, path, _, autoplay) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/a.flac");
        assert!(autoplay);
    }

    /// 空队列下 PlayNext 也要自动起播（与 Append 对齐）：没有当前曲时，
    /// "下一首播放"插入的就是播放起点。Idle 下插入后若不起播，
    /// 用户点了没反应。
    #[test]
    fn play_next_to_empty_autoplays() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::PlayNext {
            tracks: vec![track("a"), track("b")],
        }));
        let (_, path, _, autoplay) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/a.flac", "起播的是插入曲的第一首");
        assert!(autoplay);
        let s = p.state();
        assert_eq!(s.cursor, Some(0));
        assert_eq!(s.index, Some(0));
        assert_eq!(p.queue_snapshot().ids, vec!["a", "b"], "插入次序保持");
    }

    /// 队尾自然停住（Idle）后再 PlayNext：从插入曲继续起播——与空队列
    /// 同一条分支的另一半语义（Idle 且队列非空）。
    #[test]
    fn play_next_after_queue_end_autoplays() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a")],
            start: 0,
        }));
        let (tok, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::Ended { token: tok });
        assert_eq!(p.state().status, PlaybackStatus::Idle, "队尾停住");

        p.reduce(PlayerCommand::Queue(QueueOp::PlayNext {
            tracks: vec![track("x")],
        }));
        let (_, path, _, autoplay) = p.take_pending_load().expect("Idle 下 PlayNext 应起播");
        assert_eq!(path, "D:/m/x.flac", "从新插入曲继续");
        assert!(autoplay);
        assert_eq!(p.queue_snapshot().ids, vec!["a", "x"]);
    }

    /// 播放中 PlayNext 行为不变：只插入、不打断当前曲（回归锚）。
    #[test]
    fn play_next_while_playing_does_not_restart() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a")],
            start: 0,
        }));
        let (tok, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok,
            duration_ms: 1,
        });
        assert_eq!(p.state().status, PlaybackStatus::Playing);

        p.reduce(PlayerCommand::Queue(QueueOp::PlayNext {
            tracks: vec![track("x")],
        }));
        assert!(
            p.take_pending_load().is_none(),
            "播放中 PlayNext 不得重新装载"
        );
        assert_eq!(p.state().status, PlaybackStatus::Playing);
        assert_eq!(p.state().current.unwrap().id, "a", "当前曲不受影响");
    }

    /* 洗牌中的 Append（不整队重洗） */

    /// 洗牌中 Append：已有曲目的相对顺序不动，新曲只出现在未播区段
    /// （cursor 之后）。老实现每次 Append 都全量 Fisher-Yates，删一首不重洗
    /// 的克制策略对加一首同样适用。
    #[test]
    fn shuffle_append_keeps_unplayed_order() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: (0..8).map(|i| track(&format!("t{i}"))).collect(),
            start: 0,
        }));
        let _ = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::ToggleShuffle);
        let before = p.queue_snapshot().ids;
        assert_eq!(before.len(), 8);

        p.reduce(PlayerCommand::Queue(QueueOp::Append {
            tracks: vec![track("x"), track("y")],
        }));
        let after = p.queue_snapshot().ids;
        assert_eq!(after.len(), 10);

        // 旧曲相对顺序不变：过滤掉新曲后应与追加前完全一致
        let old: Vec<&str> = after
            .iter()
            .map(|s| s.as_str())
            .filter(|id| *id != "x" && *id != "y")
            .collect();
        let old_before: Vec<&str> = before.iter().map(|s| s.as_str()).collect();
        assert_eq!(old, old_before, "Append 不得打乱既有顺序");

        // 新曲只出现在未播区段（cursor 之后）
        let cursor = p.state().cursor.unwrap();
        for (pos, id) in after.iter().enumerate() {
            if id == "x" || id == "y" {
                assert!(
                    pos > cursor,
                    "新曲 {id} 出现在已播区段（pos={pos}，cursor={cursor}）"
                );
            }
        }
        // 当前曲不受影响
        assert_eq!(p.state().current.unwrap().id, before[0]);
        assert_eq!(p.state().cursor, Some(0), "当前曲位置不得移动");
    }

    /// 洗牌开启时空队列 Append 仍自动起播（append_shuffled 的退化路径）。
    #[test]
    fn shuffle_append_to_empty_autoplays() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::ToggleShuffle); // 先开洗牌（空队列下只是翻开关）
        p.reduce(PlayerCommand::Queue(QueueOp::Append {
            tracks: vec![track("a"), track("b")],
        }));
        let (_, path, _, autoplay) = p.take_pending_load().unwrap();
        assert!(autoplay, "空队列追加必须自动起播");
        let s = p.state();
        assert_eq!(s.cursor, Some(0));
        assert_eq!(s.index, Some(0));
        assert_eq!(s.queue_length, 2);
        let snap = p.queue_snapshot();
        assert_eq!(snap.ids.len(), 2);
        assert_eq!(
            path,
            format!("D:/m/{}.flac", snap.ids[0]),
            "装载的是 cursor 指向的曲"
        );
    }

    /* 随机模式的播放历史 */

    /// 随机连播 3 首 → Prev 回到上一首 → Prev 再回到上上首 → Next 前进行为正常。
    #[test]
    fn shuffle_prev_walks_history_stack() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: (0..5).map(|i| track(&format!("t{i}"))).collect(),
            start: 0,
        }));
        let (tok, p0, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::ToggleShuffle);
        let order = p.queue_snapshot().ids;
        assert_eq!(
            p.state().current.unwrap().id,
            order[0],
            "当前曲不被洗牌打断"
        );

        // 自动连播到第三首
        p.reduce(PlayerCommand::Ended { token: tok });
        let (tok2, p1, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok2,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::Ended { token: tok2 });
        let (tok3, p2, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok3,
            duration_ms: 1,
        });
        assert_eq!(
            p2,
            format!("D:/m/{}.flac", order[2]),
            "自动连播沿 order 前进"
        );

        p.reduce(PlayerCommand::Prev);
        let (_, back1, ..) = p.take_pending_load().unwrap();
        assert_eq!(back1, p1, "Prev 回到上一首");
        p.reduce(PlayerCommand::Prev);
        let (_, back2, ..) = p.take_pending_load().unwrap();
        assert_eq!(back2, p0, "再 Prev 回到上上首");

        // Next 沿 order 前进一步：正好回到 back1
        p.reduce(PlayerCommand::Next);
        let (_, fwd, ..) = p.take_pending_load().unwrap();
        assert_eq!(fwd, back1, "Next 沿 order 正常前进");
    }

    /// 历史栈只在随机模式入栈；非随机模式 Prev 行为完全不变。
    #[test]
    fn history_only_accumulates_in_shuffle_mode() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b"), track("c")],
            start: 0,
        }));
        let (tok, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::Ended { token: tok }); // → b
        let (tok2, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok2,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::Ended { token: tok2 }); // → c
        let (tok3, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok3,
            duration_ms: 1,
        });
        assert!(p.history.is_empty(), "非随机模式不入栈");

        p.reduce(PlayerCommand::Prev);
        let (_, path, ..) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/b.flac", "非随机 Prev 仍沿 order 后退");
    }

    /// 历史栈的清空时机：关闭洗牌 / ReplaceAll / 清空队列。
    #[test]
    fn history_cleared_on_shuffle_off_and_replace_all() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: (0..5).map(|i| track(&format!("t{i}"))).collect(),
            start: 0,
        }));
        let (tok, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::ToggleShuffle);
        p.reduce(PlayerCommand::Ended { token: tok });
        let (tok2, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok2,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::Ended { token: tok2 });
        let (tok3, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok3,
            duration_ms: 1,
        });
        assert_eq!(p.history.len(), 2, "两次前进应压栈两条");

        // 关闭洗牌 → 清栈
        p.reduce(PlayerCommand::ToggleShuffle);
        assert!(p.history.is_empty(), "关闭洗牌必须清历史栈");

        // 再开洗牌、前进两次攒历史，然后 ReplaceAll → 清栈
        p.reduce(PlayerCommand::ToggleShuffle);
        p.reduce(PlayerCommand::Ended { token: tok3 });
        let (tok4, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok4,
            duration_ms: 1,
        });
        p.reduce(PlayerCommand::Ended { token: tok4 });
        let (tok5, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok5,
            duration_ms: 1,
        });
        assert_eq!(p.history.len(), 2);
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: (0..3).map(|i| track(&format!("n{i}"))).collect(),
            start: 0,
        }));
        assert!(p.history.is_empty(), "ReplaceAll 必须清历史栈");
        let _ = p.take_pending_load();

        // 清空队列 → 清栈
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![],
            start: 0,
        }));
        assert!(p.history.is_empty());
    }

    /* Loading 期间的暂停 */

    #[test]
    fn pause_during_loading_lands_paused() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        let (tok, ..) = p.take_pending_load().unwrap();
        assert_eq!(p.state().status, PlaybackStatus::Loading);
        p.reduce(PlayerCommand::TogglePause); // Loading 中按暂停
        p.reduce(PlayerCommand::Loaded {
            token: tok,
            duration_ms: 1,
        });
        assert_eq!(
            p.state().status,
            PlaybackStatus::Paused,
            "Loading 期间的暂停必须生效"
        );

        p.reduce(PlayerCommand::TogglePause);
        assert_eq!(p.state().status, PlaybackStatus::Playing);

        // 新 Load 到达清掉标志：Next 装载后 Loaded → Playing（不是 Paused）
        p.reduce(PlayerCommand::Next);
        let (tok2, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok2,
            duration_ms: 1,
        });
        assert_eq!(
            p.state().status,
            PlaybackStatus::Playing,
            "新 Load 必须清掉暂停意图"
        );
    }

    /// 暂停意图不跨 ReplaceAll / 队尾停止存活。
    #[test]
    fn pending_pause_cleared_by_replace_all_and_stop() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        let (tok, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::TogglePause); // 记下暂停意图
                                              // 整队替换 → 新装载，暂停意图作废
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("c")],
            start: 0,
        }));
        let (tok2, ..) = p.take_pending_load().unwrap();
        assert_ne!(tok2, tok);
        p.reduce(PlayerCommand::Loaded {
            token: tok2,
            duration_ms: 1,
        });
        assert_eq!(
            p.state().status,
            PlaybackStatus::Playing,
            "ReplaceAll 必须清暂停意图"
        );

        // Loading 中按暂停 → 队尾停止（go_idle）→ 重新播放：意图不应复活
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("d")],
            start: 0,
        }));
        let (tok3, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::TogglePause);
        p.reduce(PlayerCommand::Ended { token: tok3 }); // repeat=off 队尾 → Idle
        assert_eq!(p.state().status, PlaybackStatus::Idle);
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("e")],
            start: 0,
        }));
        let (tok4, ..) = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::Loaded {
            token: tok4,
            duration_ms: 1,
        });
        assert_eq!(
            p.state().status,
            PlaybackStatus::Playing,
            "停止后暂停意图不得复活"
        );
    }

    /// 装载窗口的暂停意图是**翻转**语义：按一次 = 装载完落暂停，按两次 =
    /// 回到"接着放"（置 true 不翻转的话，"按了又按"卡死在暂停上）；
    /// 且意图必须能被命令路径读走下发引擎（pending_pause()），否则装载期
    /// 按暂停会"UI 落 Paused 而引擎继续出声"。
    #[test]
    fn loading_pause_intent_toggles_and_lands_on_loaded() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a")],
            start: 0,
        }));
        let (tok, ..) = p.take_pending_load().unwrap();
        assert!(!p.pending_pause(), "autoplay 装载的初始意图是播放");

        p.reduce(PlayerCommand::TogglePause);
        assert!(p.pending_pause(), "按一次：装载完应落暂停");
        p.reduce(PlayerCommand::Loaded {
            token: tok,
            duration_ms: 1,
        });
        assert_eq!(p.state().status, PlaybackStatus::Paused);

        // 再来一轮：装载中按两次 = 翻回播放
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("b")],
            start: 0,
        }));
        let (tok2, ..) = p.take_pending_load().unwrap();
        assert!(!p.pending_pause(), "新装载清除旧意图");
        p.reduce(PlayerCommand::TogglePause);
        p.reduce(PlayerCommand::TogglePause);
        assert!(!p.pending_pause(), "按两次：意图翻回播放");
        p.reduce(PlayerCommand::Loaded {
            token: tok2,
            duration_ms: 1,
        });
        assert_eq!(p.state().status, PlaybackStatus::Playing);
    }

    /* 洗牌种子熵 */

    /// 种子掺入进程级自增熵：同毫秒内连续两次取种子必不相同
    /// （老实现只用 now_ms，同毫秒两次重排产生相同排列）。
    #[test]
    fn shuffle_seed_diverges_within_same_millisecond() {
        let p = PlayerActor::new();
        let s1 = p.shuffle_seed();
        let s2 = p.shuffle_seed();
        assert_ne!(s1, s2, "同毫秒两次取种子必须不同");
    }

    /// 同一毫秒内两次"开洗牌"不得得到相同排列。
    #[test]
    fn reshuffle_in_same_millisecond_differs() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: (0..24).map(|i| track(&format!("t{i}"))).collect(),
            start: 0,
        }));
        let _ = p.take_pending_load().unwrap();
        p.reduce(PlayerCommand::ToggleShuffle);
        let first = p.queue_snapshot().ids;
        // 关了再开（同一毫秒内完成）：老实现会用相同种子得到相同排列
        p.reduce(PlayerCommand::ToggleShuffle);
        p.reduce(PlayerCommand::ToggleShuffle);
        let second = p.queue_snapshot().ids;
        assert_ne!(first, second, "同毫秒两次重排不应得到相同排列");
    }

    /* hydrate 的洗牌策略 */

    /// hydrate 开洗牌与 ToggleShuffle 同策略：当前曲钉到 order 位 0
    /// （不能用 rebuild_order(None)——当前曲会落在随机位置）。
    #[test]
    fn hydrate_shuffle_pins_current_to_front_like_toggle() {
        let mut p = PlayerActor::new();
        p.hydrate(
            (0..8).map(|i| track(&format!("t{i}"))).collect(),
            RepeatMode::Off,
            true,
            0.85,
            false,
            1.0,
            0,
            Some("t5"),
        );
        let _ = p.take_pending_load().unwrap();
        assert_eq!(
            p.state().cursor,
            Some(0),
            "hydrate 洗牌应把当前曲钉到 order 位 0"
        );
        assert_eq!(p.queue_snapshot().ids[0], "t5");
        assert_eq!(p.state().current.unwrap().id, "t5");
    }

    #[test]
    fn hydrate_restores_paused_at_position() {
        let mut p = PlayerActor::new();
        p.hydrate(
            vec![track("a"), track("b"), track("c")],
            RepeatMode::All,
            false,
            0.7,
            false,
            1.25,
            30_000,
            Some("b"),
        );
        let (token, path, start, autoplay) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/b.flac", "恢复到 current= b 的曲目");
        assert_eq!(start, 30_000, "从持久化位置继续");
        assert!(!autoplay, "恢复不自动播放");
        let s = p.state();
        assert_eq!(s.status, PlaybackStatus::Paused);
        assert_eq!(s.repeat, RepeatMode::All);
        assert_eq!(s.volume, 0.7);
        assert_eq!(s.rate, 1.25);
        assert_eq!(s.position_ms, 30_000);
        assert_eq!(s.token, token);
        assert_eq!(s.index, Some(1));
        assert_eq!(p.queue_ids(), vec!["a", "b", "c"], "queue_ids 是原序");

        // 恢复后点播放：Paused → Playing，不再触发新 load
        p.reduce(PlayerCommand::TogglePause);
        assert!(p.take_pending_load().is_none());
        assert_eq!(p.state().status, PlaybackStatus::Playing);
    }

    #[test]
    fn hydrate_shuffle_keeps_current_track() {
        let mut p = PlayerActor::new();
        p.hydrate(
            (0..8).map(|i| track(&format!("t{i}"))).collect(),
            RepeatMode::Off,
            true,
            0.85,
            false,
            1.0,
            0,
            Some("t5"),
        );
        let _ = p.take_pending_load().unwrap();
        assert_eq!(p.state().current.unwrap().id, "t5", "洗牌后当前曲仍是 t5");
        let mut ids = p.queue_snapshot().ids;
        ids.sort();
        assert_eq!(ids.len(), 8, "洗牌是排列，不丢曲");
    }

    #[test]
    fn hydrate_missing_current_falls_back_to_first() {
        let mut p = PlayerActor::new();
        p.hydrate(
            vec![track("a"), track("b")],
            RepeatMode::Off,
            false,
            0.85,
            false,
            1.0,
            0,
            Some("deleted"),
        );
        let (_, path, ..) = p.take_pending_load().unwrap();
        assert_eq!(path, "D:/m/a.flac", "当前曲已被删 → 回退第一首");
    }

    #[test]
    fn hydrate_empty_queue_stays_idle() {
        let mut p = PlayerActor::new();
        p.hydrate(vec![], RepeatMode::Off, false, 0.85, false, 1.0, 0, None);
        assert!(p.take_pending_load().is_none());
        assert_eq!(p.state().status, PlaybackStatus::Idle);
    }

    /* ReplayGain 归一化 */

    /// 装一首带 gain_db 的曲目并让它成为 current
    fn actor_with_gain(gain_db: Option<f64>) -> PlayerActor {
        let mut p = PlayerActor::new();
        let mut t = track("g");
        t.gain_db = gain_db;
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![t],
            start: 0,
        }));
        p.take_pending_load();
        p
    }

    #[test]
    fn normalize_off_keeps_volume() {
        let mut p = actor_with_gain(Some(-6.0));
        p.set_normalize(false);
        assert!((p.norm_factor() - 1.0).abs() < 1e-6);
        assert!((p.engine_volume() - p.volume().0 as f32).abs() < 1e-6);
    }

    #[test]
    fn normalize_applies_track_gain() {
        let mut p = actor_with_gain(Some(-6.0));
        p.set_normalize(true);
        // -6 dB ≈ 0.501
        assert!(
            (p.norm_factor() - 0.5011872).abs() < 1e-4,
            "{}",
            p.norm_factor()
        );
    }

    #[test]
    fn normalize_without_gain_is_unity() {
        let mut p = actor_with_gain(None);
        p.set_normalize(true);
        assert!((p.norm_factor() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn normalize_clamps_absurd_tags() {
        // 坏标签 -60 dB 不能把声音搞没；限幅到 -12 dB
        let mut p = actor_with_gain(Some(-60.0));
        p.set_normalize(true);
        assert!(
            (p.norm_factor() - 0.25118864).abs() < 1e-4,
            "{}",
            p.norm_factor()
        );
    }

    #[test]
    fn engine_volume_clamps_to_unity_and_mutes() {
        let mut p = actor_with_gain(Some(9.0));
        p.set_normalize(true);
        p.reduce(PlayerCommand::SetVolume {
            volume: 1.0,
            muted: false,
        });
        assert_eq!(p.engine_volume(), 1.0, "增益不能把音量推过 1.0");
        p.reduce(PlayerCommand::SetVolume {
            volume: 1.0,
            muted: true,
        });
        assert_eq!(p.engine_volume(), 0.0, "静音恒为 0");
    }

    /// 曲目自身问题（fileMissing）+ 播放意图 → 自动跳下一曲，不停机。
    #[test]
    fn skippable_failure_advances_to_next() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        p.take_pending_load().expect("首曲装载");
        // 首曲装载失败 → 跳第二曲
        p.reduce(PlayerCommand::Failed {
            error: AudioError {
                code: AudioErrorCode::FileMissing,
                message: "gone".into(),
            },
        });
        let load = p.take_pending_load().expect("应自动装载下一曲");
        assert_eq!(load.1, "D:/m/b.flac", "跳过坏文件装载第二曲");
        assert_ne!(p.state().status, PlaybackStatus::Error, "跳过不是停机");
    }

    /// 整队坏文件：连续失败超过队列长度 → 停机，不无限空转。
    #[test]
    fn all_bad_queue_stops_after_full_lap() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        p.take_pending_load().expect("首曲装载");
        // repeat=off 下 2 首队列：失败→跳 b→失败→队尾停机；第 4 次失败
        // （已停机、无播放意图）只能落 error 态，不再触发任何装载
        for _ in 0..4 {
            p.reduce(PlayerCommand::Failed {
                error: AudioError {
                    code: AudioErrorCode::Decode,
                    message: "bad".into(),
                },
            });
            p.take_pending_load();
        }
        assert_eq!(
            p.state().status,
            PlaybackStatus::Error,
            "整队坏文件最终停机"
        );
        assert!(p.take_pending_load().is_none(), "停机后不再有装载意图");
    }

    /// 设备级错误（deviceLost）永不自动跳——重试还是同一台设备。
    #[test]
    fn device_failure_stops_without_skip() {
        let mut p = PlayerActor::new();
        p.reduce(PlayerCommand::Queue(QueueOp::ReplaceAll {
            tracks: vec![track("a"), track("b")],
            start: 0,
        }));
        p.take_pending_load().expect("首曲装载");
        p.reduce(PlayerCommand::Failed {
            error: AudioError {
                code: AudioErrorCode::DeviceLost,
                message: " unplugged".into(),
            },
        });
        assert_eq!(p.state().status, PlaybackStatus::Error);
        assert!(p.take_pending_load().is_none(), "设备错误不触发跳过装载");
    }
}
