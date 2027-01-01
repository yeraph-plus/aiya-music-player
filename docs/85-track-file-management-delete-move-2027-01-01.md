# docs/85 · 曲目级文件管理批：删除 / 移动到…

> 类型：实施计划 + 落地记录　状态：**已拍板开工**（2027-01-01）。
> 前置：docs/84 歌单级搬运已全绿（scope=tracks 的后端通道当时已预留）。

## 0 · 拍板记录（用户 AskUserQuestion 确认，2027-01-01）

1. **删除语义：仅回收站**（`trash` crate，资源管理器 Delete 键同款）。
   不做彻底删除（Shift+Delete 语义危险，不鼓励；将来要就加确认复选框）。
2. **曲库处理：删除成功的文件同时移出曲库**（复用 `library_remove_tracks`
   的删行 + 级联 + 队列摘除语义）。删除失败的文件（如正在播放被锁）保留
   库行、进失败明细。注意：回收站可还原，但行已删——还原文件后走重新
   导入，id 变、历史断，用户已知此权衡仍拍板。
3. 挂点：`trackMenuItems`（全部曲目视图，与现有「从曲库移除」并列）；
   multi 选择集语义与现有批量项一致（`list.selectionIds()`）。

## 1 · 方案

### 1-1 「移动到…」——纯 UI 接线，后端零改动

docs/84 的 `file_transfer_start` 已支持 `{ kind: 'tracks', ids }`，
`resolve_paths` Tracks 分支已实现。UI 侧 `fileTask.startForTracks(ids,
mode)` 编排（pickFolder → 受理 → 弹窗），与歌单入口同一条链。

### 1-2 「删除文件」——同步命令，不进单任务槽

- 新依赖 `trash = "5"`（src-tauri；Windows 走 IFileOperation，FreeDesktop
  原生支持，跨平台自动成立；v5.2.5 活跃维护，MIT，MSRV 1.85）。
- `file_delete_tracks(track_ids) -> FileDeleteDone`：
  spawn_blocking 里逐文件 `trash::delete`（不用 `delete_all`——一批里一个
  失败不该拖累其余），成功集在 DB 事务里 `DELETE FROM tracks` +
  `prune_queue_for_deleted`（镜像 `library_remove_tracks` 语义）。
- **正在播放的曲目在删除集里：先摘队列再动回收站**（真机目验后追加，
  主流播放器行为）。`QueueOp::Remove` 命中当前曲的归约语义就是"自动下一
  曲，队列清空则停止"。不先切走必败于占用锁：audio host 的
  `std::fs::File::open` share mode 不含 FILE_SHARE_DELETE（os error 32）。
  切歌是异步的，对刚才是当前曲的那首失败重试一拍（400ms）；仍失败进
  失败明细、保留库行。判定"当前曲"取 `queue_snapshot()` 的 `index`
  （= cursor，播放顺序下标），且仅在 Playing/Paused/Loading 下生效——
  Idle 时 cursor 指着队首但引擎没开文件，摘队列只会无端触发暂停态装载。
- **不进 `file_job` 槽**：回收站删除是同卷 rename 级操作（500 首 < 1s），
  无进度事件需求；与搬运任务互不干扰，删除进行中可以照常发起搬运。
- DTO：`FileDeleteDone { deleted, removed, failed: Vec<{path, message}> }`。

### 1-3 确认弹窗与 receipt

- `overlay.dialog` 加 `{ kind: 'confirmDeleteFiles', ids, names }`。
  文案按真机反馈收紧：标题直接带数量「删除 {n} 个音频文件」；正文只有
  一句「将移动到回收站」+ 文件名清单（AlertDialog 加可选 `children`
  snippet 渲染，清单从 `TrackWindow` 缓存取标题、超高滚动，跨页未缓存
  的行不进清单、数量以 ids 为准）；菜单项与吐司的括号补充文本
  （移入回收站 / 回收站可还原）全部删除。
- 删除 receipt：成功且无失败 → 吐司汇总；有失败 → 复用 FileTaskModal
  显示明细（fileTask store 加 `deleteReceipt` 态）。

### 1-4 明确不做

- 彻底删除（不进回收站）；文件夹级操作；重命名（后续批次再评估）；
- 删除后触发扫描（行已删，missing 对账无对象）。

## 2 · 验证

本地 MSVC（本批起本地可编译，工作区 AGENTS.md 已改版）：cargo test -p
aiya-data + src-tauri cargo check + svelte-check + 四门禁；推送后 CI。
trash 的真删行为不适合自动化单测（真动回收站），靠真机手测。

### 2-1 CI 记录

- cdf3609（run 53173128036）：主 job 全绿，仅 cargo-audit 挂——trash 把
  Linux 目标的 zbus 拉到 5.19.2（RUSTSEC-2026-0752 D-Bus 死锁通告）。
  Windows 构建不受影响（zbus 是 trash 的 FreeDesktop 侧依赖）。
- 8ba7e1d（run 53176212209）：`cargo update -p zbus --precise 5.19.3`
  （patched 版）后全绿，含 cargo-audit。

### 2-2 真机验证

dev 起窗供用户目验曲目右键菜单两项（移动文件到… / 删除文件（移入回收站）），
用户确认后回填此处。
