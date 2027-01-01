# 84 · 歌单文件整理（移动/拷贝/导出）调研与实施计划（2026-12-30）

> 类型：调研 + 实施计划　状态：**v3 已审定开工**。后端批次已落地并 CI 全绿
> （2026-12-31，提交链 ff2e79e→b63457f→f372d32→3cd2cf9，全绿 run
> 52953513404：单测 + clippy -D warnings + 契约生成物一致 + 文风门禁 +
> 双 e2e + Linux 跨平台 + cargo-audit）。UI 批次（入口/弹窗/mock/i18n）
> 未动工。
> v3 变更（用户拍板）：清洗与入库逻辑对齐——沿用 `playlist_repo::sanitize_name`
> （trim + 按字符截断 80），磁盘层扩展非法字符 `_` 替换（见 §1-4）。
> v2 变更（用户拍板）：①拷贝原语改用 **fs-more**（复核 docs.rs 源码后成立，
> 但挖出一条 mtime 命门，见 §1-1）；②**不切 windows 分支，代码跨平台**
> （曲库内文件移动成为一等场景 + Linux 兼容诉求）；③"移动完成后直接触发
> 曲库扫描"拍板确认。
> 关联：docs/79（命令域拆分）、docs/52（吐司与弹窗通道约定）、0003（动态歌单）。

## 0 · 前提事实（两轮调研汇总）

1. **kit 里已有进度条**：`ui/src/components/ui/Progress.svelte`（k-Progress，
   bits-ui Progress.Root，sm/md + indeterminate，扫描与导入在用）。弹窗内
   直接复用。Toast（`stores/notify`）是纯文本 2.6s 自动消失，不承载进度——
   任务面板以弹窗为主、吐司只报起止与结果摘要。
2. **docs/82、83 已被在线歌词占用**，本篇顺延为 **84**。
3. **分支（v2 拍板）**：不切 windows 分支，直接在 main 上做，代码跨平台。
   落点见 §2-4：搬运引擎下沉 `aiya-data`，被 CI 的 linux-test job 真测
   （该 job 跑 `aiya-data`/`aiya-dto` 全量 + cfg(unix) 用例；src-tauri 本就
   只在 windows job 编译）。

## 1 · 调研结论

### 1-1 拷贝原语：fs-more + filetime（v2 改判，含一条 mtime 命门）

复核 docs.rs 源码后的逐项结论：

- **冲突策略**：`CollidingFileBehaviour` 只有 `Abort | Skip | Overwrite`，
  **无改名变体**。`(1)` 顺序改名必须由我们做——但这不推翻选型：改名发生在
  **计划阶段**（目标路径先枚举出空位），fs-more 侧一律设 `Abort` 当保险丝
  （运行期撞上 = 计划有 bug，宁可响不可静默覆盖）。
- **移动回落**：`move_file` 先 `std::fs::rename`（同卷，mtime 天然不动），
  失败（跨卷/跨挂载点）自动回落 copy+delete——跨盘回落与错误分类替我们
  写好了，这是 fs-more 真正买到的东西。
- **mtime 命门（源码核实，docs.rs src 页）**：`copy_file_with_progress`
  写完数据**只 flush + 回调，无任何时间戳处理**——目标 mtime = 拷贝时刻。
  crate 自己的 TODO 也承认进度拷贝用不了 `std::fs::copy`。后果：P1 扫描
  对账靠 **(size, mtime) 完全相等**匹配 relocate——不补 mtime，**曲库内
  跨盘移动会全部对不上账**：旧行标 missing、新路径重复插行（新 id）、
  歌单引用断链。静默失败、界面一切正常，是本项目最疼的那类坑。
- **第二处平台坑**：`std::fs::copy` 在 Windows（CopyFileW）保留 mtime，
  **在 Unix 不保留**。Linux 兼容要求下不能赌平台行为，必须显式补。
- **解法（每文件 3 行）**：`fs::metadata(src)` 取 mtime → fs-more 搬运 →
  `filetime::set_file_mtime(dst, src_mtime)`。`filetime` 是该用途的事实
  标准 crate（零依赖、跨平台），同 fs-more 一起进 Cargo.toml。
- **取消**：fs-more 无取消钩子 → 取消检查点放**文件之间**（本来的粒度），
  进行中的单个文件让其跑完再退出。
- **净评估**：fs-more 承担单文件搬运（rename→copy+delete 回落 + FileError
  分类 + 字节级进度回调），我们承担冲突枚举 / lrc 跟随 / 任务循环 / 取消 /
  mtime 收尾。比第一批"全手写"少 ~40 行 IO 细节，多 2 个轻依赖，代价是
  **mtime 恢复必须写进引擎注释当契约**（谁改掉谁毁掉扫描对账）。成立。

### 1-2 不做子进程/独立进程封装（不变）

- `aiya-audio-host` 独立进程的动机是 WASAPI/引擎隔离，不是"长任务要进程"。
- 与现有扫描同构：`refresh.rs` 的 `scanning`/`scan_cancel` 双 `Arc<AtomicBool>`
  模式照搬；执行线程 `tauri::async_runtime::spawn_blocking`。
- 应用退出 = 任务终止，如实文档化。

### 1-3 移动语义（v2 补强）

- `crates/aiya-data/src/scanner.rs` L412 起已有**改名/移动对账**（P1
  relocate）：行主键 id 不变、只更新路径字段、availability 翻回 online，
  歌单引用与播放统计全保留。多候选（0 或 ≥2 条同 size+mtime）不猜。
- **用户拍板**：移动完成后**直接触发曲库扫描**（前端调既有 `library_scan`），
  对账即时性 = 一轮扫描时长，不做 DB 直写路径。
- mtime 由 filetime 显式恢复（§1-1）→ relocate 的匹配在**两平台、两条路径**
  （同卷 rename / 跨卷回落）都成立。曲库内移动 = 一等场景，落地就是
  "搬完 → 扫描 → 自动对账"，零新代码。
- 移动到扫描根外（U 盘）：行标 missing，语义正确（文件离开曲库）。

### 1-4 冲突与命名

- **文件同名**：策略二选一 `skip | rename`。rename = `name (1).ext` 起递增
  枚举到首个空位，顺序追加；不覆盖、不哈希后缀（与资源管理器一致）。
- **文件夹同名**：合并（复用现有目录，不询问）；二次导出同一目标 = 增量补齐。
- **lrc 跟随**：音频改名则 .lrc 同步改名（随身听上词曲不分离）；.lrc 自身
  冲突同策略。
- **歌单名 → 文件夹名清洗（v3 拍板：与入库对齐，`_` 替换）**：
  入库的唯一现成清洗是 `playlist_repo::sanitize_name`（`aiya-data/src/playlist.rs`
  L57）——`trim` + **按字符截断到 `MAX_NAME_CHARS = 80`**（防 UTF-8 多字节
  切半），**不含**文件系统非法字符处理——它只写数据库、从不上磁盘，而
  歌单名今天就能合法含 `\/:*?"<>|`（建单/导入都不拦），落盘必然撞 Windows
  文件名规则。对齐方案：**不另起炉灶**，磁盘层做一层组合扩展
  `sanitize_disk_name`：
  1. 复用 `sanitize_name`（trim + 截断 80，同一常量同一行为）；
  2. 在其输出上追加磁盘层：`\ / : * ? " < > |` → `_`；尾部点/空格剥离；
     保留设备名（CON/PRN/AUX/NUL/COM1-9/LPT1-9，带不带扩展名都算）前加 `_`。
  放在 `playlist.rs::sanitize_name` 旁（同一模块便于同改），单测覆盖：
  入库语义原样通过（普通名、80 字符截断、多字节字符）、磁盘层追加语义
  （每个非法字符、尾点、设备名、截断后再清洗的边界——先截断后替换可能
  把 `_` 又推进尾点区，用例钉死顺序）。
- **missing 条目**：只搬磁盘上真实存在的文件；missing 计 skip 入汇总。
- **空歌单**：入口前置校验，直接 toast，不开弹窗。

### 1-5 全局单任务（前后端双闸）

- **后端闸（真源）**：`AppState` 加 `Mutex<Option<JobHandle>>`（jobId +
  cancel 原子量 + 阶段）。再启任务 → `E_FILE_JOB_BUSY`。
- **前端闸（体验）**：任务进行中所有入口可点，点击打开/聚焦同一弹窗
  （进度从 `file_transfer_state` 回填，应对窗口重开）。
- **取消**：弹窗取消按钮 → 置原子量 → 文件间检查点退出。已搬完不回滚，
  汇总如实报"取消，已完成 N"。

## 2 · 实施计划

### 2-1 命令面（新建 `commands/files.rs`，3 条命令 + 2 个事件）

- `file_transfer_start(scope, targetDir, mode, includeLyrics, namePolicy)`：
  `scope = { kind: 'playlist', id } | { kind: 'tracks', ids }`（歌单右键与
  未来曲库多选共用同一条命令）。返回 `{ jobId, planned }`。
- `file_transfer_cancel(jobId)` / `file_transfer_state(jobId)`。
- 事件 `files:progress`（每文件一帧）+ `files:done`（receipt：copied/moved/
  renamed/skipped/failed 计数 + 失败明细）。
- 目录选择复用 `tauri-plugin-dialog` folder picker，走 playlist_import 的
  spawn 线程范式（blocking API 主线程死锁）。**真机反馈改版（2027-01-02）**：
  系统选框不再是唯一入口——UI 先开应用内「目标目录」弹窗（粘贴/输入路径 +
  「浏览」键才发起系统选框回填），受理在 `fileTask.acceptTarget`；入口闸
  （占用/空态）在开弹窗前拦。后端命令与 capabilities 零改动。
- 装配红线：`lib.rs` 注册 + `tests/ipc_contract.rs` 的 `COMMAND_SRC` 加新
  文件；DTO 进 `aiya-dto`（ts-rs 生成物）+ mock/backend.ts + client.ts 三处同步。

### 2-2 目标布局

- **歌单右键的 移动/拷贝**：文件平铺进 `targetDir`（整理语义，不带歌单名文件夹）。
- **歌单页"导出歌单"**：`targetDir/<歌单名清洗>/`（一级文件夹，同名合并）。
- **动态歌单**：按入口时刻 rule_json 求值结果执行（"导出这份当下"）。

### 2-3 UI

- 入口 ①：Sidebar 歌单右键菜单（`playlistMenuItems` 加两项：拷贝文件到… /
  移动文件到…）。
- 入口 ②：歌单页（TrackListPanel 歌单视图）"导出歌单"。
- 全局 `FileTaskModal`（Dialog kit + k-Progress + 计数文本 + 取消 + 失败
  明细折叠 + 完成汇总 +「打开目标文件夹」）。`proc::reveal_in_explorer` 是
  explorer.exe 专属：非 Windows 返回 false，UI 据此隐藏按钮（v1 不做
  xdg-open）。
- i18n 键落 library/shell 域，中英两份。

### 2-3b 目标目录弹窗与 receipt 改版（2027-01-02 真机反馈）

- **统一目标目录弹窗**：拷贝/移动/导出歌单共用同一个 `pickTransferTarget`
  弹窗，mode 由入口传入（标题体现，用户不可改），弹窗内可改全部选项——
  携带歌词开关（歌词 = 源侧同目录同名 .lrc，与 `aiya-data::lyrics` 同一
  策略；应用不另存歌词缓存，即"歌曲同位置的歌词"）+ 重名冲突策略
  （重命名(1)/跳过）。路径粘贴/手输，「浏览」键发起系统选框回填。
- **receipt 拆行 + 明细列表**：废弃「成功 N 首 · 改名 R · 跳过 S · 歌词 L」
  点串，改成分行主句（成功拷贝了 N 个文件 / 成功移动了 N 个文件，mode
  分支）+ 次行（携带歌词 N 份，有才显）+ 改名 li 列表（`A.flac → A (1).flac`）
  + 跳过 li 列表（显示名）。DTO `FileTransferDone` 的 `renamed`/`skipped`
  计数换成明细列表（计数 = 列表长度，两处表达同一件事必然打架）；
  `FileTransferRename { from, to }` 新增。引擎 `build_plan` 收集
  `skipped_files`（missing/同名撞车/词撞车，显示名），`run_transfer` 收集
  `renamed_files`（源名 → 目标名）。

### 2-4 执行体（v2 改：引擎下沉跨平台 crate）

- **搬运引擎 = `crates/aiya-data/src/transfer.rs`**：任务循环（预检 → 逐
  文件：存在性 → 冲突裁决 → fs-more 搬运 → filetime 收尾 → lrc 跟随 →
  进度回调 → 取消检查点 → 汇总）+ 纯函数（`sanitize_name` / `next_free_name` /
  `plan_lrc`）。**临时目录集成测试直接进 linux-test job，双平台真跑**——
  这就是 Linux 兼容的落点，不是口头的"不用 Windows API"。
- `commands/files.rs` 只留命令壳：JobHandle 管理 + 事件转发 + scope 解析。
- 引擎注释钉一条契约：**mtime 恢复是扫描对账（P1 relocate）的前置条件，
  删除 = 曲库内移动静默断链**。

## 3 · 为什么这样

- **fs-more 而非全手写**：跨卷回落与 IO 错误分类是它替我们写好的部分；
  冲突枚举/取消/mtime 本来就在我们这层。总复杂度下降。
- **filetime 而非赌平台行为**：Windows fs::copy 保 mtime 是平台巧合不是
  契约，Unix 根本不保；对账正确性必须显式保证。
- **引擎下沉 aiya-data**：docs/79 的域分层（数据/文件域逻辑归 aiya-data）+
  Linux CI 真测覆盖，一举两得。
- **移动走扫描对账不走 DB 重写**：P1 relocate 是存量机制；path_key 折叠是
  平台分叉真源，DB 直写等于再造一份折叠逻辑。

## 4 · 验证计划

1. **aiya-data transfer 集成测试（CI 双平台真跑）**：同"卷"移动（tempdir 内
   rename）、跨目录回落、mtime 恢复断言（搬后 dst mtime == src mtime）、
  冲突 skip/rename 枚举、同名文件夹合并、lrc 配对改名、清洗边界（与
  `sanitize_name` 对齐的原样用例 + 磁盘层追加用例 + 先截断后替换的顺序
  钉死）、取消检查点、receipt 计数。
2. CI：linux-test（引擎）+ windows job（命令面装配）+ clippy + e2e（mock 面）。
3. 真机冒烟（Windows 开发机）：同盘/跨盘拷贝；同盘/跨盘移动后触发扫描、
   歌单引用存活（relocate 生效）；携带歌词（音频改名 lrc 同名）；冲突两
   策略；同名文件夹合并（二次导出增量）；取消中断；歌单名含非法字符；空
   歌单；exFAT U 盘落盘；任务占用时第二入口聚焦弹窗。

## 5 · 拍板状态

1. **分支**：✅ 已拍板——不切 windows 分支，main 上做，代码跨平台。
2. **清洗替换符**：✅ 已拍板——`_` 替换，且与入库清洗对齐：沿用
   `playlist_repo::sanitize_name`（trim + 截断 80），磁盘层仅追加非法字符/
   尾点/设备名处理（§1-4）。
3. **移动即时性**：✅ 已拍板——移动完成后直接触发曲库扫描。

## 6 · 后端落地补记（2026-12-31）

四轮提交链与每轮 CI 实报（全部按 annotations 修，无盲改）：

- **ff2e79e**（引擎+DTO+命令壳+装配）：容器 Linux 实测抓出三个真问题——
  ①`copy_file`/`move_file` Ok 类型不同不能直接 match 合并（E0308）；
  ②`filetime::set_file_mtime` 已弃用，改 std 1.75+ `fs::set_times`
  （顺带少一个依赖）；③**失败明细被 `continue` 吞掉的静默 bug**（
  `transfer_one` 的 Err 从未写入 summary——与本项目"静默失败"黑历史同款，
  容器测试的价值实证）。clippy 修 3 处 `cloned_ref_to_slice_refs`。
- **b63457f**：首轮 CI（52950521512）实报 `new_client_covers_every_registered_command`
  ——**注册命令必须全部有 client.ts typed 入口**，纯后端提交也会被拦；
  补 files 域三个入口（scope 形状/Busy 语义/移动后触发扫描归属写进注释）。
- **f372d32**：第二轮两个 job 同挂 `every_ui_command_is_routed_or_desktop_only`
  （aiya-server 契约）——UI 新调用必须登记 DESKTOP_ONLY（web 无本地文件
  系统能力）；顺带修 `map().unwrap_or(false)` → `is_some_and`。
- **3cd2cf9**：第三轮 clippy 实报 `too_many_arguments`（8 参数超阈值 7）——
  按"复合参数收 Json"的仓库约定把四个可选项收进 `options: Option<Json>`，
  client.ts 改 options 对象直传。
- **终态 run 52953513404 全绿**：Windows 主 job（单测/clippy -D warnings/
  契约生成物一致/注释文风门禁/mock+HTTP 双 e2e）+ Linux 跨平台（含
  cfg(unix)）+ cargo-audit。

遗留到 UI 批次的接线：歌单右键菜单两项、歌单页"导出歌单"入口、
FileTaskModal（Dialog+Progress kit）、i18n 两域、mock/backend.ts 的 mock、
files:progress/done 事件订阅（events.ts）。

## 7 · UI 批落地补记（2026-12-31，提交 e9303bc→151d541→6e37f6b，全绿 run 52973516607）

- **审查批次**（子代理复审后端批）：6 项发现全部修复（folder 回传清洗值 /
  退出语义注释 / build_plan 挪进持锁段 / **taken 集合 Windows 大小写归一**
  ——同批 a.flac 与 A.flac 是同名撞车，原实现会计划出同义异名目标 /
  lrc Skip 计入 skipped / 组合顺序用例）；另补 `file_transfer_open_target`
  （打开目标文件夹，复用 RevealResult 形状免 TS 重生成）。
- **UI 批**：`stores/fileTask.svelte.ts`（单任务 UI 镜像：pickFolder → 受理
  → 终态；Busy 走占用吐司；`files:done` 且 mode=move **自动触发曲库扫描**
  relocate 对账）；`FileTaskModal` 全局弹窗挂 App 层（running 态
  `dismissible={false}` 进度 + 取消；receipt 态汇总 + 失败明细 + 打开目标
  文件夹）；入口：歌单右键「拷贝/移动文件到…」+ 歌单页「导出歌单」
  （wrapFolder）；mock 三 case（模拟进度帧/取消）。
- **第四轮 CI 实报**（52967546168）：大小写归一用例的 Windows 断言写死小写
  ——**rename 保留源文件大小写**（A.flac → A (1).flac，与资源管理器一致），
  改按归一口径比较后全绿。
- 真机冒烟清单（docs/84 §4）仍未做：开发机 dev:ui 可验弹窗全生命周期
  （mock 模拟进度帧），真实跨盘移动 relocate、exFAT 落盘、取消中断待真机。

## 8 · 真机验证记录（2027-01-01，本地 MSVC dev）

本机装上 cargo 后按用户指令拉起了真 Tauri 窗口（`npm run dev`，MSVC 工具链
编译 2m26s，sidecar 握手 1999ms，曲库 21 首扫描正常），并完成了本地引擎
单测复跑：

- **本地 `cargo test -p aiya-data`：157 + 3 全过 0 挂**（含 transfer 22 项）。
- **真机拷贝（用户手动，已过）**：歌单页对 21 首真实 mp3 执行拷贝一次，
  功能正常（弹窗/进度/落盘无异常）。
- 仍欠的真机冒烟项（docs/84 §4）：移动后 relocate 对账（曲库内移动 → 歌单
  引用存活）、携带歌词、冲突两策略（skip / (1) 改名）、同名文件夹合并、
  取消中断、歌单名含非法字符、空歌单、exFAT U 盘、任务占用聚焦弹窗。

本地环境要点：本地编 Tauri 主程序**必须 MSVC**
（GNU 工具链 `aiya_lib.dll` 导出符号 18 万+ 撞 GNU ld 65535 ordinal 上限，
无解）；VS Build Tools 18 + MSVC 14.52 + SDK 10.0.26100 已备齐；`target/`
（5.5G）留作增量缓存。
