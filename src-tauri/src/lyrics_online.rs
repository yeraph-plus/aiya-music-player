//! 在线歌词获取（docs/81）：三层获取顺序的第三层。
//!
//! 源优先级：**网易云**（主力，中文覆盖最高、tlyric 翻译独有）→ **LRCLIB**
//! （公开承诺 API，合规兜底）。酷狗/QQ 按调研结论暂不接（docs/81 §4）。
//!
//! 本层只做"搜索 → 匹配 → 取词"，不做缓存与状态管理：
//! - `Ok(Some(text))` = 拿到 lrc 全文（调用方落缓存并解析）；
//! - `Ok(None)` = 各源都答了且确认无匹配（调用方回空，UI 可负缓存）；
//! - `Err` = 网络层失败（调用方折算成 Io 错误，UI 不负缓存，允许下次重试）。
//!   只要有一个源是传输层失败就报 Err——宁可多试一次，不能把"没连上"
//!   钉成"确认没有"。
//!
//! 匹配是纯函数（`pick` / `norm_key`），带单测；HTTP 部分不做网络单测
//! （CI 无外网语义），接口参数依据 docs/81 §3 的 2026-12-30 真机实测。

use std::time::Duration;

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
    /// 网易云 = song id（再发一次取词请求）；LRCLIB = lrc 全文（即取即用）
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
    match netease(&agent, meta) {
        Ok(Some(text)) => return Ok(Some(text)),
        Ok(None) => {}
        Err(e) => transport_errors.push(format!("netease: {e}")),
    }
    match lrclib(&agent, meta) {
        Ok(Some(text)) => return Ok(Some(text)),
        Ok(None) => {}
        Err(e) => transport_errors.push(format!("lrclib: {e}")),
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
        Ok(None)
    } else if text.len() > MAX_FETCH_BYTES {
        Err(format!("lyric too large: {} bytes", text.len()))
    } else {
        Ok(Some(text.to_string()))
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
    let body = http_text(agent.get(&url).set("User-Agent", USER_AGENT).call())?;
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

/* ---- 公共小件 ---- */

/// 响应体读成字符串（workspace ureq 未开 json feature，走 into_string +
/// serde_json 的既有模式，与 aiya-server media.rs 一致）。
fn http_text(result: Result<ureq::Response, ureq::Error>) -> Result<String, String> {
    let resp = result.map_err(|e| e.to_string())?;
    let text = resp.into_string().map_err(|e| e.to_string())?;
    if text.len() > MAX_FETCH_BYTES {
        return Err(format!("response too large: {} bytes", text.len()));
    }
    Ok(text)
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
}
