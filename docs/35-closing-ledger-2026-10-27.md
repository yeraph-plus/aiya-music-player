# 收尾台账（2026-10-27 盘点）

本文是**唯一一份"还剩什么"的总表**。它不解释方案，只登记状态与判据——
每条的为什么写在出处那篇里。

## 近期迭代

- [x] **beets 全量解耦**（2026-12-29）：播放器侧代码、数据、UI、门禁、发布物
      中的 beets 全部拆除（批次 R1–R6，执行记录见
      [docs/80](80-beets-full-decouple-plan-2026-12-29.md)）；beets-tool 转为
      仓库内完全独立 CLI 子项，独立运行、单独发布（`release-beets.yml`，
      `beets-v*` tag）。协议镜像、beets 相关 smoke 门禁、CI beets job 随之
      下线；本账本 P1 beets 分发链一节条目随之不再适用（存档保留）。
      歌词与封面增强随集成退役，原生替代登记为下方 P2-17。

- [x] **客户端 UI/UX 统一治理与频谱替换**（2026-11-18）：P0、A1–A3、B1/B2、C 完成。
      共享 kit 与逐页治理、三背景/六前景和单舞台裁切落地；完整 verify、119 源码回归、24 基线、
      180 动态合成场景、明暗五配色正文与焦点、HTTP 真实播放/频谱及 Tauri 窗控/目录/播放通过。
      本机 DPR1.5 三组持续绘制已记录；一次 B4+F7 长帧复测未重现，长时观察与扩展设备留在 P2-14。
      日常使用 Vite HMR，具体数字与限制见 [docs/77](77-client-ui-ux-and-spectrum-plan-2026-11-18.md)。

- [x] **Web 目录与扫描状态**（2026-11-18）：kit 目录模态框、单次添加扫描与
      静默定时刷新完成，修复 unknown 误报及 SSE 首帧通道；FM_Full_Base 只读
      挂载并清除合成音频索引/出流残留。验证和部署见
      [docs/76](76-web-library-folders-and-scan-2026-11-18.md)。

- [x] **推流页面与节目配置整批收尾**（2026-11-18）：独立入口、标题常驻、
      kit 模态框/卡片、系统歌单与全曲库、整卡队列、统一优先级、连续拖选及
      单行时段输入、顶部保存/取消全部完成。整批静态审查补修切歌、频道事件
      隔离与运行态收口，清除旧模型；补齐中英文节目提示、时区与动态参数回归。验收和部署见
      [docs/75](75-broadcast-page-split-2026-11-17.md)。
- [x] **Docker / Tauri 双宿主接缝复核**（2026-11-18）：共享 Actor 与持久化、
      HTTP 命令/回报、HLS 代理、扫描与 keeper/Compose 已审查并回归；完整证据见
      [docs/74](74-host-seams-repair-2026-11-17.md)。原生 HLS 回退与扩展音频设备/独占矩阵
      仍未实测；本机共享 WASAPI 播放验收由 docs/77 补齐。

盘点方法（可复现，不是凭印象）：

```bash
# 代码里有没有藏着未完成标记
grep -rn "TODO\|FIXME\|unimplemented!" --include="*.rs" --include="*.ts" \
  --include="*.svelte" src-tauri/src crates ui/src        # → 0 处
# 各文档的遗留章节
grep -n "^#\+.*\(未完成\|遗留\|剩余\|仍欠\|后续\|待办\)" docs/*.md
# 发布材料的真实状态（下面 P0 各项都是这样核出来的）
grep -n "signingIdentity\|csp" src-tauri/tauri.conf.json
head -20 licenses/SOURCE-OFFER.txt
ls .github/workflows                                      # 2026-10-27 建了 ci.yml + release.yml
cargo clippy --version                                   # 2026-10-27 装上并清零（见 P2-10）
```

**读法**：`[ ]` 未做 / `[x]` 已做。每条末尾的「出处」指向写下这条理由的文档，
判断"要不要现在做"时先读那一节，别只看这一行。

---

## P0 发布阻断（不解决不能发版）

- [x] **P0-1 代码签名：决定不做**（2026-10-27 拍板）。不买证书，两个 exe 与安装包
      保持未签名，首次运行的 SmartScreen 提示如实保留并在两处写明处置方式
      （`README.md`「两种发布形态」、便携包内 `README.txt`）。
      **为什么不做**：证书按年付费 + 私钥/通行证运维，换来的只是"首次运行少一次点击"，
      对个人开源项目不划算；而且签名不能替代杀软声誉（新证书照样会被陌生引擎拦）。
      **补偿**：`release.yml` 多产一份**便携版 zip**（`npm run portable`）——免安装、
      不写注册表、数据随目录走，用户看到提示时可以先用它试。
      **实测**：`Get-AuthenticodeSignature` = `NotSigned`（旧判据的证据保留在此）；
      便携包 `AIYA-Music_0.1.0_x64-portable.zip` 9.3 MB / 8 个条目，Windows 自带
      `Expand-Archive` 能解（第三方解压器兼容性由此间接证明）。
      **便携判定**：`paths.rs` 只看 exe 同目录的 `portable.txt`（标记文件而非
      "目录可不可写"探测——探测会让同一个二进制在不同机器落到不同位置）；命中则
      数据根目录 = `<exe目录>/data`，SQLite / 封面 / 日志 / beets 库 / beets 工具 /
      WebView2 缓存全在里面。全仓五处 `app_data_dir()` 已收敛到 `paths::data_root`。
      *出处：docs/13 §7；docs/30 §9「发布」行。*

- [x] **P0-1b 便携版随发布产出**（2026-10-27 完成，原本不在表上）：见上一条。
      `tools/build-portable.mjs` 自写 zip（Node 内置 deflate + 自算 CRC32），
      写完立刻按中央目录读回来验条目数与顶层结构——`sidecar.rs` 的
      `locate_host_exe` 找的是**同目录**的 `aiya-audio-host.exe`，进了子目录就启动失败。

- [x] **P0-2 SOURCE-OFFER 源码地址核实**（2026-10-27 完成）：仓库定为
      `https://github.com/yeraph-plus/aiya-music-player`，三处同步改掉：
      `licenses/SOURCE-OFFER.txt`、`licenses/THIRD-PARTY-NOTICES.md`（§三 源码获取方式）、
      `README.md`（进度表下的剩余链接）。
      **顺带修的一处**：`src-tauri/src/beets.rs` 的 `RELEASE_BASE` 原来指向
      `github.com/aiya-music/aiya-beets/…`——那是个**不存在的独立 beets 仓库**。
      改成同仓 `…/aiya-music-player/releases/latest/download`，与 release.yml
      「beets 资产挂在同一个 release 上」的设计一致。
      **仍待验**：地址要等仓库公开后能打开才算真成立（现在的判据是"文件已指向真仓"，
      不是"链接已可访问"）。首次 push 后点一次即可销项。
      *出处：docs/30 §9；docs/33 §8.2（分包后此文件已改过一次文案）。*

- [x] **P0-3 CSP 收窄**（2026-10-27 做掉）。生产策略：
      `default-src 'self'` / `script-src 'self'`（**无** unsafe-inline、无 unsafe-eval）/
      `style-src 'self' 'unsafe-inline'` / `img-src 'self' blob: data:` +
      `aiya-artwork:` + `http://aiya-artwork.localhost` / `connect-src 'self' ipc:`
      + `http://ipc.localhost` + 同上两个封面源 / `media-src 'self' blob:` /
      `font-src 'self' data:` / `object-src 'none'` / `base-uri 'self'` /
      `form-action 'none'` / `frame-ancestors 'none'`。**devCsp 单独一份**：vite HMR 要
      `ws://localhost:1420` 与 `unsafe-eval`，不写就会 fallback 到生产策略把开发打挂
      （`tauri/src/manager/mod.rs` 的 `csp()` 是 `dev_csp.or(csp)`）。

      **实测（不是推断）**：`tauri build --debug --no-bundle` 出包 → 页面 URL 是
      `http://tauri.localhost/`（生产 custom-protocol，证明用的是 `csp` 而非 `devCsp`）
      → CDP 连真 WebView2，`securitypolicyviolation` 监听 + `document.querySelectorAll('img')`：
      封面 `http://aiya-artwork.localhost/artwork/...` `naturalWidth=96` 加载成功，
      IPC 拿到真实曲目，**零违规零 console.error**。
      唯一一条历史违规来自 zod v4 的 JIT 探测（`Function('')`），它自己会降级，
      但每启动留一条红字会掩盖以后真被拦的东西 → 用 `z.config({jitless:true})`
      （`ui/src/lib/zod-setup.ts`，必须被 schema 模块**先行** import，写在 main.ts
      顶层已经太晚：settings chunk 是静态依赖，先于入口主体求值）。
      **capabilities 未动**：只有 `core:default` + dialog + 5 条窗口控制，没有可收的。
      **仍未验**：只在 debug 构建上验过（生产 profile 的资源内嵌方式相同，但没实跑）。
      *出处：docs/30 §7 第 4 条；docs/13 §7。*

- [ ] **P0-4 干净机「安装 → 运行 → 卸载」闭环**：没在从未装过本程序的机器上走过一遍。
      已做的部分（2026-10-27，本机）：`npm run bundle` 真打出了 NSIS——
      `target/release/bundle/nsis/AIYA Music_0.1.0_x64-setup.exe`（6,867,752 字节 /
      6.55 MiB，release 编译 7m50s + makensis 成功）；资产名 `*-setup.exe` 与
      `release.yml` 的通配一致；beets 两个资产名在 `beets.rs` 常量、`release.yml`
      期望、两个 build 脚本默认值上**三方逐字相同**（否则线上必 404）。
      签名状态实测 `Get-AuthenticodeSignature` = `NotSigned`，即 P0-2 未做。
      **判据**：虚机或备用机：装 → 首次启动建库 → 播放一首 → 卸载 → 残留检查
      （`%APPDATA%\dev.aiya.music`、`%LOCALAPPDATA%`、注册表 uninstall 键）。
      *出处：docs/13 §7。*

- [ ] **P0-5 4h soak**：长播 / 万文件扫描 / 100 张专辑导入 / 设备切换四项都没跑。
      **判据**：连续 4 小时无 panic、无句柄数单调增长、内存不爬坡；
      日志里没有连续重复的 error。
      *出处：docs/13 §7。*

- [ ] **P0-6 杀软误报观察**：未签名 + 无声誉，Defender / 火绒对大二进制（尤其
      `aiya-audio-host.exe`）的处置未观察。
      已做的部分（2026-10-27，本机）：Defender 签名 `1.461.216.0`（0.6 天龄）、
      实时防护开着，对 `AIYA Music_0.1.0_x64-setup.exe`、`target/release/aiya.exe`、
      `aiya-audio-host-x86_64-pc-windows-msvc.exe` 三个文件各做一次自定义扫描：
      全部通过，`Get-MpThreatDetection` 里 `aiya*` 零命中。
      **但这只是 Defender 一家、而且只扫静态文件**——真正的误报大多发生在
      "下载 → 首次运行"（MotW/声誉）与别的引擎上。
      **判据**：在两台干净机各跑一次首次安装与首启（安装版、便携版各一次），
      有拦截就记下触发规则。**签名已决定不做（P0-1），所以这条不再被它挡着，
      可以直接跑**；「未知发布者」提示是已知项、不算误报，误报指引擎真把文件
      当恶意软件处置（删/隔离/拦截执行）。
      *出处：docs/13 §7。*
---

## P1 beets 分发链（2026-12-29 随 beets 全量解耦退役，本节条目不再适用，仅存档）

- [ ] **P1-1 真 release 地址**：`RELEASE_BASE` 已改指向
      `https://github.com/yeraph-plus/aiya-music-player/releases/latest/download`（2026-10-27），
      但 beets 侧**从没打过 `beets-v*` tag**，`latest/download` 现在还下不到东西。
      **判据**：`beets-tool/` 打出 `.pyz` 与 `bundle.zip` → 传 release → 干净机点安装
      → `status.found == true`。地址可用 `AIYA_BEETS_RELEASE_BASE` 指过去做本地演练。

      **发布链路可以先空跑**：release.yml 支持 `workflow_dispatch`，手动触发时
      只构建、不建 release（上传步骤条件是"只在 tag 上"）。所以"构建会不会坏"
      这件事不需要先打 tag——打 tag 会立刻产生一个公开 release，不能拿来试。
      *出处：docs/33 §M4「仍欠的」。*

- [x] **P1-2 `beets.releaseBase` 设置键没有 UI 入口**（2026-10-27 盘点发现，同日解决）：
      `release_base()` 读了这个键，但设置页、schema、mock 里都没有它——写了没人能设。
      **选了"删分支"而不是"补 UI"**：镜像源现在不存在，为一个不存在的后端加一个
      要用户手填 URL 的输入框，是把死代码换成半成品。现在只认
      `AIYA_BEETS_RELEASE_BASE`（CI 与本地演练都用它），注释与 README 都写清了
      "要支持镜像得先给入口再留分支"。
      顺带把 `fetch_asset` 的 `app` 参数删了（它只为读那个键而存在），
      一个签名里少一个永远是摆设的参数。
      *出处：本次盘点；`src-tauri/src/beets.rs::release_base`。*

- [ ] **P1-3 两条安装轨道在"从没装过 beets 的机器"走完整流程**：A 轨道（`.pyz` → 系统
      Python 建 venv）与 B 轨道（28 MB zip → 展开 embeddable）都只在单测与本机验过，
      本机恰好有 Python。
      **判据**：一台无 Python 的机器走 B 轨道成功；一台有 Python 的走 A 轨道成功；
      两条都要覆盖"下载中断"与"取消"。
      *出处：docs/33 §M4「仍欠的」；docs/31 §3 测试分层。*

- [x] **P1-4 `status.schemaHash` 运行时比对**：宿主只是把工具自报的 hash 显示出来，
      没有拿它跟 `protocol/aiya-beets-v1.json` 的 sha256 比。
      **判据**：接上比对；**现在只有一个版本在世，接了也验不出来，等协议升 v2 一起做**。
      *出处：docs/33 §M4「仍欠的」。*
      *已闭合（2026-11-04 复核）：随 v2 落地——`beets.rs` 的 `expected_schema_sha256()`
      编译期嵌入 `protocol/aiya-beets-v2.meta.json`，`schema_matches()` 对工具自报值
      严格比对，不匹配拒绝会话。*

---

## P1 任务可见性（一块独立工程，不是补丁）

- [ ] **P1-5 任务登记表**：五条任务线（扫描 / 导入 / 维护 / 安装 / 刷新）现在各发各的事件，
      于是三件事做不到：
      | 做不到 | 现象 |
      |---|---|
      | 互斥原因可见 | 扫描进行中点导入，按钮灰着，但不说为什么、也不知道排没排队 |
      | 安装可取消 | `beets_install` 一跑到底，用户只能等 |
      | 维护失败不丢 | 维护失败的错误会被紧随其后的刷新事件盖掉 |
      **判据**：宿主维护 `jobId + kind + cancellable`，事件统一带 `jobId`；
      前端 `stores/tasks.svelte.ts` 投影成 `TaskView[]`，**只在一处渲染**。
      **注意**：`beets:import` 事件是从 beets-tool 的 NDJSON 转发来的，
      加字段时别改协议 v1 的字段名（会触发 `PROTOCOL_VERSION` 变更与 `proto:sync`）——
      宿主侧另起信封，不要污染线协议。
      *出处：docs/34 §6；docs/33 §7（让位规则）。*

---

## P2 功能欠账（都记过"本轮不做"，别当成遗漏）

- [ ] **P2-1 `modify_items`（手改标签）**：需要字段编辑器那套交互，可复用
      `update_library` 的 diff 结构反向（把"目标值"写成用户输入）。
      *出处：docs/29 §16.6。*

- [ ] **P2-2 查重只有报告，没有删除**：应用内不删文件是刻意的。若以后要加，
      必须走回收站且逐项确认（见 personal_files_safety 那套规矩）。
      *出处：docs/29 §16.6。*

- [ ] **P2-3 adopt 是单向的**（2026-12-29 随 beets 全量解耦退役，仅存档）：
      beets 有、曲库没有的条目，只有 `sync_items` 的
      `imported` 计数，没有"要不要纳入曲库"的 UI 流程。
      *出处：docs/29 §16.6。*

- [ ] **P2-4 首发档两个插件"看得见、用不了"**（2026-12-29 随 beets 全量解耦
      退役，仅存档）：replaygain 缺 `ffmpeg`、lyrics 缺 `bs4`。
      能力三态会如实报 `missing_deps`（这是 M2 的验收点，已做到），但能力本身没补齐。
      **判据**：二选一——补依赖，或从首发清单摘掉（摘掉比"报了缺依赖还留着"诚实）。
      *出处：docs/31 §10 第 1、2 问（当年挂起未定）。*

- [ ] **P2-5 Mp4 容器 ALAC vs AAC 判不出**（返回 `null`）：刻意的保守——
      容器下两种编码都有，猜错比显示"未知"更糟。要收窄得读 `alac` atom。
      *状态：**设计决定保留**，只在想收窄时做。*
      *出处：docs/18 §9 第 1 条。*

- [ ] **P2-6 猜你喜欢**（docs/28）：基于 top-15 做关联推荐。用户明说本批不做。
      *出处：docs/28 §5。*

- [ ] **P2-7 docs/29 批 E 观察档**：chroma / spotify 可选组件检测；
      xtractor / vibenet 待"猜你喜欢"定特征需求后再评估。
      *出处：docs/29 §10 第 5 条、§14 插件矩阵。*

- [ ] **P2-8 自动更新**：计划里本就后置到 v2。
      *出处：docs/13 §7。*

- [ ] **P2-17 歌词与封面的原生增强**（docs/80 D5）：beets lyrics/fetchart 插件
      带出的歌词抓取与封面增强随全量解耦退役；播放器侧是否原生重建
      （内置歌词来源、封面补全）待定，不在解耦批次范围内。
      *出处：docs/80 §3/§4 D5。*

---

## P2 质量与覆盖

- [x] **P2-9 CI 已建并已实跑**（2026-10-27）：`.github/workflows/ci.yml` 两个 job——
      `verify`（cargo test + svelte-check + check:deps + check:boundary + proto:check +
      vite build + gen:types:check + e2e）与 `beets`（建 venv → 三个 smoke）。
      用 `windows-latest`：本体只在 Windows 发布，e2e 又用系统 Edge
      （`channel: 'msedge'`），Linux 上没有可比环境。

      **首次实跑（run 40451976473）两个 job 全红**，红的都是同一类问题——
      **"本地有、干净检出没有"的隐式假设**，不是逻辑错误：

      | job | 断在哪 | 根因 | 修法 |
      |---|---|---|---|
      | verify | 编译 `src-tauri` 时 build script 失败 | `bundle.resources` 要 `binaries/aiya-audio-host-*.exe`，那是构建产物（已 ignore），CI 从没构建过 | `npm run build:sidecar` 放进 `test:all` 第一步；`build.rs` 先自检并直接印出解法 |
      | beets | `smoke_apply.py` 第 21 行 | 三个 smoke 把音源写死成开发机的 `D:\MUSIC_Player\test-music` | `beets-tool/tests/_testmusic.py`：真音源优先，没有就现场合成 3 个 1s WAV |

      失败原文（本地复现，删掉 `src-tauri/binaries/` + `touch build.rs`）：
      `resource path 'binaries\aiya-audio-host-x86_64-pc-windows-msvc.exe' doesn't exist`

      **第二次实跑（run 40453817867，提交 f128c39）：两个 job 全绿**。
      `verify` 9 步全过（含 runner 上用系统 Edge 跑完 26 条 e2e）；
      `beets` 三个 smoke 全过——那台机器上没有 `D:\MUSIC_Player\test-music`，
      跑通的同时也证明了合成音源这条路真的可用。

      第二次红的是同一位置但换了个原因：脚本 print 全中文，Windows 的**管道**
      stdout 默认按 locale 编码（英文 runner = cp1252），第一个中文就
      `UnicodeEncodeError`。本地复现：
      `PYTHONIOENCODING=cp1252 python beets-tool/tests/smoke_apply.py`。
      修法见 P2-9 上表第三行之后：job 级 `PYTHONUTF8=1` + `PYTHONIOENCODING=utf-8`，
      脚本里再 `reconfigure` 兜一层。

      **顺带补的诊断能力**：job 日志匿名拉不到（API 403），所以三个 smoke step 都包了
      `Tee-Object` + `::error title=…::`，失败时把最后 25 行贴成注解。注解是公开可读的，
      提交页上直接能看到断在哪一句。

      顺带修的同源问题：`crates/aiya-audio/examples/gen_music.rs` 把输出目录也写死成
      同一个绝对路径（改成 `argv[1]`，默认 `./test-music`）；`.gitignore` 加 `/test-music/`。
      *出处：docs/30 §9「故意没做」。*

- [x] **P2-10 clippy 首跑并清零**（2026-10-27）。装组件后
      `cargo clippy --workspace --all-targets`：1 条 **error** + 约 50 条 warning。
      那条 error 是真问题不是风格：`crates/aiya-audio/src/hls.rs` 拼 ADTS 头时写
      `(0x7FF >> 6) & 0x1F`——左边已经是 `0x1F`，掩码是空操作，`clippy::eq_op`
      是默认 deny，所以 `--all-targets` 直接编译失败。**这条从来没暴露**，因为
      `npm run test` 不跑 clippy。
      处理分两类：
      · 机械改（`unwrap_err` after `is_err`、`loop+match` → `while let`、
        索引循环 → `iter_mut().enumerate()`、`push_str("；")` → `push('；')`、
        `assert_eq!(x, true)` 等）用 `cargo clippy --fix` + 手工收尾；
      · **定性判断的加 `#[allow]` 并写理由**，不照改：`eq.rs` 的 `!(f0 > 0.0)`
        （换成 `<=` 会让 NaN 通过，污染整条 EQ 系数）、两个 `large_enum_variant`
        （音频热路径加一层 Box 不划算 / 每条结果只 move 一次）、
        三处 `too_many_arguments`（参数是 Load + pending_* 状态汇合点，拆结构体
        只是换个位置）。
      结果：**rc=0，0 warning 0 error**；`cargo test --workspace` 336 passed / 0 failed
      （证明机械改动没改行为）。已进 `npm run verify` 与 CI（`check:clippy`）。
      *出处：docs/30 §9「故意没做」。*

- [x] **P2-11 mock 里 `beets.found` 恒为 `true`**（2026-10-27 做掉）：MockBackend 加
      `beetsFound` 字段（默认 true 保住原来预览体验），main.ts 读 `?beets=absent`
      翻成 false，与既有 `?failCmd=` 同一套路。新 e2e 断言收拢形态——"整理库未启用" +
      两个安装按钮，而导入面板 / 维护折叠 /"登记到整理库"按钮**整块不存在**
      （不是禁用，docs/33 的原则）。e2e 26 → 27 passed。
      *出处：docs/34 §6。*

- [x] **P2-12 联网契约场景**（2026-10-27 手动跑过一次）：
      `AIYA_BEETS_ONLINE=1 npm run smoke:proto` → `[5] 联网预览 OK：['album',
      'done', 'progress']`，事件总数 86 → 90，ALL PASS。
      **仍不进 CI**：受 MusicBrainz 限流影响，绿灯会变随机红灯。要跑得手动加这个环境变量。
      *出处：beets-tool/tests/protocol_contract.py §5；docs/33 §4.4。*

---

## 文档

- [x] **P2-13 README「进度与剩余」表过时**（2026-10-27 完成）：原来仍把"批 B / 批 C / 批 D"
      列为待办。实际批 B（rayon 两段式）与批 D（命令面）已完成，批 C（venv 预构建分发）
      **被 docs/33 整体取代**。现在表只留摘要，指向本台账，不再逐条维护两份。
      *出处：`README.md` 进度与剩余一节。*

- [ ] **P2-14 扩展真机与长时走查**：
      docs/23 §7 三条——快捷键 16 动作逐条点、主题×密度目视（紧凑档 42px 行高在 9 列下）、
      960px 最小宽下的队列抽屉；
      docs/28 §5 四条——专辑/艺人详情页参数直达、自跳转失效、推荐页常听 15 首、
      图标工具条 hover。
      docs/77 已补本机 WebView2 的窗控、目录、播放与 DPR1.5 三组持续绘制。
      B4+F7 首测曾有 945.6ms 长帧，独立 30 秒复测稳定且无长任务/可见性变化，首测原因未定位；
      更长时间观察、4K/DPR2 原生持续性能及其他 GPU/平台仍未覆盖，不将像素裁切测试等同设备性能。
      *出处：docs/23 §7；docs/28 §5；docs/77 §17。*

- [ ] **P2-15 AUMID 只做了两处中的一处半**（`f48e2ee` 做了进程级 + 注册表登记）
      **做掉的**：`SetCurrentProcessExplicitAppUserModelID`（在 `run()` 最前，早于
      建窗）+ `HKCU\Software\Classes\AppUserModelId\AIYA.Music.Desktop` 登记
      （DisplayName + IconUri=current_exe）。后者写在运行期而非安装期，因为
      **便携版从不经过 NSIS**，只写安装器则便携版永远没名字。
      **还欠两条**：
      ① 开始菜单快捷方式的 `System.AppUserModel.ID` 属性 —— 这是"任务栏固定项
      能对上号"的那一半，需要 NSIS 里调 COM property store，且 dev 无快捷方式
      根本验不了；**判据**：装一遍后固定到任务栏，重启 exe，固定项不能变成两个。
      ② 卸载不清上面那条 per-user 类键（约 100 字节，不改行为）；要清得加
      NSIS uninstall 钩子。
      **先看浮层的应用名**：若登记已够用（浮层显示 AIYA Music），①可只做"固定项
      不分裂"这一件事；若仍显示"未知应用"，说明壳层只认快捷方式，①变必做。
      **2026-11-04 实测命中后者**（SMTC 浮层显示「未知应用」），①已做——但方案
      从"NSIS 调 COM property store"改为**应用启动自愈**（app_id.rs
      `heal_shortcut_aumid`）：对已存在的开始菜单快捷方式补写属性，装了安装版的
      机器首次启动即修好，升级重装出新的无属性快捷方式也能再自愈；NSIS 里手拼
      COM vtable 或引插件都不值得。**仍欠**：②卸载清键（照旧）+ ①的实际安装
      验证（装一遍后看浮层显示 AIYA Music + 固定项不分裂）；便携版无快捷方式
      保持「未知应用」（已接受的取舍）。
      *出处：微软 AUMID 文档（进程 + 快捷方式两处都要标）；本轮 dev 实测。*

- [x] **P2-16 `mediaKeys` 开关不 gate SMTC**（2026-11-04 压平审计发现，同日拍板销项）：
      **决定**：SMTC 常开、不设用户开关——"系统媒体键"开关连同设置字段、诊断
      `mediaKeys` 组整体退役（旧配置键由 settings 迁移层读时剔除），语义矛盾
      消除。前端 mediaSession 恒全量注册（media-session.ts 的"失焦走主进程
      globalShortcut"为失真注释，已改真：全局媒体键唯一实现是后端 SMTC）。
      SMTC 初始化失败仍走"最近错误"台账。*出处：docs/62 §3；tauri-host ledger。*

---

## 建议顺序（三条路线，按目标选一条）

**A. 想尽快有一个能发给别人装的版本**（最短路径，约 1 天 + 1 台干净机）
`P0-4`（干净机，安装版 + 便携版都试）→ `P0-6`（杀软，紧随其后）→ `P0-5`（soak，可并行）

> `P0-1` 签名**已决定不做**（2026-10-27），并补了便携版作为补偿；
> `P0-2`（源码要约地址）、`P1-2`（死分支）、`P0-3`（CSP）与 `P2-13`（README 表）
> 也已在前面几轮做掉。剩的三条都只有人能跑，agent 只能准备产物与判据。

**B. 想把 beets 能力真正交付出去**（约 2–3 天，需要一台无 Python 的机器）
`P1-1`（真发布）→ `P1-3`（两条轨道）→ `P2-4`（插件依赖，同时决定"摘还是补"）
（`P1-4` 已随 v2 协议闭合，见上）

**C. 想砍掉"看不见的任务"这类长期摩擦**
`P1-5`（任务登记表）——`P2-11`（mock 未装场景）已做，它正是这张表最容易漏的测试

**D. 想让后来接手的人少踩坑**
`P2-9`（CI）与 `P2-10`（clippy）已做；剩下 `P2-14`

---

## 已完成：仓库托管准备（2026-10-27）

用户决定把源码放 GitHub 维护，顺带做了一轮仓库卫生与发布链路的检查。**检查结果比预想
干净**，实测数据如下：

| 项 | 实测 |
|---|---|
| `.git` 体积 | 4.6 MB |
| 跟踪文件数 | 421 |
| 历史最大对象 | `Cargo.lock` 147 KB（无大文件，不需要 LFS） |
| 密钥 / 本地绝对路径 | 0 处（`C:\Users\`、`D:\MUSIC_Player` 都查过） |
| 提交身份 | `AIYA Music <dev@aiya.local>`（不是真实邮箱） |
| 已忽略 | `target/`、`node_modules/`、`.venv/`、`beets-tool/.runtime/`、`dist/`、`binaries/`、`*.sqlite`、`*.log` |
| 大小写冲突路径 | 0 处（Windows 上开发、Linux 上拉取不会撞名） |

修掉的问题：

1. **`.gitignore` 里 `beets-tool/.runtime/` 重复两行**（连注释一起重复）——已去重。
2. **`src-tauri/Cargo.lock` 是死文件**：`src-tauri` 是 workspace member，cargo 只认根
   `Cargo.lock`。它停在 10-23，比根少 4 万字节，纯误导。已 `git rm --cached` + 删除 +
   加进 ignore（附原因注释）；删后 `npm run verify` 仍 exit 0，证明 workspace 确实只用根 lock。
3. **Python 常规产物缺失**：补 `.pytest_cache/`、`*.egg-info/`、`.mypy_cache/`、`.ruff_cache/`。
4. **许可证声明自相矛盾**：`beets-tool/pyproject.toml` 写 MIT，根 README 与
   `SOURCE-OFFER.txt` 说 GPL-3.0-or-later。查了上游——beets 2.14.1 本身是 MIT，
   所以 MIT 在法律上站得住，不是必须 GPL。**用户拍板统一为 GPL-3.0-or-later**。
5. **两个 beets 发布物里都没有许可副本**（选 GPL 后这是硬要求）。
   - `beets-tool/LICENSE` 新增（与根 `LICENSE` 同一份全文）
   - `build_installer.py`：`aiya_beets/data/LICENSE`；顺带把打包改成**临时 staging 目录**，
     不再往源码树写文件（以前每次打包都会在 git 里留一个未跟踪文件）
   - `build_bundle.py`：套件包 zip 根 `LICENSE`
   - 重建验证：`.pyz` 33 KB → **49 KB**；套件包 28.1 MB，zip 内 `LICENSE` 与
     `Lib/site-packages/aiya_beets/data/LICENSE` 都在
6. **CI 与发布**：`.github/workflows/ci.yml`（verify + beets 两个 job）、
   `.github/workflows/release.yml`。

### release 工作流的一个语义陷阱（写进 YAML 注释了）

`beets.rs` 的下载地址是 `…/releases/latest/download/<asset>`，而 `latest` 指"最近创建的
release"。若 beets 单独发过一版（`beets-v*`），latest 就指向它，播放器去那里下别的东西会
404。所以 **`v*` 的 release 里同时挂 beets 两个文件**，让 `latest/download` 永远有效。
资产名 `aiya-beets-installer.pyz` / `aiya-beets-bundle-win-x64.zip` 是 `beets.rs` 里的常量，
workflow 里有一步硬校验名字。

### 刻意没做的

- **签名步骤没有写进 release.yml**。**不是"还没写"，是决定不做**（2026-10-27，
  见 P0-1）：不买证书，SmartScreen 提示如实保留并在 README 与便携包 README.txt
  里写明"更多信息 → 仍要运行"。补偿是同时发便携版 zip。
- **不在 CI 里跑 `AIYA_BEETS_ONLINE=1`**：联网匹配受 MusicBrainz 限流影响，
  绿灯会变成随机红灯。

### release 首跑踩到的坑：中文 print 在 cp1252 管道里崩（2026-10-27）

`build_installer.py` 与 `build_bundle.py` 的进度输出是中文，Windows runner 的
**管道** stdout 按 locale 编码（英文镜像是 cp1252），于是
`UnicodeEncodeError: 'charmap' codec can't encode characters`——两个产物都没打出来。
CI 的 beets job 早先踩过同一个坑（当时靠 job env 解决），release job 漏了 `env`。

**修法两层，缺一层就会在别的路径上复发**：
1. 脚本自己 `sys.stdout.reconfigure(encoding="utf-8")`（`_force_utf8_stdio()`）——
   改的是**已打开**的流。此前 `build_installer.py` 写的是
   `os.environ.setdefault("PYTHONUTF8", "1")`，那是空操作：该变量只在解释器启动前
   有效，脚本里设它时 stdio 早就用 locale 编码开好了。
2. `release.yml` 的 job `env` 设 `PYTHONUTF8=1` + `PYTHONIOENCODING=utf-8`——
   管的是 pip / beets 这些**子进程**（它们继承环境变量，不继承我们的 reconfigure）。

**复现与验证**：`PYTHONIOENCODING=cp1252 beets-tool/.venv/Scripts/python.exe
beets-tool/tools/build_installer.py` —— 修前崩在 `OK …自检版本`，修后 exit 0；
把 `_force_utf8_stdio()` 临时去掉（负向对照）立刻复现同一个栈。

---

## 附：本文没列的东西，以及为什么

- **`src-tauri/src/lib.rs` 3127 行 / 68 条命令** —— 这是真实的结构债，但它是
  **重构**不是**收尾**，不进本表；结论见 docs/36 的结构评估。
- **`PowerInfo` / `StreamsInfo` 仍在 DTO 里**：UI 不再显示但后端还在采集，
  日志与将来的自检页要用，留着是对的。*（docs/34 §6）*
- **`beets_item_id` 这个名字**：只有一个 provider，改名成本 > 收益，拍板保留。
  *（docs/33 §10.3 第 6 条）*
