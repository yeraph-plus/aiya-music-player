# 80 · beets 全量解耦计划（2026-12-29）

类型：计划
状态：closed（2026-12-29 R1–R6 全部执行 + R7 审查修复批，CI 全绿：R2/R3 run 52507167067、R4 run 52520182634、R5 run 52550855566、R6 run 52554823203；beets-v* tag 首发为独立发布动作，须在 dist 重打包后执行，不影响批次关闭。剩余项见 docs/35）
关联：supersedes docs/33 的"beets 是增强"边界声明；承接 docs/35 收尾账本相关项；
引用 51/53/54/55/58/73/79

## 1. 目标

2026-12-29 决策：beets 与播放器解除全部集成。目标态分两头：

- **播放器**：代码、数据、UI、门禁、发布物中不再存在 beets。播放器是纯
  本地播放器：自带扫描、内置索引、内置标签编辑，无外部工具依赖。
- **beets-tool**：作为**仓库内的完全独立子项**保留（`beets-tool/` 目录不动），
  独立运行、单独发布，与主应用之间没有协议交互、没有安装链、没有数据交换。
  既有适配成果（协议 v2、插件管理、外置二进制链、套件包构建、冒烟门禁）
  作为子项自身的能力继续存在。

"增强不是依赖"（docs/33）升级为"不存在集成"。本文档是这一决策的登记与
执行拆分。数据库口径（同日确认）：应用表内的 beets 遗留数据不影响运行、
无害，不做迁移；新安装的库不含 beets 相关表与列即可。

## 2. 现状盘点（2026-12-29 实测）

### 2.1 Rust 侧

| 位置 | 内容 | 处置方向 |
|---|---|---|
| `crates/aiya-beets-client/` | 协议 v2 客户端（发现/起进程/NDJSON 会话） | 整 crate 删除 |
| `crates/aiya-beets-store/` | enrich.db 派生数据（独立 SQLite，建表/同步/查询） | 整 crate 删除（数据处置见 D2） |
| `crates/aiya-host-core/src/beets.rs`、`enrichment.rs` | BeetsHost trait、安装注册表、enrichment 编排（两壳共用） | 编排层删除，trait 退役 |
| `src-tauri/src/commands/beets.rs` | 25 条 `#[tauri::command]`（status/preview/apply/install/uninstall/query/enrichment 等） | 整文件删除，lib.rs 装配面收缩 |
| `crates/aiya-server/src/{enrich,host,ipc,main,scan,state}.rs` | Web 壳的 beets/enrichment 路由与状态 | 随壳清理 |
| `protocol/`（仓库根镜像） | 协议 v2 镜像 + sha256 | 删除（工具侧契约见 D4） |

### 2.2 数据关联（最重的一块，不是删 crate 能带走的）

`aiya-data`（核心库）存在字段级分工，这些列的写入权一半在 beets 同步手里：

- `genre`（0003 迁移由 beets_sync 迁入；`smart.rs` 注明"beets 的角色只是供数据"）
- `codec`（编码名是 beets 同步的领地，扫描器刻意留 NULL，Web 宿主在用）
- `availability`（扫描器与 beets 对账共写，解除后只剩扫描器一侧，无需改）
- `repo.rs` 为 beets 查询页提供的只读路径入口（track_refs_by_path 一族）
- `artwork.rs` 的 stage+link 兼容入口注释标注供 beets 导入使用
- `db.rs` 0009 断言"应用库不许出现 beets 的表"——该防线随解耦自然成立，
  断言与注释按现行事实改写

schema 无迁移链（C8）：**已存在的列不删、不迁移**，只重定义写入者或停写。

### 2.3 UI 侧

`BeetsView` + `InstallPanel`/`OrganizePanel`/`IndexPanel` 三面板；
`beets-session`/`beets-query`/`beets-config` 三个 store；`styles/beets.css`；
i18n `domains/beets.ts`；Sidebar/Header/Toolbar/SettingsPanel 入口；
`ui.svelte`（66 处引用，含 beets 页路由，退役走 `RETIRED_PAGES` 换算，
先例 radio→live）；`lyrics.svelte` 的 beets 依赖；mock 后端 51+66 处；
`ipc/generated/` 中 `Enrichment*` 与 beets DTO（ts-rs 导出，随 Rust 删除重生成）。

### 2.4 门禁与发布

- npm：`smoke:beets/maint/proto/config/catalog/bins/uninstall/lock/enrich` 九项、
  `proto:check`、`beets:bundle/installer/release`；`check:boundary` 的
  "核心链路不依赖 beets"断言改为"全 workspace 无 beets crate"。
- `verify` 与 CI 含上述门禁，需同步收缩。
- `release-beets.yml`（`beets-v*` tag，独立发布通道）保留并改造为 CLI 发布。

### 2.5 beets-tool（独立发布单元，保留）

`beets-tool/`（Python 包 `aiya_beets`）：cli/cmds、plugins.json 单一事实源、
bins 外置二进制链、install/uninstall 四道闸、build_bundle 套件包构建。
这些能力转入"独立 CLI"叙事后继续有效，改动集中在入口形态与发布物（§4 D3）。

## 3. 能力退役清单（用户可见的功能变化）

解除集成后以下能力从播放器消失，是否由播放器原生重建不在本批范围：

1. beets 索引查询页（beets 查询语法检索）
2. Organize 整理（inbox 导入 → beets 规则重排目录）
3. enrichment（xtractor 情绪/能量等派生标签及其筛选）
4. beets 同步带来的 genre 回填与 codec 标注（见 D1）
5. lyrics/fetchart 插件带出的歌词与封面增强

播放器保留：文件扫描、内置索引、播放全链路、歌单、直播、广播、Web 壳。

## 4. 待决项（2026-12-29 已全部裁决）

- **D1 主库数据项归属**：裁决为"移除 beets 专属项，应用自有项保留"。
  实测修正：`genre/genre_norm` 是扫描器自有字段（文件标签为唯一来源，
  扫描即写），与 beets 无关，保留；`codec` 列在本树中实际**无任何写入者**
  （beets 对账写入路径只剩注释与测试桩，无实现），列保留（TrackAudio/Web
  壳在读）、新扫描恒 NULL、存量值无害；`beets_item_id` 是唯一 beets 专属列，
  从新库 schema 移除（全仓无代码读写它，仅注释提及）。
- **D2 enrich.db 派生数据**：随 `aiya-beets-store` 删除；用户数据目录中的
  既有 `enrich.db` 文件留盘不主动清（卸载式退役，不碰用户数据）。
- **D3 独立子项形态**：beets-tool 以仓库子目录保留，独立发布通道
  （`release-beets.yml`，`beets-v*` tag）不变；发布物形态维持套件包
  （embeddable Python + site-packages + 外置 bin + 启动器 exe），PyInstaller
  单文件不采用（beets 插件动态导入、data 资源与外置二进制的自指路径风险
  集中，与既有构建链冲突）。
- **D4 协议 v2 与 serve 模式**：播放器侧必删（client、镜像、proto:check）；
  工具侧 serve + v2.schema.json **保留**——属适配成果，作为 CLI 的进程
  模式留作接口。
- **D5 歌词与封面**：随 beets 退役；播放器侧原生替代登记 docs/35 账本。
- **D6 播放器配套语义**：`AIYA_BEETS_PROFILE=index` 索引家、"宿主记入口"
  安装握手随集成退役；CLI 只留用户库（workbench）一家。

## 5. 批次拆分

执行约束（工作区 AGENTS.md，2026-12-29）：本地仅 `npm run dev:ui` 调界面；
全部 cargo/打包/门禁验证走 GitHub Actions，每批以 CI 全绿收口。批次顺序
保证每批推送后仓库可编译、门禁自洽，不留跨批的中间破态。

- **R1 数据项清理（2026-12-29 已执行，CI 验证待跑）**：`0001_init.sql` 移除
  `beets_item_id` 列（迁移按 user_version 顺序跳过、无内容校验，既有库不受
  影响，符合"新安装无这部分表即可"的裁决）；db.rs 移除 0009"应用库不许出现
  beets 表"断言（beets 模块随解耦不再存在，防线前提消失）；删除
  `save_artwork` 死入口（beets 导入专用，生产零调用，测试改走 stage+link）；
  重写 scanner/repo/facets/ids/smart/artwork 中把 beets 描述为现行协作方的
  注释（交付物文风：现在时陈述现状）。验收：CI cargo test 全绿；本地
  check-style 0 命中。
- **R2 Rust 侧拆除（2026-12-29 已执行，CI 全绿 run 52507167067）**：删
  `aiya-beets-client`、`aiya-beets-store` 两 crate 与 workspace 声明；host-core 收缩（beets/enrichment 出口、InstallRegistry、
  adopt_legacy_settings 迁移段）；commands/beets.rs 与 lib.rs 装配收缩；
  aiya-server 六文件清理；DTO 删除后 `gen:types` 重生成；`protocol/` 镜像
  删除；**吸收自 R1**：repo.rs 的 beets 服务入口
  （`online_files`/`online_paths`/`path_key`/`track_ids_by_paths`/
  `resolve_paths_aligned`——调用方在 host-core 与 server，须与调用方同批删除
  以保持每批可编译）。验收：CI cargo test + clippy -D warnings +
  gen:types:check 全绿；workspace grep 无 beets crate 残留。
  执行偏差：aiya-host-core 整 crate 删除（三个成员模块全为 beets 编排），
  通用工具 `proc.rs`（reveal_in_explorer/no_window）搬入 src-tauri；
  `refresh_state` 命令归 commands/app.rs；事件通道 `beets:import` →
  `library:refreshed`；ci.yml Linux job 测试集剔除已删三 crate；
  Cargo.lock zbus 5.19.0→5.19.1（RUSTSEC-2026-0724）；ipc.rs dispatch
  区域因臂删除状态机留孤儿括号，从 R2 前有效版本重建。
- **R3 UI 拆除（2026-12-29 已执行，CI 全绿 run 52507167067）**：BeetsView、三面板、三 store、beets.css、i18n 域、
  mock 后端段、Sidebar/Header/Toolbar/SettingsPanel 入口、beets 路由
  （RETIRED_PAGES 换算 + zod 枚举收缩）、lyrics.svelte 的 beets 分支。
  验收：svelte-check 0/0；`dev:ui` 全页目视无死链；test:e2e（CI）全绿。
  执行偏差：e2e 规格三文件（route/dev/kit/configuration）的 Beets 用例
  与 R3 源码同批清账，页脚断言改单项。
- **R4 门禁与脚本收缩（2026-12-29 已执行）**：九项 smoke、proto:check、beets:* 脚本下线；
  `check:boundary` 断言升级为"全 workspace 无 beets crate"；`verify` 与
  CI workflow 同步；package.json/scripts 收敛。验收：CI `verify` 等价集
  全绿；负向验证——临时引入一个 beets 引用被 boundary 拦截后撤销。
  执行记录：package.json 删 12 条 smoke/beets 脚本与 proto:sync/check，
  verify/test:all 同步收缩；`tools/proto-sync.mjs` 与 `protocol/` 整目录
  （镜像 + meta + README）删除；ci.yml beets job（9 步，150 行）下线，
  头部注释重写；check-boundary 升为三道门禁（旧路径含 protocol/ 不许回来、
  workspace members 无 beets crate、播放器 crate 依赖清单无 beets 工具），
  负向验证三组（旧目录/members/crate 依赖）各拦 + 撤销恢复实测通过；
  beets-tool/README.md 的 npm 命令引用改为本目录直接调用（脚本下线的
  直接后果）；仓库 AGENTS.md §2.2 命令表与 §2.3 基线描述同步。
- **R5 beets-tool 独立 CLI 化（2026-12-29 已执行）**：按 D3/D4/D6 改造入口与发布物；
  `release-beets.yml` 改为 CLI 包发布，冒烟改为 CLI 自检（安装链九项
  冒烟中仅保留 CLI 自身仍成立的项）。验收：CI 产物下载解压后 CLI 自检
  通过；`beets-v*` 首个 tag 实发一版。
  执行记录：索引家整体退役（cfg.py 双家模板/自检闸/占位目录/口径重建删，
  `AIYA_BEETS_PROFILE` 概念退场）；enrich/query/fields/index_import 协议
  命令与 enrichItem/enrichDone/indexDone 事件、QueryRule/Stage enr+idx/
  Session 前缀同步收缩（schema 3 无对端，版本号不因收缩而变，SCHEMA_SHA256
  重算）；cmds/enrich.py、cmds/query.py、tests/smoke_enrich.py 删除。
  **Essentia 保留**（用户拍板）：xtractor 改挂 workbench 家——plugins.json
  `indexForced` 泛化为 `forced`（schema 2→3，仅 xtractor 保留 write:no 安全
  闸），cfg 渲染/ensure_config 外科式同步 `xtractor:` 段（write:no +
  essentia_extractor 绝对路径 + 提取档位），xtractor 命令跑前对落盘结果
  自检 write:no；特征入库可查询、音频文件永不回写。config_contract 重写
  为单家契约（10 组），catalog_contract 改 forced 语义；本地八项测试 +
  comment-gov 全绿（本机重建 beets-tool/.venv，Python 3.13）。release
  notes 与工作流/README 去宿主握手叙事，改手动下载解压。beets-v* tag
  首发待用户执行（发布是不可撤销动作）。
- **R6 文档收尾**：AGENTS.md §3 C9/C10/C12 重写为"无集成"约束（§5.3
  流程），§1.1 目录表、§2.2 命令表收缩；docs/33 状态改 superseded-by 80；
  docs/35 账本登记 D5 遗留与本批收尾；README 相应段落更新。
  验收：check-style:strict 全绿，无悬空引用。
  执行记录：C9/C10 重写为"与外部工具零集成"与"分发只含播放器自身"
  （C12 发布基址覆盖随安装握手退役整条删除，约束编号止于 C11，§4.2
  可注范围同步）；§1.1 目录表删 aiya-host-core/aiya-beets-client/
  aiya-beets-store/protocol/ 四行，§1.2 依赖图与边界条目收缩为单家形态；
  README 重写（功能/下载/架构/技术栈/Web 版五段去 beets，剩余零命中）；
  crates/README crate 表与依赖清单收缩；contracts/README 退役标注；
  src-tauri/README 删 beets 工具桥行；ui/README 删 Beets 页与 beets=absent
  场景描述；preview.spec 页面清单 13→12（page=beets 经 RETIRED_PAGES 落
  settings，负向守卫 route.spec 保留）。docs/33 状态改 superseded-by 80；
  docs/35 登记本批收尾、P1 分发链节标注退役、P2-3/P2-4 标存档、新增
  P2-17（歌词与封面原生替代）。  验收：check-style:strict 0 命中（293 文件）；仓库 grep 审计——beets 命中
  覆盖面（2026-12-30 R7 审查修正）：R6 当时的"仅存 beets-tool/与历史文档"
  结论不成立，Docker 发布面有五处漏网（Dockerfile/compose.yaml/
  docker-image.yml/.dockerignore/docker-beets 载体，见 R7）；其余命中为
  退役机制代码（zod 只读枚举 + RETIRED_PAGES + route.spec 负向守卫 +
  check-boundary 门禁本体）与本地生成物。
- **R7 审查修复（2026-12-30 已执行）**：双代理全批审查后的修复批，三个
  来源——①**Docker 发布面**（R2–R6 六批的漏网之鱼，CI 无 docker job 故
  未暴露）：Dockerfile 删 `COPY protocol/`（build 必失败的 blocker）、删
  beets-bundle 阶段与 `AIYA_BEETS_BUNDLE`（Rust 侧消费方已随 R2 删除）、
  摘除提取器专用的 Qt5/ffmpeg/chromaprint apt 层；docker/beets/ 四件载体
  （108MB，git 跟踪）随阶段删除；compose.yaml/docker-image.yml/
  .dockerignore 旧叙事改写。②**beets-tool 安全与文案**：cfg.py
  `_XTRACTOR_SECTION` 正则加 `\n?`（无尾随换行的手改文件必须整段恢复，
  否则 sub 残留旧 `write: yes` 成重复键、YAML 取后者 = 安全闸失效）；
  xtractor.py 落盘自检从"搜到 write: no"加固为"write 键恰一次且取值
  no"（重复键防御）；config_contract [9] 补无尾换行篡改负向用例；
  doctor 的 missing_deps 计数改读 `missingDeps`（原键名打错恒显 0）；
  schema 清无生产者残留（Stage -= pluginInstall、Session 前缀 -= plug，
  市场实现 2026-11-13 删命令时的漏网）、description 计数与镜像叙事清账
  （15→11 / 20→16 / $id v2→v3），SCHEMA_SHA256 重算
  （68526db59adf19e452aaa7a5e0711987c3355424de6a59e88005bc599f524723）；
  README 删 smoke_enrich/market.py 引用与双家叙事；src 内"索引家"注释
  残留 6 处清账；plugins.py 删无调用方的 bin_target；cli serve help 与
  release notes 协议版本对齐 v3。③**登记修正**：check-boundary 头注
  两道→三道；本文件 R6 审计结论修正。验收：beets-tool 八项测试 +
  comment-gov 全绿（含新增负向用例）；dist 重新 build_bundle（旧包是
  R5 前代码，按现状发 tag 会把双家逻辑发出去）。
  遗留：docker build 全链路本地无验证手段，首次 container-v* tag 时由
  docker-image.yml 实测。

## 6. 总验收

- 播放器：CI 全绿（test:all + test:e2e + test:e2e:http + fmt + clippy +
  gen:types:check + style）；发布包不含 beets（现状本就如此，复核即可）。
- 检索断言：全仓库（含 ui、tools、docs 引用面）`grep -i beets` 的命中
  仅存在于 beets-tool/ 与历史文档（编号文档不改写历史）。
- beets-tool：独立 tag 发布，CLI 自检通过，与播放器仓库零交叉引用。

## 7. 风险与实施注意

- 本地无 cargo 验证手段，每批一次 CI 往返才能暴露编译错——批次内改动
  需一次推全，避免半截提交烧 CI 轮次。
- `aiya-data` 的字段级关联（2.2）是隐蔽破态点：R1 不收干净，R2 删 crate
  会在 ci 处连环报错；R1 验收含 repo/scanner 全量测试。
- 协议镜像删除后 `proto:sync`/sha 门禁若残留会在 CI 直接红——R4 先删
  脚本再删文件，顺序不能反。
- ts-rs DTO 删除必须同批重生成桶文件，否则 gen:types:check 与 mock 双红。
- 路由退役走 RETIRED_PAGES 既有机制，zod 枚举收缩时校验失败会丢整份
  UiState（docs/52 先例），需按同一先例处理。
