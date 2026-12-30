# 83 · 在线歌词第二批：酷狗补源 + 设置开关 + 429/流式兜底 + tlyric 双语（2026-12-30）

> 类型：实施　状态：已推送（提交链 7648750→0d651ba）。首轮 CI（52718410853）
> 实报一处 clippy manual_range_contains 已修（0d651ba，区间写法等价）；
> 修复轮（52719282401）Linux + cargo-audit 绿、主 job 进行中——用户拍板
> 不等第二遍跑完即收尾，e2e 结论随下次推送自然确认（本批 UI 改动仅
> 设置开关一行 + i18n 键，e2e 风险面极小）。
> 关联：docs/81（调研与实测）、docs/82（第一批实施）。

## 1 · 落了什么

### 酷狗源（`lyrics_online.rs::kugou`）
- 三步链照 docs/81 §3-2 接入，降级序变为 **网易云 → LRCLIB → 酷狗**。
  **本批发布前重打了一遍全链**（curl 实测）：search `data.info[]` 的
  `duration` 是**秒**（269）；krcs 的 `candidates` 在**顶层**（docs/81 原记
  `data.candidates` 有误，已回改）且 `duration` 是毫秒（269792）；download
  `content` 为 base64 lrc 明文（2615 字节直出 `[ti:晴天]`）。
- 匹配沿用同一 `pick`（payload=hash），`id`/`accesskey`/`hash` 过字母数字
  形状闸才进 URL（防响应异常值注入）；accesskey 7200s 时效，即取即用不缓存。

### 设置页开关
- `AppSettings.lyricsOnline`（默认 true）+ schema.ts 字段 + 设置页「播放」组
  Switch 行。UI 设置整体 JSON 落 app_settings，宿主 `setting_flag`
  读同一键——两侧默认值必须一致（settings.ts 与 setting.rs 各写了一份）。

### 429 与流式（最小兜底，用户拍板不做指数退避）
- **429**：源级原子量冷却 60s（`NETEASE/LRCLIB/KUGOU_429_UNTIL`）。被限流源
  冷却期内直接跳过让其他源顶上；跳过计为传输失败 → 整体 Err → UI 不负缓存，
  冷却后切曲自然恢复。不做全局状态/退避队列。
- **流式**：`http_text` 改 `into_reader().take(MAX+1)` 边读边限，异常超大
  响应读入途中断掉；不再"整读后查大小"。响应经 `from_utf8_lossy`（酷狗
  charset=utf8、网易/LRCLIB 同）。

### tlyric 双语合并（可选项，评估后做——成本一页、收益直接）
- 网易 `tlyric.lyric` 非空时按**同时间戳**合并进 lrc 文本：译文行紧跟原文行
  （复用原文方括号原样重发）。解析器对同时间稳定排序（保持文件序）→
  原文/译文在面板自然相邻，**UI 零改动**；合并发生在缓存写入前，缓存即双语。
- 纯函数 `merge_translation` / `line_brackets` / `split_timestamp_line` /
  `lrc_time_ms`，8 项单测；**Python 镜像仿真先行**（output/lyrics-sim-2026-12-30/
  sim_test_batch2.py，15 项全过，仿真还抓出一个测试用例预期错误：`61:00`
  是 61 分钟合法值，秒 ≥60 才非法）。
- 时间戳不配对就放过（宁缺勿错）；`[offset:]` 标签无需特殊处理——译文行
  并入 lrc 文本后与原文走同一解析路径，offset 统一折叠。

## 2 · 为什么这样

- **酷狗放第三不放第二**：三步链 + 全明文 http + accesskey 时效，故障面比
  LRCLIB 大；LRCLIB 是公开承诺 API，合规与稳定性优先。
- **冷却用进程内原子量**：歌词获取都在 spawn_blocking 线程，冷却跨请求存活，
  进程重启清零即正确行为；引入全局状态管理器不值当。
- **429 跳过计为传输失败**：保持「有一个源没答上就不负缓存」的保守语义，
  否则限流窗口内的曲目会被钉死"没有词"。

## 3 · 验证

- 酷狗三步链真机 curl 复测全通（本批重打，证据见 §1）；仿真 15 项全过；
  rustfmt --check 容器跑（结果见提交信息）；CI 全量门禁（clippy -D warnings
  + 单测 + e2e）见 Actions。
- 真机四态冒烟由用户在 v0.5.0 上做过第一批验证；本批新增（酷狗命中、双语
  显示、设置开关关闭后不在线取）待用户真机复验。

## 4 · 欠

- HTTP 403/460（网易风控体级错误码）未单独识别，走通用 Err；真遇到再加分诊。
- 酷狗 krcs 只取 candidates[0]，未用 singer/song 字段二次核对（hash+duration
  已过闸，实测排序官方推荐在首）。
