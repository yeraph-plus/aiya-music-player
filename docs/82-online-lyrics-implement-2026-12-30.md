# 82 · 在线歌词获取实施：三层获取 + 网易云/LRCLIB 双源（2026-12-30）

> 类型：实施　状态：**已发布 v0.5.0**（2026-12-30，release 双资产
> NSIS setup + 便携 zip，用户真机验证功能正常）。CI 全绿
> （run 52703106296 + 52707768798；提交链 7605c1e→312a58c→5a5a739→4c72a18→
> 320c8ee→f92d37b→6749989→0d3b389→d9b6d1d→e1c8e99→7823824→f663bae）；
> 发布前补审查批（7823824：网易云 duration=0 过滤 + loader 死分支清理 +
> docs/81 §6-1 回改）。
> 关联：docs/81（调研与接口实测）、docs/72（代理评估——本批未引入代理依赖）。

## 1 · 落了什么

- **`src-tauri/src/lyrics_online.rs`（新）**：在线获取层。网易云（POST 搜索 +
  GET 取词，Referer 表单）→ LRCLIB（/api/search，自报 UA）顺序降级；
  返回三态 `Ok(Some)` / `Ok(None)`（确认无匹配）/ `Err`（传输层失败）。
  匹配为纯函数：名称闸（归一化相等或含）+ 时长闸（±3s）+ 评分排序
  （名称相等 4 > 包含 1；艺人相等 2 > 包含 1）。7 个纯函数单测随文件。
- **`commands/app.rs::lyrics_get`** 重写为三层：① 同位 .lrc（原行为不变）
  → ② `cache/lyrics/<track_id>.lrc` → ③ 在线（`lyricsOnline` 设置可关，
  默认开）。命中即回；②③ 之间共享同一次 DB 往返（meta JOIN artists/albums）。
- **缓存落点**：`state.lyrics_dir` = `paths::data_root/cache/lyrics`
  （`default_lyrics_dir`，与封面 `default_artwork_dir` 完全同构），启动
  `create_dir_all`（失败不拦启动）；写入 tmp+rename 原子替换。track_id 是
  UUID v5，天然安全文件名。
- **`setting.rs`**：`DEFAULT_SETTINGS` 增 `"lyricsOnline": true`（前端设置
  schema 是 passthrough，保存不会丢键；设置 UI 开关留后续批）。
- **依赖**：workspace + src-tauri 增 `percent-encoding = "2"`；`ureq` 复用
  workspace 既有（未开 json feature，响应走 `into_string` + serde_json，
  与 aiya-server media.rs 同款）。

## 2 · 关键决策与为什么

- **错误语义对齐 UI 负缓存**（docs/81 §6-1）：`Ok(empty)` = 确认没有
  （UI 记负缓存不再请求）；传输层失败回 `ApiError(Io, retryable=true)`，
  `LyricsLoader` 对非 `notFound/invalidArg` 的码不缓存 → 下次切曲自然重试。
  两源只要有一个是传输失败就整体 `Err`——宁可多试，不把"没连上"钉成
  "确认没有"。
- **临时项不覆盖**（docs/81 §6-2）：`stream:`/`file:` 查库无行 → `empty`。
  在线匹配需要 title/artist 元数据，临时项没有；要覆盖需先给 PlayerState
  加字段，留 v2。
- **ureq 2.12 的 `AgentBuilder::timeout_connect` 已弃用**（clippy -D warnings
  门禁）→ 只设总超时 6s，连接阶段被总超时覆盖。
- **网易云搜索用 POST**：GET 同端点实测排序更差（官方版《晴天》不在前排）；
  `limit=10` 配时长闸与艺人加分筛出官方版（docs/81 实测封面版占前排）。
- **方括号后缀不剥**：LRC 里 `[...]` 是元数据/段落语法，剥了会把 `[Intro]`
  当版本后缀；圆括号（含全角）剥两层。
- **取词不合并 tlyric**：翻译歌词合并进主时间轴会改变行语义（行数、
  对齐），首版只取 `lrc.lyric`；tlyric 双语展示留后续批。

## 3 · 验证（本地可做的全部）

- **rustfmt --check 全绿**：本机无 Rust 工具链，经 Docker 镜像
  `docker.1ms.run/library/rust:1-bookworm`（rustup component add rustfmt）
  对全 `src-tauri/src` 跑 `--check`，`FMT_EXIT=0`。
- **接口面契约零变化**：无新命令、无 DTO 字段增删 → ts-rs 产物与
  `tests/ipc_contract.rs` 不受影响。
- **单测**（随 CI 跑）：归一化/择优/时长闸/编码共 7 个纯函数用例，
  含三个实测回归口径（`晴天 (原唱 周杰伦)` 封面版输官方版、±3s 淘汰、
  单字标题禁包含匹配）。
- **欠（真机面）**：dev:ui 是 mock（离线只走 ①② 层），在线层要真机起 Tauri
  壳验证；`lyricsOnline` 的设置 UI 开关未做；缓存文件手工破坏（坏 lrc、
  超限文件）的表现只做了代码级约束，未真机回归。

## 3-1 · CI 修复批实录（同日，5 轮红 → 绿）

首推后 CI 连续抓出五类问题，全部按 annotations/日志修复：

1. **E0106/E0382 编译错**（312a58c）：`pick` 两输入引用返回借用需显式
   `'a`；`track_id` 被 DB 闭包 move 后缓存文件名再借用 → clone 分身。
   本地无工具链，编译错只能靠 CI 实报——这是本批最大成本。
2. **RustSec 新披露漏洞**（4c72a18，runner 代跑）：zbus 5.19.1/zvariant
   5.15.1（RUSTSEC-2026-0740/0741，2026-12-29 披露，与功能无关）。
   本机 cargo 无法跑（Docker 容器内 crates.io 直连/走宿主代理均超时），
   改挂**临时 workflow_dispatch 工作流**由 runner 跑 `cargo update` 提交
   lock，完成后删工作流（320c8ee）。连带：aiya 块补 ureq/percent-encoding、
   windows-sys 归一 0.61.2、新增 syn 3.0.9/zcheapstr 1.2.0。
3. **测试断言口径错**（f92d37b/0d3b389）：`strip` 轮间要 trim 尾空白
   （`"歌 (Live) (Remix) "` 尾部空格让第二轮看不到 `)`）；封顶语义改直测
   strip（norm 会把剩下一层也剥掉，norm 对 norm 比较不出封顶）。
   修复前全测试集先经 **Python 镜像仿真 13 项全过**
   （`output/lyrics-sim-2026-12-30/sim_test.py` 留档），再上 CI。
4. **rustfmt 折叠口径**（6749989）：断言含 CJK 计宽，97 列也会被要求
   多行折叠——单行/多行不要猜，以 `rustfmt --check` 的 diff 为准。
5. **clippy doc_lazy_continuation**（d9b6d1d）：doc 列表与新段落间必须
   空一行，否则懒续行报错。

## 4 · 后续批清单

1. 设置页加 `lyricsOnline` 开关（后端键已就位）；
2. 真机冒烟：同位 lrc 命中 / 缓存命中 / 在线命中 / 断网重试 四态；
3. 酷狗补源（docs/81 §3-2 三步链，第二批）；tlyric 双语合并评估；
4. 缓存体积上限治理（像负缓存 500 那样给 `cache/lyrics/` 设边界）——
   歌词文件小（~3KB），暂不疼，库到万级再议。
