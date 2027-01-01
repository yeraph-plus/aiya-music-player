/**
 * 浏览器预览的假后端。
 *
 * 目的：不接 Rust 也能渲染完整 UI、验证样式/布局/交互回归。
 * 实现是有意的"假"：数据在内存里生成（固定 seed，每次刷新都一样），
 * 设置/视图状态进 localStorage。**不是**模拟器——它不假装能出声。
 *
 * - `Track` 换成生成的 `TrackRow`（列表）与 `TrackDetail`（补 audio spec），
 *   玩家状态里的 `current` 用 `TrackRef`（不含 playCount 等列表字段）；
 * - 补齐 Rust 侧新增的必填字段（`availability` / `walkErrors` / `cursor` /
 *   `logDir` / `audioMode`）—— 少一个字段 TS 就红，这正是"生成类型当唯一来源"
 *   的好处。
 */
import type { AppSettings, LiveRecentEntry, ThemeMode } from '../../settings';
import { DEFAULT_SETTINGS } from '../../settings';
import type { TrackQuery, TrackQueryParsed } from '../../query';
import { parseTrackQuery } from '../../query';
import type { SelectionIdsQuery, QueueInsertMode } from '../client';
import type { UiState } from '../schema';

import type {
  AlbumFacet,
  AlbumPage,
  ArtistFacet,
  ArtistPage,
  Diagnostics,
  DroppedItem,
  EqSettings,
  FileDeleteDone,
  FileTransferStarted,
  HistoryStats,
  LibraryRoots,
  LibraryStats,
  Lyrics,
  OpenPathsReceipt,
  PlayerState,
  PlaylistAddResult,
  PlaylistExportResult,
  PlaylistImportResult,
  PlaylistSummary,
  QueueSnapshot,
  RemoveTracks,
  RevealResult,
  RootsTrackCount,
  ScanCancel,
  ScanResult,
  TrackAudio,
  TrackDetail,
  TrackPage,
  TrackRef,
  TrackRow,
} from '../generated';

/* 事件总线 */

/** 预览用内存事件总线：签名对齐 `transport().listen` 的底层（同步 unsubscribe） */


type Listener = (payload: unknown) => void;

/** 预览用内存事件总线：签名对齐 `transport().listen` 的底层（同步 unsubscribe） */
export class Emitter {
  private readonly listeners = new Map<string, Set<Listener>>();

  on(event: string, fn: Listener): () => void {
    let set = this.listeners.get(event);
    if (!set) {
      set = new Set();
      this.listeners.set(event, set);
    }
    set.add(fn);
    return () => {
      set.delete(fn);
    };
  }

  emit(event: string, payload: unknown): void {
    this.listeners.get(event)?.forEach((fn) => fn(payload));
  }
}

/* 确定性假数据 */

const ARTIST_POOL: Array<{ name: string; albums: string[] }> = [
  { name: '周深', albums: ['深的深', '大鱼'] },
  { name: '邓紫棋', albums: ['新的心跳', '摩天动物园'] },
  { name: '林俊杰', albums: ['伟大的渺小', '和自己对话'] },
  { name: '田馥甄', albums: ['日常', '渺小'] },
  { name: '陈奕迅', albums: ['C\'mon in~', '准备中'] },
  { name: '五月天', albums: ['自传', '后青春期的诗'] },
  { name: 'Taylor Swift', albums: ['1989', 'folklore'] },
  { name: 'YOASOBI', albums: ['THE BOOK'] },
  { name: 'ヨルシカ', albums: ['エルマ', '盗作'] },
  { name: '米津玄師', albums: ['STRAY SHEEP', 'BOOTLEG'] },
  { name: 'Aimer', albums: ['.mid dawn', 'walpurgis'] },
  { name: 'Coldplay', albums: ['Everyday Life', 'Music of the Spheres'] },
];

const TITLE_PARTS_A = ['夜行', '夏风', '纸飞机', '雨巷', '城南', '未寄', '候鸟', '灯塔', '薄荷', '长街', '微光', '绿洲', '潮汐', '枕边', '车站', '野火', '晨雾', '星图', '拾光', '晚风'];
const TITLE_PARTS_B = ['的信', '物语', '练习曲', '之后', '日记', '进行曲', '圆舞曲', '独白', '手记', '漫游', '物候', '絮语', '回声', '航路', '变奏', '慢板', '即景', '地图', '邮戳', '终点'];

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/**
 * 假音频规格：按 id 序号取模，让预览页能同时看到**无损 / Hi-Res / 有损 /
 * 未知**四种徽章形态（`lossless` 与 kbps 单位正靠它肉眼验）。
 */
function audioFor(id: string): TrackAudio {
  const n = Number.parseInt(id.slice(2), 10) || 0;
  switch (n % 4) {
    case 0:
      return { codec: 'FLAC', container: 'Flac', sampleRate: 44100, bitsPerSample: 16, bitrate: 900, channels: 2, lossless: true };
    case 1:
      return { codec: 'MPEG 1 Layer 3', container: 'Mpeg', sampleRate: 44100, bitsPerSample: 16, bitrate: 320, channels: 2, lossless: false };
    case 2:
      return { codec: 'FLAC', container: 'Flac', sampleRate: 96000, bitsPerSample: 24, bitrate: 2300, channels: 2, lossless: true };
    default:
      // 认不出（ALAC/AAC 共用 M4A 容器）：lossless = null，UI 显示"未知"
      return { codec: 'AAC', container: 'Mp4', sampleRate: 48000, bitsPerSample: 16, bitrate: 256, channels: 2, lossless: null };
  }
}

/**
 * 直播标题的缺省值：与 Rust 侧 `default_stream_title` 同一套口径。
 *
 * 末段像文件名（`index.m3u8`）就去掉扩展名当"台名"，否则退到主机名。
 * 抄一遍而不是让 UI 自己猜：真机下发的 `title` 已经是这个值，预览要是
 * 另算一套，同一串 URL 在两边会显示成不同的名字。
 */
function defaultStreamTitle(url: string): string {
  const stripped = url.split(/[?#]/)[0] ?? url;
  const tail = stripped.replace(/\/+$/, '').split('/').pop() ?? '';
  if (tail && tail.includes('.') && !tail.startsWith('http')) {
    const stem = tail.split('.')[0];
    if (stem) return stem;
  }
  const host = stripped.split('://')[1]?.split('/')[0];
  return host || url;
}

function toRef(track: TrackRow): TrackRef {
  return {
    id: track.id,
    title: track.title,
    artist: track.artist,
    album: track.album,
    artistId: track.artistId,
    albumId: track.albumId,
    durationMs: track.durationMs,
    artworkId: track.artworkId,
    gainDb: track.gainDb,
    audio: audioFor(track.id),
  };
}

function buildLibrary(): TrackRow[] {
  const rand = mulberry32(20261023);
  const tracks: TrackRow[] = [];
  const base = Date.UTC(2026, 8, 1) / 1000;
  // 流派池：筛选器的"流派"条件演练用（值域与曲库 genres 命令一致）
  const GENRE_POOL = ['流行', '民谣', '电子', '摇滚', '原声'];
  let n = 0;
  ARTIST_POOL.forEach((entry, ai) => {
    entry.albums.forEach((album, bi) => {
      const albumId = `al-${String(ai * 2 + bi + 1).padStart(2, '0')}`;
      const albumTracks = 8 + Math.floor(rand() * 6);
      for (let t = 1; t <= albumTracks; t++) {
        n += 1;
        const played = rand() < 0.35;
        tracks.push({
          id: `t-${String(n).padStart(4, '0')}`,
          title: `${TITLE_PARTS_A[Math.floor(rand() * TITLE_PARTS_A.length)]}${TITLE_PARTS_B[Math.floor(rand() * TITLE_PARTS_B.length)]}`,
          artistId: `ar-${String(ai + 1).padStart(2, '0')}`,
          artist: entry.name,
          albumId,
          album,
          albumArtist: entry.name,
          durationMs: 120000 + Math.floor(rand() * 200000),
          trackNo: t,
          discNo: 1,
          year: 2015 + Math.floor(rand() * 11),
          addedAtMs: Math.floor(base - rand() * 86400 * 180) * 1000,
          artworkId: null,
          playCount: played ? Math.floor(rand() * 60) : 0,
          // 与 addedAtMs 同规：base 是秒，×1000 成契约要求的毫秒（漏乘会显示 1970 年）
          lastPlayedAtMs: played ? Math.floor(base - rand() * 86400 * 60) * 1000 : null,
          gainDb: null,
          // 假数据全部"在线"：预览里不需要模拟灰标，那要看真库的 missing 状态
          availability: 'online',
          genre: GENRE_POOL[Math.floor(rand() * GENRE_POOL.length)],
          // 容器按真实扫描的分布写（lofty FileType Debug 串）：预览里保持
          // 真实分布；灰标只在 http 实机出现（browser-codecs 以 __AIYA_WEB__
          // 为判据，mock/预览保持桌面能力——e2e 形态口径）
          container: ['Mpeg', 'Flac', 'Mpeg', 'Mp4', 'Flac', 'Aiff'][n % 6],
        });
      }
    });
  });
  return tracks;
}

/**
 * 歌单种子：摘要 + **内容**（playlistId → trackId[]）。
 *
 * 改计数不动内容 —— 版面能看，但"歌单语义"验不了。真实库是 playlist_items
 * 表，预览也建一份对应结构，代价只是一个 Map。
 */
function buildPlaylistSeed(tracks: TrackRow[]): {
  summaries: PlaylistSummary[];
  items: Map<string, string[]>;
} {
  const now = Date.now();
  // 前 4 张是原始种子（id/名/内容都被 e2e 与旧 localStorage 依赖，不动）；
  // 后 8 张是滚动压测的增补：首页歌单行的横滚与侧栏歌单区的纵滚都要有
  // 足够的卡片才滚得起来。曲目区间与原 4 张错开，允许重叠（真实歌单也重叠）。
  const names = [
    '华语偏爱',
    '深夜自习室',
    '运动节拍',
    '通勤路上',
    '雨天爵士',
    '北欧电波',
    '咖啡因',
    '午夜公路',
    '粤语时代',
    '器乐全集',
    '白噪音',
    '夏日电台',
    '晨间人声',
    '后摇长途',
    '弦乐夜话',
    '城市漫步',
    '旧磁带',
    '失重系列',
    '车舱低音',
    '月末精选',
  ];
  const items = new Map<string, string[]>();
  const summaries = names.map((name, i) => {
    const id = `pl-${i + 1}`;
    const slice =
      i < 4
        ? tracks.slice(i * 23, i * 23 + 12 + i * 5)
        : tracks.slice(100 + ((i - 4) * 9) % 120, 100 + ((i - 4) * 9) % 120 + 10 + (i % 3) * 4);
    items.set(
      id,
      slice.map((t) => t.id),
    );
    return {
      id,
      name,
      description: null,
      kind: 'manual',
      ruleJson: null,
      trackCount: slice.length,
      durationMs: slice.reduce((sum, t) => sum + (t.durationMs ?? 0), 0),
      artworkId: null,
      createdAtMs: now - 86400_000 * (10 - i),
      updatedAtMs: now - 3600_000 * (i + 1),
      sortPosition: i,
    };
  });
  return { summaries, items };
}

/* localStorage 小工具 */

function loadJson<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? ({ ...fallback, ...(JSON.parse(raw) as object) } as T) : fallback;
  } catch {
    return fallback;
  }
}

/* 预览用假电台：浏览器里没有"最近打开"，空卡组只剩一张加号卡，轮播、
   切换动效与信息块都没东西可看。seed 三张台，**只对没有保存过设置的全新
   预览生效**——保存过的状态（哪怕 liveRecent 是空数组）一律尊重，
   否则用户删光的台会在下次启动复活，e2e 写进去的空态也会被顶掉 */
const PREVIEW_STATIONS: LiveRecentEntry[] = [
  {
    id: 'st-preview-lounge',
    url: 'https://stream.example.com/lounge/index.m3u8',
    title: 'Late Night Lounge',
    subtitle: 'Chill · 24 小时',
    description: '深夜律动与低温 house，适合亮着一半的灯。',
    source: 'manual',
    addedAtMs: Date.now() - 86_400_000 * 3,
  },
  {
    id: 'st-preview-city',
    url: 'https://radio.example.com/city/live/hls.m3u8',
    title: 'City FM',
    subtitle: '城市早高峰',
    description: '路况、天气和不太吵的歌。',
    source: 'manual',
    addedAtMs: Date.now() - 86_400_000 * 2,
  },
  {
    id: 'st-preview-jazz',
    url: 'https://cast.example.net/jazz/playlist.m3u8',
    title: 'Blue Note Radio',
    subtitle: 'Jazz · Classic',
    description: '从 hard bop 到 cool jazz，一整天不重样。',
    source: 'manual',
    addedAtMs: Date.now() - 86_400_000,
  },
];

function loadSettings(): AppSettings {
  const raw = localStorage.getItem('aiya.settings');
  if (raw) {
    try {
      return { ...DEFAULT_SETTINGS, ...(JSON.parse(raw) as AppSettings) };
    } catch {
      /* 损坏的存档按全新预览处理，落到下面的种子 */
    }
  }
  return { ...DEFAULT_SETTINGS, liveRecent: PREVIEW_STATIONS };
}

function saveJson(key: string, value: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* 隐私模式等场景：预览模式容忍 */
  }
}

/** mock 游标：base64url(JSON({ id }))；仅预览用，真实游标在 Rust 侧 */
function encodeCursorId(id: string): string {
  const bytes = new TextEncoder().encode(JSON.stringify({ id }));
  let binary = '';
  for (const b of bytes) binary += String.fromCharCode(b);
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

function decodeCursorId(cursor: string): string {
  const padded = cursor.replace(/-/g, '+').replace(/_/g, '/');
  const binary = atob(padded + '='.repeat((4 - (padded.length % 4)) % 4));
  const parsed = JSON.parse(new TextDecoder().decode(Uint8Array.from(binary, (c) => c.charCodeAt(0)))) as { id?: unknown };
  if (typeof parsed.id !== 'string') throw new Error('E_INVALID_CURSOR');
  return parsed.id;
}

/* Mock 后端 */

export interface MockSeed {
  settings?: Partial<AppSettings>;
  uiState?: UiState;
  roots?: string[];
  empty?: boolean;
  track?: (track: TrackRow, index: number) => TrackRow;
  playlist?: (playlist: PlaylistSummary, index: number) => PlaylistSummary;
  lyrics?: Lyrics;
  startTrack?: boolean;
}

export class MockBackend {
  readonly emitter = new Emitter();


  private tracks: TrackRow[];
  private playlists: PlaylistSummary[];
  /** 歌单内容（真实库对应 playlist_items 表） */
  private playlistItems: Map<string, string[]>;
  private settings: AppSettings = loadSettings();
  private uiState: UiState = loadJson('aiya.uiState', {} as UiState);
  private look: { theme: ThemeMode } = loadJson('aiya.look', {
    theme: 'dark' as ThemeMode,
  });

  private playerState: PlayerState = {
    queueLength: 0,
    queueVersion: 0,
    index: null,
    cursor: null,
    repeat: 'off',
    shuffle: false,
    status: 'idle',
    source: 'file',
    positionMs: 0,
    durationMs: null,
    volume: 0.85,
    muted: false,
    rate: 1,
    error: null,
    current: null,
    token: 0,
    updatedAtMs: Date.now(),
  };
  private queueIds: string[] = [];
  /**
   * 队列里的临时项（`file:` / `stream:`）。真机由 `queue_snapshot()` 给出，
   * 预览里跟着 `playStream` 一起摆——队列面板靠它给这一类行画标题与来源标记。
   */
  private queueTransient: TrackRef[] = [];
  /** 频谱假帧定时器：只在 `spectrum_set(true)` 期间跑 */
  private spectrumTimer: ReturnType<typeof setInterval> | null = null;
  /**
   * 播放位置定时器：`playing` 期间按 ~10Hz 推进 positionMs（与真引擎的
   * 10Hz 上报同频），整秒变化才 emit `player:state`——暂停/空闲即停。
   */
  private stateTimer: ReturnType<typeof setInterval> | null = null;

  constructor(private readonly seed: MockSeed = {}) {
    this.tracks = seed.empty ? [] : buildLibrary().map((track, index) => seed.track?.(track, index) ?? track);
    const playlists = buildPlaylistSeed(this.tracks);
    this.playlists = seed.empty ? [] : playlists.summaries.map((playlist, index) => seed.playlist?.(playlist, index) ?? playlist);
    this.playlistItems = seed.empty ? new Map() : playlists.items;
    if (seed.settings) {
      this.settings = { ...DEFAULT_SETTINGS, liveRecent: PREVIEW_STATIONS, ...seed.settings };
      this.look = { theme: this.settings.theme };
    }
    if (seed.uiState) this.uiState = seed.uiState;
    if (seed.roots) this.scanRoots = seed.roots;
    if (seed.startTrack && this.tracks.length) {
      this.playQueue(this.tracks.slice(0, 8).map(track => track.id), 0);
      this.seek(24_000);
    }
  }

  /* library */

  libraryList(rawQuery: TrackQuery | undefined): TrackPage {
    const started = performance.now();
    const q: TrackQueryParsed = parseTrackQuery(rawQuery ?? { mode: 'cursor' });
    const rows = this.sortForSource(this.filter(q), q);
    const total = rows.length;
    let start = 0;
    if (q.mode === 'offset') {
      start = q.offset;
    } else if (q.cursor) {
      // mock 游标：直接编码定位 id；语义与契约一致（只用于向后翻页）
      try {
        const decoded = decodeCursorId(q.cursor);
        const idx = rows.findIndex((t) => t.id === decoded);
        start = idx >= 0 ? idx + 1 : 0;
      } catch {
        start = 0;
      }
    }
    const items = rows.slice(start, start + q.limit);
    const nextCursor =
      q.mode === 'cursor' && start + q.limit < total && items.length > 0
        ? encodeCursorId(items[items.length - 1]!.id)
        : null;
    const tookMs = performance.now() - started;
    return {
      items,
      total,
      limit: q.limit,
      mode: q.mode,
      nextCursor,
      // 契约里 offset 是必填的 `number | null`（不是可选字段）
      offset: q.mode === 'offset' ? q.offset : null,
      tookMs: Math.max(1, Math.round(tookMs)),
    };
  }

  libraryTracks(ids: string[]): TrackDetail[] {
    const byId = new Map(this.tracks.map((t) => [t.id, t]));
    const out: TrackDetail[] = [];
    for (const id of ids) {
      const row = byId.get(id);
      if (row) out.push({ ...row, audio: audioFor(row.id) });
    }
    return out;
  }

  /**
   * 预览里 `library_stats` 报多少个"位置缺失"。
   *
   * 默认 0（假库的文件都在）。要给首页那条"位置缺失"告警留一条能走的路——
   * 这条路变成"设置 → 曲库"的一次性跳转，没有它就只能手验。`?missing=2` 打开。
   */
  missingLocations = 0;

  libraryStats(): LibraryStats {
    const albums = new Set(this.tracks.map((t) => t.albumId));
    const artists = new Set(this.tracks.map((t) => t.artistId));
    const durationMs = this.tracks.reduce((s, t) => s + (t.durationMs ?? 0), 0);
    return {
      tracks: this.tracks.length,
      albums: albums.size,
      artists: artists.size,
      locations: this.tracks.length,
      missingLocations: this.missingLocations,
      totalDurationMs: durationMs,
      // 假库不记文件大小（TrackDetail 也不带 sizeBytes）：按 320kbps 折算了一下——40
      // byte/ms。数值随曲库变化，截图里不会是一串 0，也不再需要为这一个字段编一个固定常量。
      totalBytes: Math.round(durationMs * 40),
      // 索引体积原本固定 0：预览里"索引大小 0 B"看着像库里没东西（真实库
      // 绝不可能是 0）。按每首约 1.6KB 估一个随曲库增长的数。
      dbBytes: Math.round(this.tracks.length * 1.6 * 1024),
      schemaVersion: 2,
    };
  }

  removeTracks(trackIds: string[]): { removed: number } {
    const gone = new Set(trackIds);
    const before = this.tracks.length;
    this.tracks = this.tracks.filter((t) => !gone.has(t.id));
    return { removed: before - this.tracks.length };
  }

  idsForSelection(request: SelectionIdsQuery): string[] {
    const q = parseTrackQuery({ ...request.query, mode: 'cursor' });
    const rows = this.sortForSource(this.filter(q), q);
    if (request.indices === 'all') return rows.map((t) => t.id);
    return request.indices
      .map((i) => rows[i]?.id)
      .filter((id): id is string => typeof id === 'string');
  }

  /**
   * 专辑/艺人聚合（真后端是 SQL GROUP BY，预览从内存曲目里聚合同一形状）。
   * 与真后端同口径：只含有曲目的条目、按名称排序、上限 500、响应带 total。
   */
  libraryAlbums(search?: string): AlbumPage {
    const needle = search?.trim().toLowerCase() || null;
    const map = new Map<string, AlbumFacet>();
    for (const t of this.tracks) {
      if (!t.albumId) continue;
      let f = map.get(t.albumId);
      if (!f) {
        f = {
          id: t.albumId,
          title: t.album ?? t.albumId,
          artistId: t.artistId,
          artist: t.albumArtist ?? t.artist,
          year: t.year,
          artworkId: t.artworkId,
          trackCount: 0,
          totalDurationMs: 0,
        };
        map.set(t.albumId, f);
      }
      f.trackCount += 1;
      f.totalDurationMs += t.durationMs ?? 0;
    }
    const all = [...map.values()]
      .filter((f) => !needle || f.title.toLowerCase().includes(needle))
      .sort((a, b) => a.title.localeCompare(b.title, 'zh') || a.id.localeCompare(b.id));
    return { items: all.slice(0, 500), total: all.length };
  }

  libraryArtists(search?: string): ArtistPage {
    const needle = search?.trim().toLowerCase() || null;
    const tracks = new Map<string, ArtistFacet>();
    const albums = new Map<string, Set<string>>();
    for (const t of this.tracks) {
      if (!t.artistId) continue;
      let f = tracks.get(t.artistId);
      if (!f) {
        f = {
          id: t.artistId,
          name: t.artist ?? t.artistId,
          artworkId: t.artworkId,
          trackCount: 0,
          albumCount: 0,
          totalDurationMs: 0,
        };
        tracks.set(t.artistId, f);
      }
      f.trackCount += 1;
      f.totalDurationMs += t.durationMs ?? 0;
      if (t.albumId) {
        let set = albums.get(t.artistId);
        if (!set) albums.set(t.artistId, (set = new Set()));
        set.add(t.albumId);
      }
    }
    const all = [...tracks.values()]
      .filter((f) => !needle || f.name.toLowerCase().includes(needle))
      .map((f) => ({ ...f, albumCount: albums.get(f.id)?.size ?? 0 }))
      .sort((a, b) => a.name.localeCompare(b.name, 'zh') || a.id.localeCompare(b.id));
    return { items: all.slice(0, 500), total: all.length };
  }

  revealTrack(_trackId: string): RevealResult {
    return { revealed: false, reason: '浏览器预览模式不可用' };
  }

  /**
  /**
   * 预览环境的取消支持：真后端走 scan_cancel 标志位，mock 用一个
   * 布尔等价物。每步之间轮询一次，置位后发 `cancelled` 终态事件并提前返回
   * ——与真后端"已完成批次保留、取消路径不跑对账"的语义对齐。
   */
  private scanRunning = false;
  private scanCancelRequested = false;

  scanCancel(): ScanCancel {
    if (!this.scanRunning) return { cancelled: false };
    this.scanCancelRequested = true;
    return { cancelled: true };
  }

  async scan(): Promise<ScanResult> {
    const started = Date.now();
    // 阶段顺序与真后端逐字对齐：walking → parsing（解析与
    // 入库重叠）→ importing（解析全完、排队入库）→ done。
    // 无 `artwork` 段：封面随解析 worker 落盘，不单独成相——
    // mock 不保留"只在 mock 里才有"的状态。
    //
    // `parsed > scanned` 是常态而不是 bug：解析比入库快，两者差值就是排队量，
    // 也正是 UI 要显示「解析 X · 已入库 Y」的理由。
    // 步长 400ms：给 e2e 的「取消任务」点击留出落在扫描中途的窗口。
    const total = this.tracks.length;
    const half = Math.floor(total / 2);
    const steps: { phase: string; scanned: number; parsed: number; imported: number }[] = [
      { phase: 'walking', scanned: 0, parsed: 0, imported: 0 },
      { phase: 'parsing', scanned: half, parsed: Math.floor(total * 0.75), imported: half },
      { phase: 'importing', scanned: total - 1, parsed: total, imported: total - 1 },
      { phase: 'done', scanned: total, parsed: total, imported: total },
    ];
    this.scanRunning = true;
    this.scanCancelRequested = false;
    try {
      for (const s of steps) {
        if (this.scanCancelRequested && s.phase !== 'done') {
          const cancelledAt = s.scanned;
          this.emitter.emit('scan:progress', {
            phase: 'cancelled',
            scanned: cancelledAt,
            parsed: s.parsed,
            total,
            imported: s.imported,
            updated: 0,
            skipped: 0,
            failed: 0,
            missing: 0,
            currentPath: null,
            elapsedMs: Date.now() - started,
          });
          return {
            scanned: cancelledAt,
            imported: s.imported,
            updated: 0,
            unchanged: 0,
            failed: 0,
            missing: 0,
            walkErrors: 0,
            cancelled: true,
            errors: [],
            elapsedMs: Date.now() - started,
          };
        }
        this.emitter.emit('scan:progress', {
          ...s,
          total,
          skipped: 0,
          failed: 0,
          currentPath: null,
          elapsedMs: Date.now() - started,
        });
        await new Promise((r) => setTimeout(r, 400));
      }
    } finally {
      this.scanRunning = false;
    }
    return {
      scanned: total,
      imported: total,
      updated: 0,
      unchanged: 0,
      failed: 0,
      missing: 0,
      walkErrors: 0,
      cancelled: false,
      errors: [],
      elapsedMs: Date.now() - started,
    };
  }

  /* 扫描根列表 */

  private scanRoots: string[] = ['D:/MUSIC_Player/test-music'];
  /** 停止监听的目录（与真后端 `library.roots.paused` 同语义） */
  private scanRootsPaused: string[] = [];

  rootsGet(): LibraryRoots {
    return { roots: [...this.scanRoots], paused: [...this.scanRootsPaused] };
  }

  /** 与真后端同语义：trim / 去空行 / 去引号 / 大小写不敏感去重；两组不并存（监听中优先） */
  rootsSet(roots: string[], paused: string[]): LibraryRoots {
    const normalize = (items: string[]): string[] => {
      const cleaned: string[] = [];
      for (const item of items) {
        const s = item
          .trim()
          .replace(/^["']+|["']+$/g, '')
          .trim();
        if (!s) continue;
        if (!cleaned.some((r) => r.toLowerCase() === s.toLowerCase())) cleaned.push(s);
      }
      return cleaned;
    };
    this.scanRoots = normalize(roots);
    const watched = new Set(this.scanRoots.map((r) => r.toLowerCase()));
    this.scanRootsPaused = normalize(paused).filter((p) => !watched.has(p.toLowerCase()));
    return { roots: [...this.scanRoots], paused: [...this.scanRootsPaused] };
  }

  /** mock 库没有真实 path_lower 数据，按目录名出现次数给个示意值 */
  rootsCount(paths: string[]): RootsTrackCount {
    return { count: paths.length * 3 };
  }

  rootsPrune(paths: string[]): RemoveTracks {
    void paths;
    return { removed: 0 };
  }

  /** Windows 路径比较归一（与 Rust canon_path 同语义） */
  private static normPath(p: string): string {
    return p.trim().replaceAll('/', '\\').replace(/\\+$/, '').toLowerCase();
  }

  /** 重叠：相等 / a 在 b 里 / b 在 a 里（与 Rust paths_overlap 同语义） */
  private static overlaps(a: string, b: string): boolean {
    const ca = MockBackend.normPath(a);
    const cb = MockBackend.normPath(b);
    if (!ca || !cb) return false;
    return ca === cb || ca.startsWith(`${cb}\\`) || cb.startsWith(`${ca}\\`);
  }

  /** 在内或相等（含分隔符边界，防 D:\Music2 冒充 D:\Music 的子目录） */
  private static within(a: string, b: string): boolean {
    const ca = MockBackend.normPath(a);
    const cb = MockBackend.normPath(b);
    if (!ca || !cb) return false;
    return ca === cb || ca.startsWith(`${cb}\\`);
  }

  /**
   * 纯目录选择器（`pick_folder`）。浏览器里没有系统对话框，所以回假路径。
   *
   * **交替返回**两个目录：待整理目录需要一个曲库之外的，整理落点需要一个在
   * 曲库之内的——同一个路径不可能同时满足（这正是不该复用二者的原因）。
   * 交替让"选待整理目录"和"选落点"两条路在预览里都能各走完一次。
   */
  private pickSeq = 0;

  pickFolder(): string {
    // 两个干净路径（不拼 `..`）：展示用，也免得规范化差异让校验结论变得难猜
    const root = this.scanRoots[0] ?? 'D:/MUSIC_Player/test-music';
    this.pickSeq += 1;
    return this.pickSeq % 2 === 1 ? 'D:/MUSIC_Player/inbox' : `${root}/整理`;
  }

  /** 清空整个曲库记录（真后端级联清歌单条目/历史；mock 只清 tracks） */
  clearLibrary(): RemoveTracks {
    const removed = this.tracks.length;
    this.tracks = [];
    return { removed };
  }

  /* playlists */

  playlistList(): PlaylistSummary[] {
    return this.playlists;
  }

  playlistDetail(id: string): PlaylistSummary | null {
    return this.playlists.find((p) => p.id === id) ?? null;
  }

  playlistCreate(name: string, trackIds?: string[], rule?: Record<string, unknown>): PlaylistSummary {
    const now = Date.now();
    const isSmart = rule != null;
    const summary: PlaylistSummary = {
      id: `pl-${now}`,
      name,
      description: null,
      kind: isSmart ? 'smart' : 'manual',
      ruleJson: isSmart ? JSON.stringify(rule) : null,
      trackCount: isSmart ? 0 : (trackIds?.length ?? 0),
      durationMs: 0,
      artworkId: null,
      createdAtMs: now,
      updatedAtMs: now,
      sortPosition: this.playlists.length,
    };
    this.playlistItems.set(summary.id, isSmart ? this.matchRule(rule) : [...(trackIds ?? [])]);
    this.playlists.push(summary);
    return this.syncPlaylist(summary.id) ?? summary;
  }

  /** 规则求值（mock 版）：字段/操作符与 smart.ts、后端 parse_conds 同一套键 */
  private matchRule(rule: Record<string, unknown> | undefined): string[] {
    if (!rule) return [];
    const conds = (rule['all'] as Array<Record<string, unknown>> | undefined) ?? [];
    const hits = this.tracks.filter((t) =>
      conds.every((c) => {
        const field = String(c['field']);
        const op = String(c['op']);
        const value = c['value'];
        switch (field) {
          case 'genre': {
            const v = String(value).toLowerCase();
            const g = (t.genre ?? '').toLowerCase();
            return op === 'eq' ? g === v : g.includes(v);
          }
          case 'artist':
            return (t.artist ?? '').toLowerCase().includes(String(value).toLowerCase());
          case 'album':
            return (t.album ?? '').toLowerCase().includes(String(value).toLowerCase());
          case 'year':
            return t.year != null && (op === 'gte' ? t.year >= Number(value) : t.year <= Number(value));
          case 'playCount':
            return op === 'gte' ? t.playCount >= Number(value) : t.playCount <= Number(value);
          default:
            return false;
        }
      }),
    );
    return hits.map((t) => t.id);
  }

  playlistSetRule(id: string, rule: Record<string, unknown>): PlaylistSummary | null {
    const p = this.playlists.find((x) => x.id === id);
    if (!p || p.kind !== 'smart') return p ?? null;
    p.ruleJson = JSON.stringify(rule);
    p.updatedAtMs = Date.now();
    // 替换重算：清空现有曲目、按新规则重新物化（与宿主同语义）
    this.playlistItems.set(id, this.matchRule(rule));
    return this.syncPlaylist(id);
  }

  /** 刷新动态歌单：重跑规则只追加新命中（块保持规则顺序，顶到最前） */
  playlistRefresh(id: string): { added: number; total: number } {
    const p = this.playlists.find((x) => x.id === id);
    if (!p || p.kind !== 'smart') throw new Error('E_NOT_FOUND');
    const rule = JSON.parse(p.ruleJson ?? '{}') as Record<string, unknown>;
    const current = this.playlistItems.get(id) ?? [];
    const known = new Set(current);
    const fresh = this.matchRule(rule).filter((tid) => !known.has(tid));
    this.playlistItems.set(id, [...fresh, ...current]);
    this.syncPlaylist(id);
    return { added: fresh.length, total: current.length + fresh.length };
  }

  /** 按内容表重算计数/时长（真实库是 DB 侧维护，预览手算） */
  private syncPlaylist(id: string): PlaylistSummary | null {
    const p = this.playlists.find((x) => x.id === id);
    if (!p) return null;
    const ids = this.playlistItems.get(id) ?? [];
    const byId = new Map(this.tracks.map((t) => [t.id, t]));
    p.trackCount = ids.length;
    p.durationMs = ids.reduce((sum, tid) => sum + (byId.get(tid)?.durationMs ?? 0), 0);
    p.updatedAtMs = Date.now();
    return p;
  }

  playlistRename(id: string, name: string): PlaylistSummary | null {
    const p = this.playlists.find((x) => x.id === id);
    if (!p) return null;
    p.name = name;
    p.updatedAtMs = Date.now();
    return p;
  }

  playlistRemove(id: string): { deleted: boolean } {
    const before = this.playlists.length;
    this.playlists = this.playlists.filter((p) => p.id !== id);
    const deleted = this.playlists.length < before;
    if (deleted) this.playlistItems.delete(id);
    return { deleted };
  }

  playlistReorder(from: number, to: number): PlaylistSummary[] {
    if (from < 0 || from >= this.playlists.length) return this.playlists;
    const [moved] = this.playlists.splice(from, 1);
    if (moved) this.playlists.splice(Math.max(0, Math.min(to, this.playlists.length)), 0, moved);
    this.playlists.forEach((p, i) => (p.sortPosition = i));
    return this.playlists;
  }

  playlistAddTracks(id: string, trackIds: string[]): PlaylistAddResult {
    const p = this.playlists.find((x) => x.id === id);
    if (!p) throw new Error('E_NOT_FOUND');
    const current = this.playlistItems.get(id) ?? [];
    const known = new Set(current);
    // 去重语义与宿主一致：已在歌单里的算 skipped；首行插入（块保持入参顺序）
    const fresh = trackIds.filter((tid) => !known.has(tid));
    this.playlistItems.set(id, [...fresh, ...current]);
    const summary = this.syncPlaylist(id) ?? p;
    return { added: fresh.length, skipped: trackIds.length - fresh.length, summary };
  }

  playlistRemoveAt(id: string, position: number): PlaylistSummary | null {
    const ids = this.playlistItems.get(id);
    if (!ids) return this.playlistDetail(id);
    if (position < 0 || position >= ids.length) return this.playlistDetail(id);
    ids.splice(position, 1);
    return this.syncPlaylist(id);
  }

  playlistMove(id: string, from: number, to: number): PlaylistSummary | null {
    const ids = this.playlistItems.get(id);
    if (!ids) return this.playlistDetail(id);
    if (from < 0 || from >= ids.length) return this.playlistDetail(id);
    const [moved] = ids.splice(from, 1);
    // to 是"移动后应处的下标"：删掉 from 之后长度少一，所以上限是 length
    if (moved !== undefined) ids.splice(Math.max(0, Math.min(to, ids.length)), 0, moved);
    return this.syncPlaylist(id);
  }

  playlistClear(id: string): PlaylistSummary | null {
    if (!this.playlistItems.has(id)) return this.playlistDetail(id);
    this.playlistItems.set(id, []);
    return this.syncPlaylist(id);
  }

  /* m3u 导入导出 */

  /**
   * 预览不吃真文件：不传 `path` 就按"用户取消"回（浏览器没有系统文件选择器，
   * 与 `library_choose_root` 同语义）；传了就造一份**假导入结果**——真落一个
   * 歌单、真带一条未匹配项，让 UI 的结果弹层（N 匹配 / M 未匹配）有东西可渲染。
   * 假数据仅此一处，字段语义与真宿主一致。
   */
  playlistImport(path?: string): PlaylistImportResult {
    if (!path) return { playlist: null, matched: 0, duplicates: 0, unmatched: [] };
    const name = path.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, '') || '导入的歌单';
    const picked = this.tracks.slice(0, 3).map((t) => t.id);
    const summary = this.playlistCreate(name, picked);
    return {
      playlist: summary,
      matched: picked.length,
      duplicates: 0,
      unmatched: [{ line: 4, raw: 'D:/music/预览专用-未匹配.flac', reason: 'notFound' }],
    };
  }

  /**
   * 预览不写盘（浏览器沙箱里没有任意路径写权限），只回正确的形状让 UI 的
   * 成功提示/计数能验；`count` 取自当前歌单真实条数。
   */
  playlistExport(id: string, path: string): PlaylistExportResult {
    const count = this.playlistItems.get(id)?.length ?? 0;
    if (count === 0) throw new Error('歌单为空');
    return { path, count };
  }

  /* files：文件搬运（docs/84）——模拟进度帧与终态，验证弹窗的全生命周期 */

  /** jobId → 未触发的定时器句柄；cancel 按它掐掉还在路上的帧 */
  private transferTimers = new Map<string, ReturnType<typeof setTimeout>[]>();

  fileTransferStart(a: {
    scope: { kind: string; id?: string };
    targetDir: string;
    options?: { mode?: 'copy' | 'move'; includeLyrics?: boolean; namePolicy?: 'skip' | 'rename'; folder?: string };
  }): FileTransferStarted {
    if (this.transferTimers.size > 0) {
      throw { code: 'busy', message: 'another file transfer is running', detail: null, retryable: true };
    }
    const id = a.scope?.kind === 'playlist' ? (a.scope.id ?? '') : '';
    const planned = this.playlistItems.get(id)?.length ?? 0;
    if (planned === 0) throw new Error('歌单为空');
    const jobId = `mock-transfer-${Date.now()}`;
    const mode = a.options?.mode ?? 'copy';
    const timers: ReturnType<typeof setTimeout>[] = [];
    for (let i = 1; i <= planned; i++) {
      timers.push(
        setTimeout(() => {
          this.emitter.emit('files:progress', {
            jobId,
            done: i,
            total: planned,
            currentFile: `track-${String(i).padStart(3, '0')}.flac`,
          });
        }, 40 * i),
      );
    }
    timers.push(
      setTimeout(() => {
        this.transferTimers.delete(jobId);
        this.emitter.emit('files:done', {
          jobId,
          mode,
          targetDir: a.options?.folder ? `${a.targetDir}\\${a.options.folder}` : a.targetDir,
          transferred: planned,
          lrcTransferred: planned,
          renamed: [],
          skipped: [],
          cancelled: false,
          failures: [],
        });
      }, 40 * planned + 80),
    );
    this.transferTimers.set(jobId, timers);
    return { jobId, planned, folder: a.options?.folder ?? null };
  }

  fileTransferCancel(jobId: string): { cancelled: boolean } {
    const timers = this.transferTimers.get(jobId);
    if (!timers) return { cancelled: false };
    timers.forEach(clearTimeout);
    this.transferTimers.delete(jobId);
    this.emitter.emit('files:done', {
      jobId,
      mode: 'copy',
      targetDir: '',
      transferred: 0,
      lrcTransferred: 0,
      renamed: [],
      skipped: [],
      cancelled: true,
      failures: [],
    });
    return { cancelled: true };
  }

  fileTransferOpenTarget(_targetDir: string): RevealResult {
    void _targetDir;
    return { revealed: false, reason: '预览模式没有文件管理器' };
  }

  /**
   * 回收站删除（docs/85）的预览形状：mock 不真删 tracks（真删会破坏
   * 预览曲库的可重复性），回"全部成功"的汇总让吐司/流程可验；失败明细
   * 形态用 `?simulateFailure=1` 之类没有——需要验弹窗时手改这里即可。
   */
  fileDeleteTracks(trackIds: string[]): FileDeleteDone {
    void trackIds;
    return { deleted: trackIds.length, removed: trackIds.length, failures: [] };
  }

  /* lyrics / history */

  lyricsGet(_trackId: string): Lyrics {
    void _trackId;
    if (this.seed.lyrics) return this.seed.lyrics;
    return { found: false, lines: [], offsetMs: 0, synced: false, encoding: null };
  }

  historyStats(): HistoryStats {
    const played = this.tracks.filter((t) => t.playCount > 0);
    return {
      totalPlays: played.reduce((s, t) => s + t.playCount, 0),
      totalMs: played.reduce((s, t) => s + (t.durationMs ?? 0) * t.playCount, 0),
      completed: played.length,
      skipped: 0,
      firstPlayAtMs: played.length
        ? Math.min(...played.map((t) => t.lastPlayedAtMs ?? Number.POSITIVE_INFINITY))
        : null,
      lastPlayAtMs: played.length ? Math.max(...played.map((t) => t.lastPlayedAtMs ?? 0)) : null,
      topTracks: [...played]
        .sort((a, b) => b.playCount - a.playCount)
        .slice(0, 10)
        .map((t) => ({ id: t.id, title: t.title, artist: t.artist, playCount: t.playCount })),
    };
  }

  historyClear(): { cleared: boolean } {
    this.tracks = this.tracks.map((t) => ({ ...t, playCount: 0, lastPlayedAtMs: null }));
    return { cleared: true };
  }

  /* player */

  private emitPlayer(): void {
    this.playerState = { ...this.playerState, updatedAtMs: Date.now() };
    this.syncStateTimer();
    this.emitter.emit('player:state', this.playerState);
  }

  /** 播放状态变了就同步位置定时器的启停（所有命令都经 emitPlayer 出口） */
  private syncStateTimer(): void {
    if (this.playerState.status === 'playing' && this.stateTimer === null) {
      this.stateTimer = setInterval(() => this.tickPosition(), 100);
    } else if (this.playerState.status !== 'playing' && this.stateTimer !== null) {
      clearInterval(this.stateTimer);
      this.stateTimer = null;
    }
  }

  /**
   * 播放中的位置推进：暂停/空闲时定时器已清，不会走到这。
   *
   * 到曲尾按 repeat/shuffle 语义推进，对齐 actor——e2e 全跑 mock，这里若与
   * actor 语义漂移，整专辑连播、随机切歌、队列播完停止三条核心路径就无人
   * 覆盖。自动连播先落 playQueue（paused + 归零）
   * 再翻回 playing——同步块内连发两版状态，与真机"Eof → Load"的两拍一致。
   */
  private tickPosition(): void {
    const duration = this.playerState.durationMs;
    const position = this.playerState.positionMs + Math.round(100 * this.playerState.rate);
    if (duration == null || duration <= 0 || position < duration) {
      const secondBefore = Math.floor(this.playerState.positionMs / 1000);
      this.playerState = { ...this.playerState, positionMs: position, updatedAtMs: Date.now() };
      // 整秒才广播：10Hz 的内部推进不值得各层 rAF 都醒一次
      if (Math.floor(position / 1000) !== secondBefore) {
        this.emitter.emit('player:state', this.playerState);
      }
      return;
    }
    // 曲尾（直播无 duration，到不了这）
    if (this.playerState.repeat === 'one') {
      this.playerState = { ...this.playerState, positionMs: 0, updatedAtMs: Date.now() };
      return;
    }
    if (this.playerState.shuffle) {
      const n = this.queueIds.length;
      if (n <= 1) {
        this.playerState = { ...this.playerState, positionMs: 0, updatedAtMs: Date.now() };
        return;
      }
      // 随机挑一个非当前的下标：[0, n-1] 均匀采样后跳过当前
      let pick = Math.floor(Math.random() * (n - 1));
      const cur = this.playerState.index ?? 0;
      if (pick >= cur) pick += 1;
      this.playQueue(this.queueIds, pick);
      this.playerState = { ...this.playerState, status: 'playing' };
      this.emitPlayer();
      return;
    }
    const next = (this.playerState.index ?? 0) + 1;
    if (next < this.queueIds.length) {
      this.playQueue(this.queueIds, next);
      this.playerState = { ...this.playerState, status: 'playing' };
      this.emitPlayer();
    } else if (this.playerState.repeat === 'all') {
      this.playQueue(this.queueIds, 0);
      this.playerState = { ...this.playerState, status: 'playing' };
      this.emitPlayer();
    } else {
      // 队列播完（repeat=off）：停在最后一首结尾、转 paused
      this.playerState = { ...this.playerState, status: 'paused', positionMs: duration };
      this.emitPlayer();
    }
  }

  playerStateNow(): PlayerState {
    return this.playerState;
  }

  playerQueue(): QueueSnapshot {
    return {
      ids: this.queueIds,
      // QueueSnapshot 的 index/cursor 是 order 位置（number）；空队列时 ids
      // 本来就是空的，兜底 0 无观察者。
      index: this.playerState.index ?? 0,
      cursor: this.playerState.cursor ?? 0,
      // 临时项（直播/拖入的文件）不在曲库里，标题只能由快照自己带
      transient: this.queueTransient,
      version: this.playerState.queueVersion,
      tookMs: 0,
    };
  }

  private playQueue(ids: string[], startIndex: number): PlayerState {
    this.queueIds = ids;
    this.queueTransient = [];
    const current = this.tracks.find((t) => t.id === ids[startIndex]) ?? null;
    this.playerState = {
      ...this.playerState,
      queueLength: ids.length,
      queueVersion: this.playerState.queueVersion + 1,
      index: ids.length ? startIndex : null,
      cursor: ids.length ? startIndex : null,
      status: ids.length ? 'paused' : 'idle',
      current: current ? toRef(current) : null,
      durationMs: current?.durationMs ?? null,
      positionMs: 0,
      token: this.playerState.token + 1,
      error: null,
    };
    this.emitPlayer();
    return this.playerState;
  }

  playTracks(trackIds: string[], startIndex = 0): PlayerState {
    this.playQueue([...trackIds], startIndex);
    // 对齐 actor：QueueOp::ReplaceAll → instruct_load(true, 0)，点播即出声——
    // e2e 全跑 mock，这里必须与真机行为一致。
    return this.setPlayingIf(true);
  }

  playQuery(query: TrackQuery, startIndex = 0): PlayerState {
    const q = parseTrackQuery(query);
    const rows = this.sortForSource(this.filter(q), q);
    this.playQueue(rows.map((t) => t.id), startIndex);
    return this.setPlayingIf(true);
  }

  /** playQueue 落在 paused；命令级起播语义由调用方决定（见 actor.rs 各分支） */
  private setPlayingIf(autoplay: boolean): PlayerState {
    if (autoplay && this.playerState.status === 'paused' && this.playerState.index != null) {
      this.playerState = { ...this.playerState, status: 'playing' };
      this.emitPlayer();
    }
    return this.playerState;
  }

  toggle(): PlayerState {
    if (this.playerState.status === 'playing') {
      // 直播：暂停 = 断开连接，位置归零（与 `actor.rs` 的 Stream 分支一致）
      const disconnecting = this.playerState.source === 'stream';
      this.playerState = {
        ...this.playerState,
        status: 'paused',
        positionMs: disconnecting ? 0 : this.playerState.positionMs,
      };
    } else if (this.playerState.status === 'paused') {
      this.playerState = { ...this.playerState, status: 'playing' };
    }
    this.emitPlayer();
    return this.playerState;
  }

  next(): PlayerState {
    return this.step(1);
  }

  prev(): PlayerState {
    return this.step(-1);
  }

  private step(delta: number): PlayerState {
    if (!this.queueIds.length) return this.playerState;
    // 对齐 actor 的 Next/Prev：暂停中切曲保持暂停，播放中切曲保持播放
    // （"暂停中点下一首应保持暂停（主流播放器行为）"——actor.rs 同注释）
    const wasPlaying = this.playerState.status === 'playing';
    // index 现在是 number | null（空队列=null）；走到这 queueIds 非空，
    // 但防御式兜底 0，别让 null 参与算术得 NaN。
    let next = (this.playerState.index ?? 0) + delta;
    if (next < 0) next = 0;
    if (next >= this.queueIds.length) {
      next = this.playerState.repeat === 'all' ? 0 : this.queueIds.length - 1;
    }
    this.playQueue(this.queueIds, next);
    return this.setPlayingIf(wasPlaying);
  }

  seek(positionMs: number): PlayerState {
    this.playerState = { ...this.playerState, positionMs: Math.max(0, positionMs) };
    this.emitPlayer();
    return this.playerState;
  }

  setVolume(volume: number): PlayerState {
    this.playerState = { ...this.playerState, volume: Math.min(1, Math.max(0, volume)) };
    this.emitPlayer();
    return this.playerState;
  }

  toggleMute(): PlayerState {
    this.playerState = { ...this.playerState, muted: !this.playerState.muted };
    this.emitPlayer();
    return this.playerState;
  }

  setRate(rate: number): PlayerState {
    this.playerState = { ...this.playerState, rate };
    this.emitPlayer();
    return this.playerState;
  }

  setRepeat(repeat: PlayerState['repeat']): PlayerState {
    this.playerState = { ...this.playerState, repeat };
    this.emitPlayer();
    return this.playerState;
  }

  setShuffle(shuffle: boolean): PlayerState {
    this.playerState = { ...this.playerState, shuffle };
    this.emitPlayer();
    return this.playerState;
  }

  enqueue(trackIds: string[], options?: QueueInsertMode): PlayerState {
    if (options?.mode === 'next' && this.playerState.index != null) {
      this.queueIds.splice(this.playerState.index + 1, 0, ...trackIds);
    } else {
      this.queueIds.push(...trackIds);
    }
    this.playerState = {
      ...this.playerState,
      queueLength: this.queueIds.length,
      queueVersion: this.playerState.queueVersion + 1,
    };
    this.emitPlayer();
    return this.playerState;
  }

  insertNext(trackId: string): PlayerState {
    return this.enqueue([trackId], { mode: 'next' });
  }

  removeAt(index: number): PlayerState {
    this.queueIds.splice(index, 1);
    const cur = this.playerState.index;
    this.playerState = {
      ...this.playerState,
      queueLength: this.queueIds.length,
      queueVersion: this.playerState.queueVersion + 1,
      // 删掉当前之前的行 → 当前下标左移一格；删后队列空则 null
      index:
        cur == null
          ? null
          : this.queueIds.length === 0
            ? null
            : index < cur
              ? Math.max(0, cur - 1)
              : Math.min(cur, this.queueIds.length - 1),
    };
    this.emitPlayer();
    return this.playerState;
  }

  move(from: number, to: number): PlayerState {
    const [moved] = this.queueIds.splice(from, 1);
    if (moved) this.queueIds.splice(to, 0, moved);
    this.playerState = { ...this.playerState, queueVersion: this.playerState.queueVersion + 1 };
    this.emitPlayer();
    return this.playerState;
  }

  clear(): PlayerState {
    this.queueIds = [];
    this.queueTransient = [];
    this.playerState = {
      ...this.playerState,
      queueLength: 0,
      queueVersion: this.playerState.queueVersion + 1,
      index: null,
      cursor: null,
      status: 'idle',
      current: null,
    };
    this.emitPlayer();
    return this.playerState;
  }

  /* 直播 / 拖放 */

  /**
   * 拖入条目的分类（预览版）。
   *
   * 真机是宿主读文件头 + 扩展名（`src-tauri/src/drop.rs`，6 条单测钉着
   * "`.m3u` 按内容分流"这类判断）。预览里**读不到文件内容**，只能按扩展名
   * 猜——故意保持"猜"的粗糙度：这条路径在预览里要验的是 UI 的反应
   * （吐司文案、跳过清单、进不进队列），分类精度归 Rust 单测管。
   */
  classifyPaths(paths: string[]): DroppedItem[] {
    return paths.map((path) => {
      const label = path.split(/[\\/]/).pop() || path;
      const ext = label.includes('.') ? (label.split('.').pop() ?? '').toLowerCase() : '';

      // 没有扩展名 = 当文件夹（真机上 `is_dir()` 说了算）
      if (!ext) return { path, kind: 'directory' as const, note: '文件夹', label };

      if (ext === 'm3u8') return { path, kind: 'hlsPlaylist' as const, note: 'HLS 清单', label };
      if (ext === 'm3u') return { path, kind: 'playlist' as const, note: 'm3u 歌单', label };
      if (['mp3', 'flac', 'wav', 'ogg', 'oga', 'm4a', 'aac', 'aiff', 'aif'].includes(ext)) {
        return { path, kind: 'audio' as const, note: '', label };
      }
      // 认识但解不了的要报格式名，不能笼统说"不支持"
      const named: Record<string, string> = {
        wma: 'WMA 不支持',
        opus: 'Opus 不支持',
        ape: 'APE 不支持',
        wv: 'WavPack 不支持',
        dsf: 'DSD 不支持',
        dff: 'DSD 不支持',
      };
      return {
        path,
        kind: 'unsupported' as const,
        note: named[ext] ?? '不支持的格式',
        label,
      };
    });
  }

  /**
   * 拖入一批文件：替换队列并播第一项。
   *
   * 预览里只认两种结局：**音频直接开播**、其余全进 `skipped`。`.m3u` 展开是
   * 宿主的读盘活，浏览器里没有那份文件，一律报跳过——比假装展开成功诚实。
   */
  openPaths(paths: string[]): OpenPathsReceipt {
    const items = this.classifyPaths(paths);
    const playable = items.filter((it) => it.kind === 'audio' || it.kind === 'hlsPlaylist');
    const skipped = items
      .filter((it) => !playable.includes(it))
      .map((it) => `${it.label}：${it.note || '无法识别'}`);

    const first = playable[0];
    if (first) {
      if (first.kind === 'hlsPlaylist') {
        this.playStream(`file:///${first.path.replace(/\\/g, '/')}`, first.label);
      } else {
        // 预览的曲库是内存假数据，拖进来的路径查不到行：借第一首曲目的元数据
        // 顶替，让"播放条出现时长/可拖"这条 UI 路径走得通
        const stand = this.tracks[0];
        if (stand) this.playTracks([stand.id], 0);
      }
    }
    return { opened: playable.length, skipped };
  }

  /** 打开一个 HLS 地址（直播页的地址框 / 拖入的 m3u8） */
  liveOpen(url: string, title?: string): PlayerState {
    const clean = url.trim();
    if (!clean) return this.playerState;
    const name = title?.trim() || defaultStreamTitle(clean);
    return this.playStream(clean, name);
  }

  /** 「打开文件…」：浏览器没有系统对话框，回一个假清单让 UI 路径走通 */
  livePickPlaylist(): string {
    return 'D:\\MUSIC_Player\\test-music\\live.m3u8';
  }

  /**
   * 直播流的播放状态。
   *
   * 三处必须和 Rust 侧对齐，否则预览会"看起来对、真机不对"：
   * - `durationMs = null`（直播没有总时长，播放条据三态切 LIVE 徽章）；
   * - `source = 'stream'`（唯一读这个字段的地方是播放条）；
   * - `current.id` 带 `stream:` 前缀，且 `audio = null`（临时项没有曲库元数据）。
   */
  private playStream(url: string, title: string): PlayerState {
    const ref: TrackRef = {
      id: `stream:${url}`,
      title,
      artist: null,
      album: null,
      artistId: null,
      albumId: null,
      durationMs: null,
      artworkId: null,
      gainDb: null,
      audio: null,
    };
    this.queueIds = [ref.id];
    this.queueTransient = [ref];
    this.playerState = {
      ...this.playerState,
      queueLength: 1,
      queueVersion: this.playerState.queueVersion + 1,
      index: 0,
      cursor: 0,
      status: 'playing',
      source: 'stream',
      current: ref,
      durationMs: null,
      positionMs: 0,
      token: this.playerState.token + 1,
      error: null,
    };
    this.emitPlayer();
    return this.playerState;
  }

  /* app */

  get initialLook(): { theme: ThemeMode } {
    return this.look;
  }

  appInfo(): { dataDir: string } {
    return {
      dataDir: '（浏览器预览：localStorage）',
    };
  }

  getUiState(): UiState {
    return this.uiState;
  }

  setUiState(state: UiState): void {
    // 整体覆盖，不合并 —— 与真后端（setting_set 整键覆盖）同语义。合并的话
    // 旧 UiState 文件里的退役字段（libraryDetail/view）会永远洗不掉（e2e 实测）。
    this.uiState = state;
    if (!this.seed.uiState) saveJson('aiya.uiState', state);
  }

  getSettings(): AppSettings {
    return this.settings;
  }

  setSettings(settings: AppSettings): AppSettings {
    this.settings = settings;
    if (!this.seed.settings) saveJson('aiya.settings', settings);
    const look = { theme: settings.theme };
    this.look = look;
    if (!this.seed.settings) saveJson('aiya.look', look);
    return this.settings;
  }

  /**
   * 频谱假帧：正弦叠加，形状像个会跳的频谱但**不来自音频**（预览不出声）。
   * 30fps，48 带，0–255 —— 与 `spectrum:frame` 的契约一致。
   */
  setSpectrum(on: boolean): { enabled: boolean } {
    if (on && this.spectrumTimer === null) {
      let tick = 0;
      this.spectrumTimer = setInterval(() => {
        tick += 1;
        const bands = new Array<number>(48);
        for (let i = 0; i < 48; i += 1) {
          const shape = Math.exp(-i / 18);
          const wave = 0.5 + 0.5 * Math.sin(tick / 6 + i / 5);
          const jitter = 0.5 + 0.5 * Math.sin(tick / 2.3 + i);
          bands[i] = Math.round(255 * Math.min(1, shape * (0.35 + 0.65 * wave * jitter)));
        }
        this.emitter.emit('spectrum:frame', bands);
      }, 33);
    } else if (!on && this.spectrumTimer !== null) {
      clearInterval(this.spectrumTimer);
      this.spectrumTimer = null;
    }
    return { enabled: on };
  }

  /**
   * EQ（协议 v6）：与真后端同语义——clamp 后存 localStorage 并原样返回生效值。
   * 预览不出声，滤波本身无从演示；这里保住的是"发出去的值和回读的值一致"。
   */
  setEq(eq: EqSettings): EqSettings {
    const LIMIT = 12;
    const applied: EqSettings = {
      enabled: eq.enabled,
      bassDb: Math.max(-LIMIT, Math.min(LIMIT, eq.bassDb)),
      trebleDb: Math.max(-LIMIT, Math.min(LIMIT, eq.trebleDb)),
      pregain: Math.max(-LIMIT, Math.min(LIMIT, eq.pregain)),
      bands: eq.bands.map((b) => Math.max(-LIMIT, Math.min(LIMIT, b))),
    };
    saveJson('aiya.eq', applied);
    return applied;
  }

  getEq(): EqSettings {
    // 旧 localStorage 行可能没有 bassDb/trebleDb，兜底 0
    const v = loadJson('aiya.eq', {
      enabled: false,
      bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
      bassDb: 0,
      trebleDb: 0,
      pregain: 0,
    });
    return { ...v, bassDb: v.bassDb ?? 0, trebleDb: v.trebleDb ?? 0 };
  }

  diagnostics(): Diagnostics {
    return {
      version: '0.5.0',
      dataDir: '（浏览器预览：localStorage）',
      recentErrors: [],
    };
  }

  /* 查询实现 */

  private filter(q: TrackQueryParsed): TrackRow[] {
    const needle = q.search?.trim().toLowerCase();
    return this.tracks.filter((t) => {
      if (needle) {
        const hay = `${t.title}\n${t.artist ?? ''}\n${t.album ?? ''}`.toLowerCase();
        if (!hay.includes(needle)) return false;
      }
      if (q.artistId && t.artistId !== q.artistId) return false;
      if (q.albumId && t.albumId !== q.albumId) return false;
      // 时间筛选：语义与 Rust repo.rs 逐字对齐
      // from 含、to 开区间，毫秒比较
      if (q.addedFromMs !== undefined && t.addedAtMs < q.addedFromMs) return false;
      if (q.addedToMs !== undefined && t.addedAtMs >= q.addedToMs) return false;
      // 筛选器临时条件（与动态歌单同键，语义对齐 smart.rs build_clause）：
      // 文本走 norm 后 =/LIKE，数字直接比较；artist/album 用子串
      for (const c of q.conds ?? []) {
        const norm = (s: string) => s.trim().toLowerCase();
        if (c.field === 'genre' || c.field === 'artist' || c.field === 'album') {
          const hay =
            c.field === 'genre' ? (t.genre ?? '') : c.field === 'artist' ? (t.artist ?? '') : (t.album ?? '');
          const h = hay.toLowerCase();
          const v = norm(String(c.value));
          if (c.op === 'eq' && h !== v) return false;
          if (c.op === 'contains' && !h.includes(v)) return false;
        } else {
          const v = Number(c.value);
          const n = c.field === 'year' ? t.year : t.playCount;
          if (c.op === 'eq' && n !== v) return false;
          if (c.op === 'gte' && (n ?? Number.NaN) < v) return false;
          if (c.op === 'lte' && (n ?? Number.NaN) > v) return false;
        }
      }
      return true;
    });
  }

  private sortForSource(rows: TrackRow[], q: TrackQueryParsed): TrackRow[] {
    const dir = q.direction === 'desc' ? -1 : 1;
    /** 文本键取 localeCompare 的符号再乘方向，数值键直接相减乘方向；id 恒升序保稳定 */
    const cmp = (a: TrackRow, b: TrackRow): number => {
      const tie = a.id.localeCompare(b.id);
      switch (q.sort) {
        case 'added':
          return (a.addedAtMs - b.addedAtMs) * dir || tie;
        case 'artist':
          return Math.sign((a.artist ?? '').localeCompare(b.artist ?? '', 'zh')) * dir || tie;
        case 'album':
          return Math.sign((a.album ?? '').localeCompare(b.album ?? '', 'zh')) * dir || tie;
        case 'title':
        default:
          return Math.sign(a.title.localeCompare(b.title, 'zh')) * dir || tie;
      }
    };

    const source = q.source;
    if (source.kind === 'recent') {
      // 方向跟随查询（曲库 tab 二次点击翻转，与 repo.rs join_and_order 同口径）；
      // id 恒升序保稳定
      const d = q.direction === 'desc' ? -1 : 1;
      return [...rows]
        .filter((t) => t.lastPlayedAtMs !== null)
        .sort(
          (a, b) =>
            d * ((a.lastPlayedAtMs ?? 0) - (b.lastPlayedAtMs ?? 0)) || a.id.localeCompare(b.id),
        );
    }
    if (source.kind === 'mostPlayed') {
      // 与 Rust repo.rs join_and_order 逐字对齐：次数 desc → 最近播放 desc → id。
      // 推荐页 top-15 的第 15 名争夺战里，并列次数下"最近还在听"的留下
      return [...rows]
        .filter((t) => t.playCount > 0)
        .sort(
          (a, b) =>
            b.playCount - a.playCount ||
            (b.lastPlayedAtMs ?? 0) - (a.lastPlayedAtMs ?? 0) ||
            a.id.localeCompare(b.id),
        );
    }
    if (source.kind === 'playlist') {
      const byId = new Map(rows.map(row => [row.id, row]));
      return (this.playlistItems.get(source.playlistId) ?? []).flatMap(id => {
        const row = byId.get(id);
        return row ? [row] : [];
      });
    }
    return [...rows].sort(cmp);
  }
}
