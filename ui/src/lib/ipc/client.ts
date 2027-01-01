/**
 * 新 IPC 客户端：**类型来自 Rust**，错误是结构化对象。
 *
 * 命令返回 `Result<T, ApiError>`，失败时宿主直接 **reject**，
 * 这里把 reject 值归一化成 `ApiError`（它不是 `Error` 实例，没有 stack）。
 *
 * 命令全量覆盖（条目数以本文件与方法为准，别在注释里写死 —— 这个数字在
 * 54/55 两个版本上腐烂过一次）。实际下发走 `transport()`（默认 Tauri invoke，
 * 浏览器预览时被 `lib/ipc/mock` 整体替换）—— 所以这个文件里没有任何
 * "是不是预览环境"的分支。
 *
 * 参数侧的约定：`query` / `settings` / `options`
 * 这类复合对象在 Rust 侧收 `Json` 再手动解析，所以这里用结构类型而不是
 * 生成的 DTO —— 生成物只覆盖**返回值**。原因：参数反序列化失败发生在命令体
 * 之前，用强类型参数会让"参数不合法"变成 Tauri 自己的一句话 reject，
 * 绕开 `ApiError` 的分类。
 */
import type {
  ApiError,
  ApiErrorCode,
  AlbumPage,
  AppInfo,
  ArtistPage,
  ChosenRoot,
  Diagnostics,
  DroppedItem,
  EqSettings,
  FileDeleteDone,
  FileTransferCancelled,
  FileTransferStarted,
  FileTransferState,
  HistoryCleared,
  HistoryStats,
  LibraryRoots,
  LibraryStats,
  Lyrics,
  OpenPathsReceipt,
  PlayerState,
  PlaylistAddResult, PlaylistRefresh,
  PlaylistDeleted,
  PlaylistExportResult,
  PlaylistImportResult,
  PlaylistSummary,
  QueueSnapshot,
  RemoveTracks,
  RefreshState,
  RepeatMode,
  RevealResult,
  RootsTrackCount,
  ScanCancel,
  ScanResult,
  SpectrumToggle,
  StationDetail,
  StationProgram,
  StationProgramEdit,
  StationSummary,
  TrackDetail,
  TrackPage,
} from './generated';
import { transport } from './transport';
import type { SmartRule } from '../smart';

export type { ApiError, ApiErrorCode };

/**
 * 命令参数里的 TrackQuery 形状（Rust `TrackWindowQuery`，B1 起一直是动态 Value）。
 *
 * **这个类型是源头**：`lib/query.ts` 的 `TrackQuery` 是它的别名，那边的 zod
 * schema 负责补齐默认值与拒绝非法值。所以入参形状只有一处定义，改这里等于
 * 同时改了三处调用（list / playQuery / idsForSelection）。
 */
export type TrackQueryInput = {
  sort?: 'title' | 'added' | 'artist' | 'album';
  direction?: 'asc' | 'desc';
  search?: string | null;
  artistId?: string | null;
  albumId?: string | null;
  /** 入库时间范围（毫秒，含 from 不含 to）——筛选器模态框 */
  addedFromMs?: number | null;
  addedToMs?: number | null;
  /**
   * 筛选器临时条件（`[{field,op,value}]`）——与动态歌单同一批键
   * （smart.rs parse_conds 解析），只在本次查询生效、不落库。
   * 旧 lastPlayed* 字段已随「上次播放」筛选档移除（后端字段保留兼容）。
   */
  conds?: Array<{ field: string; op: string; value: string | number }> | null;
  source?:
    | { kind: 'library' }
    | { kind: 'playlist'; playlistId: string }
    | { kind: 'recent' }
    | { kind: 'mostPlayed' };
  mode?: 'cursor' | 'offset';
  cursor?: string | null;
  offset?: number | null;
  limit?: number;
};

/** 批量选择请求（`library.idsForSelection`）。 */
export type SelectionIdsQuery = {
  query: TrackQueryInput;
  /** `'all'` = 当前视图全部；否则为 0 基下标 */
  indices: number[] | 'all';
};

/** 队列插入位置：`next` 插到当前曲之后，`end` 追加到队尾。 */
export type QueueInsertMode = { mode: 'next' | 'end' };

/**
 * 扫描选项：不传 `roots` 时后端按 settings `library.roots`
 * （数组，多目录并集单库）→ 旧 `library.root` → 系统 Music 目录取。
 */
export type ScanOptions = { roots?: string[] };


/** 没有固定形状的载荷（设置/UI 状态）：由 zod 兜住，见 `schema.ts`。 */
export type DynamicJson = Record<string, unknown>;

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null;
}

/**
 * 把 Tauri 的 reject 值归一化成 `ApiError`。
 *
 * Tauri 2 把 `Err(ApiError)` 序列化后直接作为 Promise 的 reject 值，
 * 所以 `e instanceof Error` 为假、`e.message` 可能是 undefined。
 * 任何非契约形状（管道断了、命令不存在）都归到 `internal`。
 */
export function toApiError(e: unknown): ApiError {
  if (isRecord(e) && typeof e.code === 'string' && typeof e.message === 'string') {
    return {
      code: e.code as ApiErrorCode,
      message: e.message,
      detail: typeof e.detail === 'string' ? e.detail : null,
      retryable: e.retryable === true,
    };
  }
  const text = e instanceof Error ? e.message : typeof e === 'string' ? e : JSON.stringify(e ?? null);
  return { code: 'internal', message: '调用失败', detail: text, retryable: false };
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await transport().invoke<T>(cmd, args);
  } catch (e) {
    throw toApiError(e);
  }
}

export const ipc = {
  app: {
    info: () => call<AppInfo>('app_info'),
    diagnostics: () => call<Diagnostics>('app_diagnostics'),
    /** 动态形状：设置项会演化，调用方用 `settingsSchema` 校验 */
    getSettings: () => call<DynamicJson>('app_get_settings'),
    setSettings: (settings: DynamicJson) => call<DynamicJson>('app_set_settings', { settings }),
    getUiState: () => call<DynamicJson>('app_get_ui_state'),
    setUiState: (state: DynamicJson) => call<void>('app_set_ui_state', { state }),
    /** 资源管理器打开数据目录；打不开也算成功（不弹错误框） */
    openDataDir: () => call<void>('app_open_data_dir'),
    openUrl: (url: string) => call<void>('app_open_url', { url }),
    /** 频谱 tap 订阅开关：面板打开才 true，关闭时引擎内零开销 */
    spectrumSet: (enabled: boolean) => call<SpectrumToggle>('spectrum_set', { enabled }),
  },

  /**
   * 自动刷新管线。
   *
   * 只有查询：触发是宿主自己的事（定时 30 s / 窗口聚焦 / 命令收尾），
   * 宿主不会替用户"点按钮"。
   */
  refresh: {
    /** 间隔 + 是否在前台 + 最近一次结果（诊断区读） */
    state: () => call<RefreshState>('refresh_state'),
  },

  library: {
    list: (query: TrackQueryInput) => call<TrackPage>('library_list', { query }),
    /** 按 ID 批量取（含音频规格）；返回顺序与入参一致，缺失的跳过 */
    tracks: (ids: string[]) => call<TrackDetail[]>('library_tracks', { ids }),
    stats: () => call<LibraryStats>('library_stats'),
    /** 阻塞直到扫描结束（进度走 `scan:progress`）；并发调用得 `busy` */
    scan: (options?: ScanOptions) => call<ScanResult>('library_scan', { options }),
    scanCancel: () => call<ScanCancel>('library_scan_cancel'),
    /** 打开系统目录选择器；用户取消返回 null。选中时回填完整根列表 */
    chooseRoot: () => call<ChosenRoot | null>('library_choose_root'),
    /**
     * 打开系统目录选择器，**只回路径**（不写任何设置）。
     *
     * 与 `chooseRoot` 的区别是副作用：那条会把选中的目录追加进曲库目录，
     * 只适合"加一个曲库根"。选待整理目录 / 整理落点必须用这条——否则
     * 选完就把它变成了曲库根（copy 模式下原件被再扫一遍 = 重复曲目），
     * 而且紧接着的重叠校验会拒绝这次选择，用户看不懂为什么。
     */
    pickFolder: () => call<string | null>('pick_folder'),
    /** 扫描根列表（监听中 `roots` + 停用 `paused`，settings KV） */
    rootsGet: () => call<LibraryRoots>('library_roots_get'),
    /** 覆盖写扫描根列表（后端再归一化：trim/去空/去引号/去重；两组不并存，监听中优先） */
    rootsSet: (roots: string[], paused: string[]) =>
      call<LibraryRoots>('library_roots_set', { roots, paused }),
    /** 删除这些目录会波及多少曲目（path_lower 前缀统计，只读） */
    rootsCount: (paths: string[]) => call<RootsTrackCount>('library_roots_count', { paths }),
    /** 从曲库删除这些目录下的曲目（只删索引不动磁盘，外键级联清歌单/队列/历史） */
    rootsPrune: (paths: string[]) => call<RemoveTracks>('library_roots_prune', { paths }),
    /** 清空整个曲库记录（只删索引不动磁盘；歌单壳保留，条目/历史级联清空） */
    clear: () => call<RemoveTracks>('library_clear'),
    /** 在文件管理器中定位；`revealed=false` 时看 `reason`，不是错误 */
    revealTrack: (trackId: string) => call<RevealResult>('library_reveal_track', { trackId }),
    /** 批量选择 → ID（全选 5 万首也只回一数组，UI 不必持有整库） */
    idsForSelection: (request: SelectionIdsQuery) =>
      call<string[]>('library_ids_for_selection', { request }),
    /** 从曲库移除（只删索引，不动磁盘文件） */
    removeTracks: (trackIds: string[]) => call<RemoveTracks>('library_remove_tracks', { trackIds }),
    
    /**
     * 专辑/艺人聚合浏览。只含**实际有曲目**的条目
     * 一次性返回前 500（后端 `FACET_LIMIT`），无游标；按名称排序。
     * 空白/缺省 `search` = 不过滤。
     */
    albums: (search?: string) => call<AlbumPage>('library_albums', { search }),
    artists: (search?: string) => call<ArtistPage>('library_artists', { search }),
    /** 曲库现有流派（去重，norm 序）；动态歌单"流派"条件的下拉数据源 */
    genres: () => call<string[]>('library_genres'),
  },

  playlist: {
    list: () => call<PlaylistSummary[]>('playlist_list'),
    /** 不存在返回 null（详情页空态），不是错误 */
    detail: (id: string) => call<PlaylistSummary | null>('playlist_detail', { id }),
    create: (name: string, trackIds?: string[], rule?: SmartRule) =>
      call<PlaylistSummary>('playlist_create', { name, trackIds, rule }),
    rename: (id: string, name: string) => call<PlaylistSummary>('playlist_rename', { id, name }),
    /** 更新动态歌单规则（手动歌单后端会明确报错） */
    setRule: (id: string, rule: SmartRule) => call<PlaylistSummary>('playlist_set_rule', { id, rule }),
    remove: (id: string) => call<PlaylistDeleted>('playlist_delete', { id }),
    /** 侧栏拖动排序；返回排好序的完整列表（省一次 roundtrip） */
    reorder: (from: number, to: number) => call<PlaylistSummary[]>('playlist_reorder', { from, to }),
    addTracks: (id: string, trackIds: string[]) =>
      call<PlaylistAddResult>('playlist_add_tracks', { id, trackIds }),
    /** 刷新动态歌单：重跑规则只追加新命中；返回本次新增数与刷新后总数 */
    refresh: (id: string) => call<PlaylistRefresh>('playlist_refresh', { id }),
    removeAt: (id: string, position: number) =>
      call<PlaylistSummary>('playlist_remove_at', { id, position }),
    move: (id: string, from: number, to: number) =>
      call<PlaylistSummary>('playlist_move', { id, from, to }),
    clear: (id: string) => call<PlaylistSummary>('playlist_clear', { id }),
    /**
     * 导入 m3u/m3u8 播放列表。不传 `path` 时由宿主弹原生文件选择框；
     * `playlist = null` 有两种含义，都不是错误：用户取消（unmatched 为空），
     * 或一条路径都没匹配到曲库（unmatched 有内容，提示先扫描）。
     * 未匹配条目带行号和原因（`notFound`），UI 自己决定怎么展示。
     */
    import: (path?: string) => call<PlaylistImportResult>('playlist_import', { path }),
    /**
     * 导出歌单为 m3u/m3u8。缺省 format=m3u8、style=absolute、encoding=utf8
     * （encoding 目前只收 utf8，参数位留给将来 GBK）。
     */
    export: (
      id: string,
      path: string,
      format?: 'm3u' | 'm3u8',
      style?: 'absolute' | 'relative',
    ) => call<PlaylistExportResult>('playlist_export', { id, path, format, style }),
  },

  files: {
    /**
     * 受理一个文件搬运任务（移动/拷贝，docs/84）。`scope`：整歌单（playlist
     * id）或一批曲目 id；`folder` 给了就套一级清洗后的歌单名文件夹（导出
     * 歌单），不给平铺进 targetDir（整理）。目标目录由 UI 先走 dialog JS
     * API 选好再传。有任务进行中时回 `busy`，UI 据此切占用视图。
     * 移动完成后 UI 负责触发一次曲库扫描（relocate 对账在扫描里）。
     */
    transferStart: (
      scope: { kind: 'playlist'; id: string } | { kind: 'tracks'; ids: string[] },
      targetDir: string,
      options?: {
        mode?: 'copy' | 'move';
        includeLyrics?: boolean;
        namePolicy?: 'skip' | 'rename';
        folder?: string;
      },
    ) => call<FileTransferStarted>('file_transfer_start', { scope, targetDir, options }),
    /** 请求取消。任务已结束 / id 不符 = 幂等成功（cancelled:false）。 */
    transferCancel: (jobId: string) =>
      call<FileTransferCancelled>('file_transfer_cancel', { jobId }),
    /** 进度快照：空闲 = null（开新面板），进行中 = 续显弹窗。 */
    transferState: () => call<FileTransferState | null>('file_transfer_state'),
    /**
     * 打开搬运目标文件夹（完成汇总按钮）。失败不弹错误框：`revealed: false`
     * + reason 由 UI 自己措辞（与 reveal 同口径）。
     */
    transferOpenTarget: (targetDir: string) =>
      call<RevealResult>('file_transfer_open_target', { targetDir }),
    /**
     * 回收站删除曲目源文件（docs/85）。同步命令：成功集已由后端随删移出
     * 曲库；删除失败的（最常见：正在播放被占用锁，os error 32）保留库行、
     * 进 failures 明细，UI 弹窗如实展示。
     */
    deleteTracks: (trackIds: string[]) =>
      call<FileDeleteDone>('file_delete_tracks', { trackIds }),
  },

  player: {
    state: () => call<PlayerState>('player_state'),
    /** 队列按版本号单独拉；5 万首的 ID 数组不该挤进每秒一次的状态广播 */
    queue: () => call<QueueSnapshot>('player_queue'),
    playTracks: (trackIds: string[], startIndex?: number) =>
      call<PlayerState>('player_play_tracks', { trackIds, startIndex }),
    /** 用"当前视图的查询"建队列：整库顺序必须由后端按同一份排序生成 */
    playQuery: (query: TrackQueryInput, startIndex?: number) =>
      call<PlayerState>('player_play_query', { query, startIndex }),
    /**
     * 拖入 / 选中一批文件：替换队列并播放第一项。
     * 音频、`m3u8` 清单、老式 `m3u` 歌单都从这一个口进；不进曲库。
     */
    openPaths: (paths: string[]) => call<OpenPathsReceipt>('player_open_paths', { paths }),
    toggle: () => call<PlayerState>('player_toggle'),
    next: () => call<PlayerState>('player_next'),
    prev: () => call<PlayerState>('player_prev'),
    seek: (positionMs: number) => call<PlayerState>('player_seek', { positionMs }),
    setVolume: (volume: number) => call<PlayerState>('player_set_volume', { volume }),
    toggleMute: () => call<PlayerState>('player_toggle_mute'),
    setRate: (rate: number) => call<PlayerState>('player_set_rate', { rate }),
    /** `cycle` = 顺序 → 列表循环 → 单曲循环 轮转（后端算下一档） */
    setRepeat: (repeat: RepeatMode | 'cycle') =>
      call<PlayerState>('player_set_repeat', { repeat }),
    setShuffle: (shuffle: boolean) => call<PlayerState>('player_set_shuffle', { shuffle }),
    enqueue: (trackIds: string[], options?: QueueInsertMode) =>
      call<PlayerState>('player_enqueue', { trackIds, options }),
    insertNext: (trackId: string) => call<PlayerState>('player_insert_next', { trackId }),
    removeAt: (index: number) => call<PlayerState>('player_remove_at', { index }),
    move: (from: number, to: number) => call<PlayerState>('player_move', { from, to }),
    clear: () => call<PlayerState>('player_clear'),
    /**
     * EQ 设置（协议 v6）：持久化 + 即时下发。返回**生效值**（clamp 后）——
     * UI 以返回值为准，不要用自己发出去的值更新状态。
     */
    setEq: (eq: EqSettings) => call<EqSettings>('player_set_eq', { eq }),
    /** 当前 EQ 设置（面板打开时回读一次；没保存过 = 默认） */
    getEq: () => call<EqSettings>('player_get_eq'),
  },

  lyrics: {
    /** 没找到回 `found=false`（UI 显示"暂无"），不当错误 */
    get: (trackId: string) => call<Lyrics>('lyrics_get', { trackId }),
  },

  /**
   * 直播 / 拖放。
   *
   * `classify` 是**唯一分类器**的后端出口：UI 不自己写扩展名 if-else ——
   * 两边各写一份必然漂移（`is_http_url` 大小写不一致就是这么来的）。
   */
  live: {
    classify: (paths: string[]) => call<DroppedItem[]>('classify_paths', { paths }),
    /** 打开一个 HLS 地址（标题缺省由后端从 URL 推） */
    open: (url: string, title?: string) =>
      call<PlayerState>('live_open', { url, title: title ?? null }),
    /** 选一个本地 m3u8/m3u 文件；取消回 null（取消不是错误） */
    pick: () => call<string | null>('live_pick_playlist'),
  },

  /**
   * 推流频道：**server 专属面**——调用方必须以
   * `backendCaps().streaming` 为门（桌面壳没有这些命令，invoke 会 404）。
   * 参数是动态 Value 侧解析（与 live/history 同款），这里用结构类型。
   */
  station: {
    list: () => call<StationSummary[]>('station_list', {}),
    get: (stationId: string) => call<StationDetail>('station_get', { stationId }),
    create: (input: { name: string; subtitle: string | null; description: string | null; coverUrl: string | null; visibility: string }) =>
      call<StationSummary>('station_create', { ...input }),
    update: (
      stationId: string,
      input: { name: string; subtitle: string | null; description: string | null; coverUrl: string | null; visibility: string },
    ) => call<StationSummary>('station_update', { stationId, ...input }),
    remove: (stationId: string) => call<void>('station_delete', { stationId }),
    setProgram: (stationId: string, edit: StationProgramEdit) =>
      call<StationProgram>('station_set_program', {stationId, ...edit}),
    apply: (stationId: string) => call<StationProgram>('station_apply', {stationId}),
    /** 开播/停播：先落库再起管/摘管——重启后 boot 按 active=1 批量拉起 */
    activate: (stationId: string, active: boolean) =>
      call<StationSummary>('station_activate', { stationId, active }),
    skip: (stationId: string) => call<{ raw: string }>('station_skip', { stationId }),
    /** 点歌插播（fallback 链顶，下一轨即播） */
    push: (stationId: string, trackId: string) =>
      call<{ raw: string }>('station_push', { stationId, trackId }),
  },

  history: {
    stats: () => call<HistoryStats>('history_stats'),
    clear: () => call<HistoryCleared>('history_clear'),
  },

};

// 「能不能重试」的判定收敛在 lib/errors.ts（错误呈现的唯一映射点，
// errorMessage / isNotFound / isBusy 都在那边），实现只保留一份。
// 本文件不再转发：errors.ts 本就 import 本文件的 toApiError，这里再
// 反向引它会成环（依赖图门禁会红）。lib/ipc/index.ts 直接从那里导出，
// 旧导入路径不受影响。
