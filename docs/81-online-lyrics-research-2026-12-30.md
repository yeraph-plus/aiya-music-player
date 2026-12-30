# 81 · 在线歌词获取调研：候选源接口实测（2026-12-30）

> 类型：调研（本批只调研，不实现）　状态：已实施（2026-12-30，实施记录见
> docs/82；酷狗补源与设置 UI 留后续批）
> 触发来源：用户计划新增「在线获取歌词」功能，先评估各平台接口参数。
> 关联：docs/72（元数据源与代理评估——本文是歌词维度的延续）。

## 1 · 现状（代码实证）

- 现有歌词链路只有一条：`commands/app.rs::lyrics_get` → 查 `tracks.path`
  → `aiya_data::lyrics::read_lyrics` 读**同目录同名 .lrc** → 解析为
  `Lyrics` DTO（逐行时间戳）。找不到回空（UI「暂无」，不当错误）。
- UI 侧 `LyricsLoader`（`ui/src/lib/lyrics-loader.ts`）已处理乱序、幂等、
  **负缓存**（`notFound/invalidArg` 记「确认没有」）。接入在线获取后要重审：
  网络失败 ≠ 没有歌词，负缓存语义要拆细（§6）。
- 缓存落点先例 = 封面：`paths::data_root(app)/cache/artwork/{originals,thumbs}`
  （`state.rs::default_artwork_dir`）。歌词对齐这个模式即可
  `data_root/cache/lyrics/`，便携判定随 `data_root` 自动成立。
- HTTP 客户端：workspace 已有 `ureq`（aiya-audio HLS、aiya-server media
  在用），src-tauri 补一行依赖即可，无新增重依赖。
- 代理：docs/72 拍板「工具侧 env 代理延后、应用级全局代理暂缓」。实测
  网易/酷狗/QQ/LRCLIB 四源**直连全部可达**，本批不引入代理依赖。

## 2 · 目标获取顺序（用户拍板的三层）

1. **歌曲同位 .lrc**（现状 `read_lyrics`，本地文件最优先）；
2. **已下载缓存**：`data_root/cache/lyrics/`（命中即离线可用）；
3. **在线获取**：搜索 → 匹配 → 下载 → 落缓存（下次走第 2 层）。

## 3 · 候选源实测（2026-12-30，开发机直连，curl 真打）

### 3-1 网易云音乐 —— 中文覆盖率最高，翻译歌词独有

- **搜索**：`POST https://music.163.com/api/search/get/web`
  表单 `s=<关键词>&type=1&offset=0&limit=<n>`；**需要** `Referer:
  https://music.163.com`（UA 任意）。返回 `result.songs[]`：`id`、`name`、
  `duration`(ms)、`artists[].name`、`album.name`、`fee`。
- **歌词**：`GET https://music.163.com/api/song/lyric?id=<id>&lv=-1&kv=-1&tv=-1`
  ——**实测裸 GET（无 Referer 无 UA）也通**。返回 keys：
  `lrc.lyric`（标准 lrc 文本）、`tlyric.lyric`（**逐行翻译**，晴天实测
  60 行）、`klyric`（卡拉 OK 逐字，多数为空）。
- 匹配素材齐：id 由搜索给出，`duration`(ms) 可做 ±容差过滤，`fee=8`
  （VIP 项）不影响歌词获取（实测 fee=8 的曲目歌词照常返回）。
- 风险：非官方承诺接口，无 SLA；历史上有风控（频率过高返回 -460）。
  实现侧要有礼貌间隔 + 失败静默降级（对齐「没有歌词是常态」的既有语义）。

### 3-2 酷狗 —— 三步链，全通且 lrc 明文免解密

1. **搜索**：`GET http://mobilecdn.kugou.com/api/v3/search/song?format=json&keyword=<kw>&page=1&pagesize=<n>`
   （**明文 http**，无头也通）。返回 `data.info[]`：`hash`、`duration`(s)、
   `songname/singername/album_name`、`album_audio_id`。
2. **取词候选**：`GET http://krcs.kugou.com/search?ver=1&man=yes&client=mobi&keyword=<kw>&duration=<ms>&hash=<hash>`
   返回**顶层** `candidates[]`（不在 data 下——2026-12-30 二批复测纠正）：
   `id` + `accesskey`（**expire:7200 秒时效**）、`duration`(ms)、`language`、
   `krctype`。
3. **下载**：`GET http://lyrics.kugou.com/download?ver=1&client=pc&id=<id>&accesskey=<key>&fmt=lrc&charset=utf8`
   返回 `content` = **base64 的标准 lrc 明文**（实测 2615 字节直出
   `[ti:晴天]` 头）。`fmt=krc` 才是加密逐字格式，取 lrc 不碰解密。
- 优点：简体中文源、返回体带 duration 可精确匹配；缺点：三步链 +
  accesskey 时效（要即取即用，不能缓存 accesskey）；全链 http 明文。

### 3-3 QQ 音乐 —— 可用但门槛最高

- **搜索**：`GET https://c.y.qq.com/soso/fcgi-bin/client_search_cp?w=<关键词>&format=json&n=<n>`
  **需要** `Referer: https://c.y.qq.com/`。返回 `data.song.list[]`：
  `songmid`、`songname`、`singer[].name`、`albumname`、`interval`(s)。
- **歌词**：`GET https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid=<mid>&g_tk=5381&format=json`
  同样带 Referer。返回 `lyric`（base64 lrc）+ `trans`（翻译，base64，
  实测晴天 trans 为空）。
- 坑：**songmid 必须来自搜索的真实返回**——拿旧 mid 直打返回
  `retcode:1101`（实测）；`g_tk` 固定 5381（未登录）即可。
- 风险：接口变更历史上最频繁；base64 + Referer 两道小门槛。定位为
  **备胎源**，不进第一梯队。

### 3-4 LRCLIB（lrclib.net）—— 合法性最干净的兜底

- 开放 API、无鉴权、无 Referer，官方仅要求自报 UA。
- **精确匹配**：`GET https://lrclib.net/api/get?track_name=&artist_name=&album_name=&duration=<s>`
  实测晴天命中 `syncedLyrics`（标准逐行 lrc）+ `plainLyrics`（纯文本）+
  `hasWordSync`/`instrumental` 标志。
- **模糊搜索**：`GET https://lrclib.net/api/search?track_name=&artist_name=`
  返回数组（同上字段），供精确匹配 404 后降级。
- 优点：稳定承诺的公开 API、源码开源、参数最直白；缺点：**中文歌词多为
  繁体**（实测晴天全文繁体），对简体用户是体验折扣；中文覆盖率弱于
  网易/酷狗。定位：**兜底源 + 纯音乐/外语歌主力**。

## 4 · 对比结论

| 维度 | 网易云 | 酷狗 | QQ 音乐 | LRCLIB |
|---|---|---|---|---|
| 中文覆盖 | ★★★ | ★★★ | ★★★ | ★★（偏繁体） |
| 接口门槛 | 搜索要 Referer | 三步链+时效 key | Referer+base64 | 无 |
| 返回翻译歌词 | ✓ tlyric | ✗ | ✓ trans（不稳） | ✗ |
| 稳定/合规预期 | 低（非官方） | 中 | 低 | 高（公开 API） |
| 响应时长单位 | ms | s(搜)/ms(取词) | s | s |

**建议优先级**：网易云（主力，翻译独有）→ LRCLIB（兜底，合规）→
酷狗（简体补源，可第二批）。QQ 音乐暂不接（门槛高收益低）。
源做成可插拔的 trait/策略，失败按序降级，不在 UI 暴露源概念。

## 5 · 匹配策略需要的输入（ tracks 表现有字段即可）

- 输入：`title`、`artist`、`album`（可空）、`duration`。搜索词 =
  `artist + title`；候选过滤 = 名称归一化（去括号后缀如 `(Live)`/
  `伴奏`）+ **时长容差 ±3s**（毫秒/秒单位按 §4 表换算）；多条命中取
  排序第一（官方推荐/最高 score/最短编辑距离）。
- 写缓存文件名建议 `<track_id>.lrc`（对齐封面按 cache_key 组织的思路），
  头部注释行记来源与获取时间，便于诊断与将来「重新获取」。

## 6 · 下一批实现时要处理的三个语义点（本批只记录）

1. **UI 负缓存拆分**：~~建议宿主回新错误码（如 `E_NO_MATCH` vs 网络 io）~~
   实施时改走**零契约变化**方案（docs/82 §2）：「确认无匹配」= `Ok(empty)`
   成功路径（UI 缓存空 Lyrics），「传输失败」= `Io` retryable（不缓存可重试），
   不加错误码；`lyrics-loader.ts` 的 notFound/invalidArg 分支已成死分支。
2. **直播/临时项**（`stream:`/`file:` 前缀）没有库 track 元数据，在线获取
   的入口要不要覆盖，留给方案批拍板。
3. **写盘与礼貌间隔**：缓存目录随 `data_root` 便携成立；请求间隔/超时
   用 ureq 既有超时参数，失败静默（对齐「歌词不是常态必需」的既有 UI 语义）。

## 7 · 实测记录（复现用）

四源请求样例与原始响应摘要见本文各节，均为 2026-12-30 开发机 curl 直连
实测（无代理、无登录态）。其中：网易 `id=186016`（晴天）lrc 62 行 +
tlyric 60 行；酷狗 candidates 含官方推荐项 `id=274944371`，download 解
base64 得 2615 字节完整 lrc；QQ 搜索返回真 `songmid=0039MnYb0qxYhV`，
歌词 retcode 0 / lrc 2548 字节；LRCLIB `/api/get` 命中 `id=7920568`。
