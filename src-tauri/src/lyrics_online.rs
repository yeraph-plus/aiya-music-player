//! 在线歌词获取（docs/81）：三层获取顺序的第三层。
//!
//! 源优先级：**网易云**（主力，中文覆盖最高、tlyric 翻译独有）→ **LRCLIB**
//! （公开承诺 API，合规兜底）→ **酷狗**（简体补源，三步链 lrc 明文免解密）。
//!
//! 本层只做"搜索 → 匹配 → 取词"，不做缓存与状态管理：
//! - `Ok(Some(text))` = 拿到 lrc 全文（调用方落缓存并解析）；
//! - `Ok(None)` = 各源都答了且确认无匹配（调用方回空，UI 可负缓存）；
//! - `Err` = 网络层失败（调用方折算成 Io 错误，UI 不负缓存，允许下次重试）。
//!   只要有一个源是传输层失败（含 429 冷却中）就报 Err——宁可多试一次，
//!   不能把"没连上"钉成"确认没有"。
//!
//! 429 是最小兜底（docs/83）：被限流的源记 60s 冷却，冷却期内直接跳过让
//! 其他源顶上，不做指数退避（换曲频率下没必要）。响应体流式截断读入，
//! 不再"整读后查大小"。
//!
//! 匹配是纯函数（`pick` / `norm_key`），带单测；HTTP 部分不做网络单测
//! （CI 无外网语义），接口参数依据 docs/81 §3 的 2026-12-30 真机实测。

use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::Value;
use ureq::{Agent, AgentBuilder};

/// 自报身份（LRCLIB 官方要求礼貌 UA；网易不校验）。
const USER_AGENT: &str = concat!(
    "AIYAMusic/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/yeraph-plus/aiya-music-player)"
);

/// 单请求整体超时（含连接）。三源顺序降级最坏 3 次请求 ×2（搜索+取词），
/// 换曲瞬间歌词面板在 loading 态——宁可取词快失败，不让用户等 20 秒。
/// 只设总超时：AgentBuilder 的 timeout_connect 在 ureq 2.10+ 已弃用
/// （clippy -D warnings 门禁），且总超时已覆盖连接阶段。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);

/// 搜索候选数。网易云对 "artist title" 的排序里封面版常占前排
/// （docs/81 实测），10 条配合时长闸与艺人加分足够筛出官方版。
const SEARCH_LIMIT: usize = 10;

/// 时长匹配容差（毫秒）。四源时长都来自各自库的标签，±3s 是
/// docs/81 §5 拍板的口径。
const DURATION_TOLERANCE_MS: i64 = 3000;

/// 单次获取上限。与 `aiya_data::lyrics::MAX_LRC_BYTES`（2 MiB）同一量级：
/// 超大的"歌词"必是垃圾响应，收下只会污染缓存目录。
const MAX_FETCH_BYTES: usize = 2 * 1024 * 1024;

/// 429 冷却时长。源级：被限流的源 60s 内跳过，其他源顶上；冷却期内该源
/// 按传输失败计（UI 不负缓存，冷却过后切曲自然恢复）。
const RATE_LIMIT_COOLDOWN_MS: u64 = 60_000;

/// 各源的 429 冷却截止（unix ms）。进程内原子量即可：歌词获取都在
/// spawn_blocking 线程上跑，冷却跨请求存活，随进程重启自然清零。
static NETEASE_429_UNTIL: AtomicU64 = AtomicU64::new(0);
static LRCLIB_429_UNTIL: AtomicU64 = AtomicU64::new(0);
static KUGOU_429_UNTIL: AtomicU64 = AtomicU64::new(0);

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 源是否在 429 冷却期内。
fn rate_limited(until: &AtomicU64) -> bool {
    now_unix_ms() < until.load(Ordering::Relaxed)
}

/// 记一次 429：源进入冷却。
fn mark_rate_limited(until: &AtomicU64) {
    until.store(
        now_unix_ms().saturating_add(RATE_LIMIT_COOLDOWN_MS),
        Ordering::Relaxed,
    );
}

/// 宿主从 tracks JOIN 出来的匹配素材（docs/81 §5）。
pub(crate) struct TrackMeta {
    pub(crate) title: String,
    /// 艺人展示名（tracks 无艺人时为空串）
    pub(crate) artist: String,
    /// 专辑展示名（可空；本层仅用于调试日志，不参与匹配）
    pub(crate) album: String,
    pub(crate) duration_ms: Option<i64>,
}

/// 统一的候选形状：两个源都归到这里再过 `pick`。
struct Candidate {
    name: String,
    artist: String,
    duration_ms: Option<i64>,
    /// 网易云 = song id（再发一次取词请求）；LRCLIB = lrc 全文（即取即用）；
    /// 酷狗 = 搜索返回的文件 hash（再走 krcs 两步）
    payload: String,
}

/// 在线获取入口。
pub(crate) fn fetch(meta: &TrackMeta) -> Result<Option<String>, String> {
    tracing::debug!(
        title = %meta.title,
        artist = %meta.artist,
        album = %meta.album,
        duration_ms = ?meta.duration_ms,
        "在线歌词获取开始"
    );
    // Agent 每次现建：换曲频率下构造成本可忽略（hls.rs 注释同款结论），
    // 不引入全局状态
    let agent = AgentBuilder::new().timeout(REQUEST_TIMEOUT).build();

    let mut transport_errors: Vec<String> = Vec::new();
    if rate_limited(&NETEASE_429_UNTIL) {
        transport_errors.push("netease: 429 冷却中".into());
    } else {
        match netease(&agent, meta) {
            Ok(Some(text)) => return Ok(Some(text)),
            Ok(None) => {}
            Err(e) => transport_errors.push(format!("netease: {e}")),
        }
    }
    if rate_limited(&LRCLIB_429_UNTIL) {
        transport_errors.push("lrclib: 429 冷却中".into());
    } else {
        match lrclib(&agent, meta) {
            Ok(Some(text)) => return Ok(Some(text)),
            Ok(None) => {}
            Err(e) => transport_errors.push(format!("lrclib: {e}")),
        }
    }
    if rate_limited(&KUGOU_429_UNTIL) {
        transport_errors.push("kugou: 429 冷却中".into());
    } else {
        match kugou(&agent, meta) {
            Ok(Some(text)) => return Ok(Some(text)),
            Ok(None) => {}
            Err(e) => transport_errors.push(format!("kugou: {e}")),
        }
    }
    if transport_errors.is_empty() {
        Ok(None)
    } else {
        Err(transport_errors.join("; "))
    }
}

/* ---- 网易云（docs/81 §3-1）---- */

/// 搜索：POST /api/search/get/web（GET 同端点排序更差，实测官方版不在前排）。
/// 取词：GET /api/song/lyric —— 裸 GET 即通，lrc.lyric 为标准 lrc 文本。
fn netease(agent: &Agent, meta: &TrackMeta) -> Result<Option<String>, String> {
    let keyword = if meta.artist.is_empty() {
        meta.title.clone()
    } else {
        format!("{} {}", meta.artist, meta.title)
    };
    let form = format!(
        "s={}&type=1&offset=0&limit={SEARCH_LIMIT}",
        form_encode(&keyword)
    );
    let body = http_text(
        &NETEASE_429_UNTIL,
        agent
            .post("https://music.163.com/api/search/get/web")
            .set("Referer", "https://music.163.com")
            .set(
                "Content-Type",
                "application/x-www-form-urlencoded; charset=UTF-8",
            )
            .send_string(&form),
    )?;
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("search json: {e}"))?;
    let songs = v
        .pointer("/result/songs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let candidates: Vec<Candidate> = songs
        .iter()
        .filter_map(|s| {
            let payload = s.get("id")?.as_i64()?.to_string();
            let name = s.get("name")?.as_str()?.to_string();
            let artist = s
                .pointer("/artists/0/name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            // duration=0 是"未知时长"（网易对部分条目这么报），不能进 ±3s 闸，
            // 否则官方曲被硬淘汰 → Ok(empty) → UI 负缓存把有的词钉成没有
            let duration_ms = s.get("duration").and_then(Value::as_i64).filter(|d| *d > 0);
            Some(Candidate {
                name,
                artist,
                duration_ms,
                payload,
            })
        })
        .collect();
    let Some(best) = pick(&candidates, meta) else {
        return Ok(None);
    };
    let id = &best.payload;
    let body = http_text(
        &NETEASE_429_UNTIL,
        agent
            .get(&format!(
                "https://music.163.com/api/song/lyric?id={id}&lv=-1&kv=-1&tv=-1"
            ))
            .call(),
    )?;
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("lyric json: {e}"))?;
    let text = v
        .pointer("/lrc/lyric")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if text.trim().is_empty() {
        // 有曲目没歌词（纯音乐登记）→ 按"确认无匹配"处理，不落缓存
        return Ok(None);
    }
    // tlyric 双语合并（docs/81 §3-1：网易独有）：同时间戳译文行紧跟原文行。
    // 合并发生在缓存写入之前——缓存里就是双语 lrc，UI 解析零改动。
    let tlyric = v
        .pointer("/tlyric/lyric")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let merged = merge_translation(text, tlyric);
    if merged.len() > MAX_FETCH_BYTES {
        Err(format!("lyric too large: {} bytes", merged.len()))
    } else {
        Ok(Some(merged))
    }
}

/* ---- LRCLIB（docs/81 §3-4）---- */

/// 搜索：GET /api/search（track_name + artist_name）。返回数组项自带
/// syncedLyrics / plainLyrics 全文，即取即用不走第二步。中文多为繁体
/// 是已知折扣（docs/81 §4），定位兜底源。
fn lrclib(agent: &Agent, meta: &TrackMeta) -> Result<Option<String>, String> {
    let mut url = format!(
        "https://lrclib.net/api/search?track_name={}",
        form_encode(&meta.title)
    );
    if !meta.artist.is_empty() {
        url.push_str(&format!("&artist_name={}", form_encode(&meta.artist)));
    }
    let body = http_text(
        &LRCLIB_429_UNTIL,
        agent.get(&url).set("User-Agent", USER_AGENT).call(),
    )?;
    let items: Vec<Value> = serde_json::from_str(&body).map_err(|e| format!("search json: {e}"))?;
    let candidates: Vec<Candidate> = items
        .iter()
        .filter_map(|it| {
            // synced 优先；没有时间轴退纯文本（parse_lrc 两态都认）
            let payload = it
                .get("syncedLyrics")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    it.get("plainLyrics")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                })?
                .to_string();
            let name = it.get("trackName")?.as_str()?.to_string();
            let artist = it
                .get("artistName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            // LRCLIB 的 duration 是秒
            let duration_ms = it
                .get("duration")
                .and_then(Value::as_f64)
                .filter(|d| *d > 0.0)
                .map(|d| (d * 1000.0) as i64);
            Some(Candidate {
                name,
                artist,
                duration_ms,
                payload,
            })
        })
        .collect();
    let Some(best) = pick(&candidates, meta) else {
        return Ok(None);
    };
    if best.payload.len() > MAX_FETCH_BYTES {
        return Err(format!("lyric too large: {} bytes", best.payload.len()));
    }
    Ok(Some(best.payload.clone()))
}

/* ---- 酷狗（docs/81 §3-2，2026-12-30 真机复测）---- */

/// 三步链：① mobilecdn 搜索拿 hash（duration 是**秒**）→ ② krcs 搜索拿
/// id + accesskey（7200s 时效，即取即用不缓存）→ ③ download 拿 base64 的
/// lrc 明文（fmt=lrc，不碰加密 krc）。candidates 在 krcs 响应**顶层**，
/// 不在 data 下（docs/81 原记有误，实测纠正）。全链明文 http。
fn kugou(agent: &Agent, meta: &TrackMeta) -> Result<Option<String>, String> {
    let keyword = if meta.artist.is_empty() {
        meta.title.clone()
    } else {
        format!("{} {}", meta.artist, meta.title)
    };
    // ① 搜索
    let body = http_text(
        &KUGOU_429_UNTIL,
        agent.get(&format!(
            "http://mobilecdn.kugou.com/api/v3/search/song?format=json&keyword={}&page=1&pagesize={SEARCH_LIMIT}",
            form_encode(&keyword)
        ))
        .call(),
    )?;
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("search json: {e}"))?;
    let info = v
        .pointer("/data/info")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let candidates: Vec<Candidate> = info
        .iter()
        .filter_map(|s| {
            let payload = s.get("hash")?.as_str()?.to_string();
            let name = s.get("songname")?.as_str()?.to_string();
            let artist = s
                .get("singername")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            // 时长是秒；0/缺省按未知处理（同网易云 duration=0 口径）
            let duration_ms = s
                .get("duration")
                .and_then(Value::as_i64)
                .filter(|d| *d > 0)
                .map(|d| d * 1000);
            Some(Candidate {
                name,
                artist,
                duration_ms,
                payload,
            })
        })
        .collect();
    let Some(best) = pick(&candidates, meta) else {
        return Ok(None);
    };
    // hash 是小写十六进制，只放行这种形状（防响应异常值进 URL）
    let hash = &best.payload;
    if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("unexpected hash shape: {hash}"));
    }
    // ② 取词候选（keyword 需要重发：krcs 以 hash+duration 检索官方候选）
    let dur_ms = meta.duration_ms.unwrap_or(0);
    let body = http_text(
        &KUGOU_429_UNTIL,
        agent
            .get(&format!(
                "http://krcs.kugou.com/search?ver=1&man=yes&client=mobi&keyword={}&duration={dur_ms}&hash={hash}",
                form_encode(&keyword)
            ))
            .call(),
    )?;
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("krcs json: {e}"))?;
    // candidates[0]：krcs 已按 hash + duration 检索，官方推荐项排首（实测）
    let c = v
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .ok_or("no krcs candidate")?;
    let id = c.get("id").and_then(Value::as_str).unwrap_or_default();
    let accesskey = c
        .get("accesskey")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if id.is_empty() || accesskey.is_empty() {
        return Err("krcs candidate missing id/accesskey".into());
    }
    // id 与 accesskey 都是纯字母数字（实测形状）；做同样的形状闸
    let url_safe = id.chars().all(|c| c.is_ascii_alphanumeric())
        && accesskey.chars().all(|c| c.is_ascii_alphanumeric());
    if !url_safe {
        return Err("krcs id/accesskey unexpected shape".into());
    }
    // ③ 下载
    let body = http_text(
        &KUGOU_429_UNTIL,
        agent
            .get(&format!(
                "http://lyrics.kugou.com/download?ver=1&client=pc&id={id}&accesskey={accesskey}&fmt=lrc&charset=utf8"
            ))
            .call(),
    )?;
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("download json: {e}"))?;
    let content = v.get("content").and_then(Value::as_str).unwrap_or_default();
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(content.as_bytes())
        .map_err(|e| format!("lrc base64: {e}"))?;
    let text = String::from_utf8_lossy(&bytes);
    if text.trim().is_empty() {
        return Ok(None);
    }
    if text.len() > MAX_FETCH_BYTES {
        return Err(format!("lyric too large: {} bytes", text.len()));
    }
    Ok(Some(text.into_owned()))
}

/* ---- 双语合并（网易云 tlyric，docs/83）---- */

/// 把 tlyric 逐行合并进 lrc：同时间戳的译文行紧跟原文行。解析器对同时间
/// 稳定排序（保持文件序），原文/译文在面板里自然相邻，UI 零改动。
/// 规则：译文缺行不补；一行多时间戳逐个配对；元数据行（[ti:] 等）原样
/// 保留不配对；tlyric 为空或没有可配对行时原样返回。
fn merge_translation(lrc: &str, tlyric: &str) -> String {
    if tlyric.trim().is_empty() {
        return lrc.to_string();
    }
    // 译文按时间戳建表：同戳多行取首条（tlyric 实际不会重复）
    let mut trans: Vec<(i64, &str)> = Vec::new();
    for line in tlyric.lines() {
        if let Some((ms, text)) = split_timestamp_line(line) {
            if !text.trim().is_empty() && !trans.iter().any(|(m, _)| *m == ms) {
                trans.push((ms, text));
            }
        }
    }
    if trans.is_empty() {
        return lrc.to_string();
    }
    let mut out = String::with_capacity(lrc.len() + tlyric.len());
    for line in lrc.lines() {
        out.push_str(line);
        out.push('\n');
        // 原文行的每个时间戳各自配一条译文（多时间戳展开语义与解析器一致）
        for (bracket, ms) in line_brackets(line) {
            if let Some((_, text)) = trans.iter().find(|(m, _)| *m == ms) {
                out.push_str(bracket);
                out.push_str(text);
                out.push('\n');
            }
        }
    }
    out
}

/// 拆一行"[ts1][ts2]文本"：返回（首个时间戳毫秒，正文）。正文空或无
/// 合法时间戳返回 None。元数据标签（[ti:xxx]）首段非数字，自然不匹配。
fn split_timestamp_line(line: &str) -> Option<(i64, &str)> {
    let brackets = line_brackets(line);
    let (_, ms) = brackets.first()?;
    let consumed: usize = brackets.iter().map(|(b, _)| b.len()).sum();
    Some((*ms, &line[consumed..]))
}

/// 收集行首连续的方括号组，返回（原文方括号串，时间戳毫秒）。遇到非
/// 时间戳标签（[ti:]、[offset:]）或无方括号即停。
fn line_brackets(line: &str) -> Vec<(&str, i64)> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(end) = rest.find(']') {
        if !rest.starts_with('[') {
            break;
        }
        let inner = &rest[1..end];
        if inner.is_empty() || !inner.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            break;
        }
        match lrc_time_ms(inner) {
            Some(ms) => {
                let whole = &rest[..end + 1];
                out.push((whole, ms));
                rest = &rest[end + 1..];
            }
            None => break,
        }
    }
    out
}

/// 解析单个时间戳（不带方括号）：`mm:ss` / `mm:ss.xx` / `mm:ss.xxx`，
/// 厘秒两位右补成毫秒；三位以上截断。解析不出返回 None。
fn lrc_time_ms(ts: &str) -> Option<i64> {
    let (mm, rest) = ts.split_once(':')?;
    let (ss, frac) = match rest.split_once('.') {
        Some((s, f)) => (s, f),
        None => (rest, ""),
    };
    let mm: i64 = mm.trim().parse().ok()?;
    let ss: i64 = ss.trim().parse().ok()?;
    if mm < 0 || !(0..60).contains(&ss) {
        return None;
    }
    let frac_ms: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 100,
        2 => frac.parse::<i64>().ok()? * 10,
        _ => frac[..3].parse::<i64>().ok()?,
    };
    Some(mm * 60_000 + ss * 1000 + frac_ms)
}

/* ---- 公共小件 ---- */

/// 响应体读成字符串。流式截断：`into_reader().take(MAX+1)` 边读边限，
/// 异常超大响应在读入途中就断掉，不再"整读后查大小"（旧做法会先把
/// 垃圾响应整个收进内存）。429 单独识别并给所属源记冷却。
fn http_text(
    cooldown: &AtomicU64,
    result: Result<ureq::Response, ureq::Error>,
) -> Result<String, String> {
    let resp = match result {
        Ok(r) => r,
        Err(ureq::Error::Status(429, _)) => {
            mark_rate_limited(cooldown);
            return Err("rate limited (429)".into());
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut reader = resp.into_reader().take((MAX_FETCH_BYTES + 1) as u64);
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() > MAX_FETCH_BYTES {
        return Err(format!("response too large: {} bytes", buf.len()));
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// 表单/查询参数的百分号编码。NON_ALPHANUMERIC 粗但够用：中文全转义
/// 不会歧义，两个接收方（网易表单、LRCLIB 查询串）都吃 %20。
fn form_encode(s: &str) -> String {
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

/// 匹配择优。规则（docs/81 §5）：
/// - 名称闸：归一化后相等，或任一侧包含另一侧（短边 ≥2 字符，防单字误配）；
/// - 时长闸：双方时长都已知时 |diff| ≤ 3000ms，硬性淘汰；
/// - 排序：名称相等 > 包含；艺人相等 > 包含；并列取搜索序（源自己的
///   相关度排序不丢）。
///
/// 生命周期：返回值只借 `candidates`（meta 仅读，不入返回）——两个输入引用
/// 且返回一个借用时必须显式标注，否则 E0106。
fn pick<'a>(candidates: &'a [Candidate], meta: &TrackMeta) -> Option<&'a Candidate> {
    let want = norm_key(&meta.title);
    let want_artist = norm_key(&meta.artist);
    let mut best: Option<(i32, usize)> = None;
    for (idx, c) in candidates.iter().enumerate() {
        let name = norm_key(&c.name);
        if want.is_empty() || name.is_empty() {
            continue;
        }
        let name_eq = name == want;
        let name_contains = (!name_eq)
            && ((name.contains(&want) && want.chars().count() >= 2)
                || (want.contains(&name) && name.chars().count() >= 2));
        if !name_eq && !name_contains {
            continue;
        }
        // 时长闸：任一方未知时长则放行（名称闸已兜底）
        if let (Some(want_ms), Some(got_ms)) = (meta.duration_ms, c.duration_ms) {
            if (want_ms - got_ms).abs() > DURATION_TOLERANCE_MS {
                continue;
            }
        }
        let artist = norm_key(&c.artist);
        let artist_eq = !want_artist.is_empty() && artist == want_artist;
        let artist_contains = !artist_eq
            && !want_artist.is_empty()
            && ((artist.contains(&want_artist) && want_artist.chars().count() >= 2)
                || (want_artist.contains(&artist) && artist.chars().count() >= 2));
        let mut score = 0;
        if name_eq {
            score += 4;
        } else {
            score += 1;
        }
        if artist_eq {
            score += 2;
        } else if artist_contains {
            score += 1;
        }
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, idx));
        }
    }
    best.map(|(_, idx)| &candidates[idx])
}

/// 匹配归一：去尾部两层括号组（(Live)/（伴奏）[Remix] 这类版本后缀）、
/// 去全部空白、小写。不做全角折叠：现有库 norm 也没做，两侧一致即可。
fn norm_key(s: &str) -> String {
    let stripped = strip_trailing_bracket_groups(s.trim());
    stripped
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// 去尾部括号组：`晴天 (Live)` → `晴天`。最多两层（`歌 (Live) (Remix)`）。
/// 每轮剥完先 trim 尾空白再进下一轮（`"歌 (Live) (Remix) "` 尾部空格会让
/// 第二轮看不到 `)` 而提前停）。只有闭了没开（`晴天)`）时不动——截到开
/// 括号找不到就是脏数据，保原样。
fn strip_trailing_bracket_groups(s: &str) -> &str {
    let opens = ['(', '（'];
    let closes = [')', '）'];
    let mut cur = s.trim_end();
    for _ in 0..2 {
        let Some(last) = cur.chars().last() else {
            break;
        };
        if !closes.contains(&last) {
            break;
        }
        let mut open_pos = None;
        for (i, c) in cur.char_indices() {
            if opens.contains(&c) {
                open_pos = Some(i);
            }
        }
        match open_pos {
            Some(i) => cur = cur[..i].trim_end(),
            None => break,
        }
    }
    cur
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(name: &str, artist: &str, duration_ms: Option<i64>) -> Candidate {
        Candidate {
            name: name.into(),
            artist: artist.into(),
            duration_ms,
            payload: "p".into(),
        }
    }

    fn meta(title: &str, artist: &str, duration_ms: Option<i64>) -> TrackMeta {
        TrackMeta {
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration_ms,
        }
    }

    #[test]
    fn norm_strips_version_suffix() {
        assert_eq!(norm_key("晴天 (Live)"), norm_key("晴天"));
        // 方括号组不剥（LRC [tag] 是元数据语法，剥了会把 [Intro] 之类
        // 结构信息当版本后缀）；全角圆括号要剥
        assert_eq!(norm_key("晴天（伴奏）"), norm_key("晴天"));
        // 两层封顶：三层后缀剥两层后停（封顶语义直接测 strip——norm 会把
        // 剩下的一层 "歌 (Live)" 也剥掉，比较不出封顶）
        assert_eq!(norm_key("歌 (Live) (Remix)"), norm_key("歌"));
        assert_eq!(
            strip_trailing_bracket_groups("歌 (Live) (Remix) (Extra)"),
            "歌 (Live)"
        );
        // 没有配对开括号不动
        assert_eq!(norm_key("晴天)"), "晴天)");
        // 空白与小写
        assert_eq!(norm_key("Jay Chou"), "jaychou");
    }

    #[test]
    fn pick_prefers_exact_name_and_artist() {
        let cs = vec![
            cand("晴天 (原唱 周杰伦)", "RyaVocal", Some(270_738)),
            cand("晴天", "周杰伦", Some(270_200)),
            cand("晴天", "舟子", Some(252_760)),
        ];
        let best = pick(&cs, &meta("晴天", "周杰伦", Some(269_940))).unwrap();
        assert_eq!(norm_key(&best.name), "晴天");
        assert_eq!(best.artist, "周杰伦");
    }

    #[test]
    fn pick_duration_gate_rejects_far_candidates() {
        let cs = vec![cand("晴天", "周杰伦", Some(112_373))];
        assert!(pick(&cs, &meta("晴天", "周杰伦", Some(269_940))).is_none());
    }

    #[test]
    fn pick_allows_unknown_duration_on_either_side() {
        let cs = vec![cand("晴天", "周杰伦", None)];
        assert!(pick(&cs, &meta("晴天", "周杰伦", Some(269_940))).is_some());
        let cs2 = vec![cand("晴天", "周杰伦", Some(269_940))];
        assert!(pick(&cs2, &meta("晴天", "周杰伦", None)).is_some());
    }

    #[test]
    fn pick_contains_matches_subversion_titles() {
        let cs = vec![cand("晴天 (Album Version)", "周杰伦", Some(270_000))];
        assert!(pick(&cs, &meta("晴天", "周杰伦", Some(269_940))).is_some());
        // 单字标题不允许包含匹配
        let cs2 = vec![cand("爱呀", "某人", None)];
        assert!(pick(&cs2, &meta("爱", "某人", None)).is_none());
    }

    #[test]
    fn pick_name_equality_outweighs_artist_match() {
        // 名称相等(4) > 名称包含+艺人相等(1+2)：非括号版后缀《晴天版》输给
        // 官方版（括号版如 "(Live)" 归一后同样算名称相等，见 pick_prefers…）
        let cs = vec![cand("晴天版", "周杰伦", None), cand("晴天", "舟子", None)];
        let best = pick(&cs, &meta("晴天", "周杰伦", None)).unwrap();
        assert_eq!(best.artist, "舟子");
    }

    #[test]
    fn form_encode_handles_chinese_and_space() {
        let e = form_encode("周杰伦 晴天");
        assert!(!e.contains(' '));
        assert!(e.starts_with('%'));
        // 百分号本身必须被转义（round-trip 无歧义）
        assert!(!e.contains("% "), "空格应转义为 %20 而非裸空白");
        assert_eq!(form_encode("100%"), "100%25");
    }

    /* ---- 双语合并 ---- */

    fn lrc_and_tlyric() -> (&'static str, &'static str) {
        (
            "[ti:晴天]\n[00:10.00]晴天\n[00:20.50]故事的小黄花\n[00:40][01:00]尾声\n",
            "[00:10.00]Sunny day\n[00:20.50]Little yellow flowers\n",
        )
    }

    #[test]
    fn merge_puts_translation_after_same_timestamp() {
        let (lrc, tlyric) = lrc_and_tlyric();
        let merged = merge_translation(lrc, tlyric);
        let lines: Vec<&str> = merged.lines().collect();
        assert_eq!(lines[0], "[ti:晴天]"); // 元数据行原样、不配对
        assert_eq!(lines[1], "[00:10.00]晴天");
        assert_eq!(lines[2], "[00:10.00]Sunny day"); // 译文紧跟原文
        assert_eq!(lines[3], "[00:20.50]故事的小黄花");
        assert_eq!(lines[4], "[00:20.50]Little yellow flowers");
        // 无译文的行（00:40/01:00）不补
        assert_eq!(lines[5], "[00:40][01:00]尾声");
        assert_eq!(lines.len(), 6);
    }

    #[test]
    fn merge_multi_timestamp_line_gets_each_translation() {
        let lrc = "[00:10.00][00:40.00]副歌\n";
        let tlyric = "[00:10.00]Chorus\n[00:40.00]Chorus2\n";
        let merged = merge_translation(lrc, tlyric);
        let lines: Vec<&str> = merged.lines().collect();
        assert_eq!(
            lines,
            vec![
                "[00:10.00][00:40.00]副歌",
                "[00:10.00]Chorus",
                "[00:40.00]Chorus2"
            ]
        );
    }

    #[test]
    fn merge_empty_or_unpairable_tlyric_is_noop() {
        let (lrc, _) = lrc_and_tlyric();
        assert_eq!(merge_translation(lrc, ""), lrc);
        assert_eq!(merge_translation(lrc, "  \n\t\n"), lrc);
        // 译文全是无时间戳行 → 没有可配对项 → 原样
        assert_eq!(merge_translation(lrc, "Sunny day\n"), lrc);
    }

    #[test]
    fn lrc_time_ms_parses_two_and_three_digit_fractions() {
        assert_eq!(lrc_time_ms("00:10"), Some(10_000));
        assert_eq!(lrc_time_ms("01:02.5"), Some(62_500)); // 1 位 → 500ms
        assert_eq!(lrc_time_ms("01:02.50"), Some(62_500)); // 2 位厘秒
        assert_eq!(lrc_time_ms("01:02.503"), Some(62_503)); // 3 位毫秒
        assert_eq!(lrc_time_ms("01:02.5039"), Some(62_503)); // 截断
        assert_eq!(lrc_time_ms("61:00"), Some(3_660_000)); // mm>59 合法（长曲）
        assert_eq!(lrc_time_ms("00:61"), None); // 秒 ≥60 才非法
        assert_eq!(lrc_time_ms("ti:晴天"), None); // 元数据标签
        assert_eq!(lrc_time_ms("01:aa"), None);
    }

    #[test]
    fn merge_translation_timestamp_mismatch_leaves_line_unpaired() {
        // 译文时间戳与原文差 10ms：不配对，不硬凑（宁缺勿错）
        let lrc = "[00:10.00]晴天\n";
        let tlyric = "[00:10.01]Sunny day\n";
        assert_eq!(merge_translation(lrc, tlyric), lrc);
    }
}
