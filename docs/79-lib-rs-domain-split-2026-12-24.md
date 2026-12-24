# docs/79 · lib.rs 按域拆分（2026-12-24）

- 类型：计划 + 落地记录
- 状态：in-progress
- 关联：docs/36 §5.1（拆法原拍板：行为零变化，纯移动）；docs/66（95 条命令面现状）

## 0 · 拍板

执行 docs/36 §5.1 的拆分，按当前命令面（95 条，2026-12-24 盘点）放大原方案：

```
src-tauri/src/
  state.rs        AppState + impl + TauriBeetsHost/beets_host + 共享常量 + 时间小工具
  setting.rs      setting_get/has/set + detect_system_language + DEFAULT_SETTINGS
  commands/
    app.rs        10 条：app 8 + spectrum_set + lyrics_get
    player.rs     24 条：player 22（含 EQ）+ classify_paths + player_open_paths + live 2
                  + 队列持久化/事件出口机器（emit_player_state、drive_and_emit、
                  persist_*、track_refs_by_ids、cmd_toggle/cmd_seek 等）
    library.rs    21 条：library 18 + pick_folder + tracks_resolve_paths + history 2
                  + record_history（run() 事件泵调用）
    playlist.rs   14 条：playlist 12 + import/export + 摘要查询助手
    beets.rs      26 条：beets 22 + enrichment 3 + refresh_state + roots_of 等助手
  artwork.rs      artwork_protocol + make_thumb（URI 协议处理，非命令）
  lib.rs          mod 声明 + 命令面 glob 重导出 + generate_handler + run()（builder/
                  事件泵/RunEvent::Exit 收尸）+ snake_case 契约测试
```

拆分原则（继承 docs/36）：**行为零变化，纯移动**；命令体一个字符不改；
`ipc_contract` / dto_wire / e2e 全套是验收。

## 1 · 机器约束盘点（拆分前必须核对的事实）

1. `tests/ipc_contract.rs` 文本扫描 lib.rs 两处：
   - `parse_registered`（`rfind("generate_handler![")`）——注册表留在 lib.rs 不动；
     **条目必须保持裸名**（`commands::app::app_info` 会含 `:` 被过滤器丢弃），
     解法 = lib.rs 顶部 `use commands::{app::*, ...}` glob 重导出；
   - `parse_command_params`（扫 `#[tauri::command]`）——命令体搬走后 lib.rs 归零，
     必须改为扫描 lib.rs + commands/*.rs 合集（concat! + include_str!）。
2. 兄弟模块反向引用（`crate::` 跨文件）随搬移改路径：pump.rs 2 处、refresh.rs
   5 处、smtc.rs 10 处、tray.rs 4 处；main/sidecar/drop/paths/logging 无涉及。
3. `dto_wire.rs` 只扫 aiya-dto 与生成物，不受影响；`check-boundary.mjs` 按
   目录规则，不受影响；comment-gov（check:style:py）按文件扫描，注释随代码
   原样搬家，不受影响。
4. lib_tests（lib.rs:68-375）10 个测试按所属域随代码搬：library 4、playlist 3、
   player 1（pump 节流）、state 1（history_cutoff）、lib.rs 留 1（snake_case）。
   测试内 `crate::x` 引用改为 `super::x`。

## 2 · 落地记录

- 拆分后行数：lib.rs 757（装配面）· commands/ 五域 3883 · state.rs 395 ·
  setting.rs 74 · artwork.rs 118。95 条命令的模块归属与 §0 表一致。
- 拆分中抓到并修掉的三类问题（脚本可复现错误，静态审查兜底）：
  1. `now` 段（now_ms_u64/now_secs）在分段表里却没写进任何目标文件——
     用「HEAD 版 fn 清单 vs 新布局 fn 清单」交叉校验抓到（147:147 全等）；
  2. 结构体字段提升的正则把 `field: Type` 写成 `field:: Type`（26 行）；
  3. 原注释治理（docs/60）拦下 4 条历史叙事注释，全部改写为时态中立描述。
- 可见性口径：AppState 字段/方法、跨域 fn（engine_send、drive_and_emit、
  cmd_toggle/cmd_seek、prune_queue_for_deleted、show_main_window/quit_app、
  emit_player_state、persist_*、record_history、read_roots、beets_host、
  default_*）一律 `pub(crate)`；域内助手保持私有。
- `generate_handler` 条目改为模块路径（Tauri 2 官方支持形态），
  `parse_registered` 取路径末段核对——四个契约测试语义不变。
- 兄弟模块引用改路径：pump.rs ×2、refresh.rs ×5、smtc.rs ×10、tray.rs ×4。

## 3 · 验证

- 本机无 Rust 工具链（只有 Node），静态审查 + Node/Python 门禁：
  - fn 清单交叉校验（HEAD vs 新布局）：**147:147 全等，零丢失**；
  - 花括号/圆括号平衡：9 文件全过（artwork.rs -3 为注释 `1)`/`3)` 假阳性）；
  - `check:style:strict` 阻断 0 · `check:style:py` 通过 · `check-boundary` 通过；
  - 未使用导入静态甄别：按「标识符出现次数 + trait 方法调用存在性」双判据
    修剪 14 项，trait 导入（Manager/Emitter/DialogExt）按方法调用保留。
- **Rust 侧（cargo check/clippy/test/gen:types:check/e2e）交线上 CI 跑**：
  本机无工具链，按用户拍板推 main 触发 ci.yml（test:all + clippy -D warnings
  + gen:types:check + e2e + http e2e + beets 九 smoke）。
- **CI 收敛过程（六轮）**：
  1. 244d0a6：Linux job 红——3 处 tests 模块说明行是裸句子没注释前缀
     （docs/60 规则），删除；
  2. 42989bc：主 job 54 处编译错——缺跨域导入（setting_get/setting_set/
     Json/8 个助手）、trait impl 内非法 pub(crate)（E0449）、域文件测试
     `crate::` 应为 `super::` 等，全部修复；
  3. 3e78a45：4 处错 + fmt 漂移 84+/58-——DEFAULT_SETTINGS 私有、
     apply_scale_policy 导入放错域、fmt 经 Docker 容器（rustup component
     add rustfmt）补齐；
  4. 044cd6e：仅 E0446——`persist_queue_full_snapshot` 的 pub(crate) 签名
     暴露私有 `QueueFullPersist`，struct 提 pub(crate)；
  5. 0ab8400：clippy -D warnings 最后一波——7 组未用导入（拆分时按旧
     lib.rs 照搬、部分正文只走全限定路径）+ 7 个测试模块未用 `use super::*`
     （测试全用 `super::xxx` 全限定调用）+ lib.rs items after a test module
     （lib_tests 挪到文件末尾）。删空测试模块 3 个（app/beets/setting 域
     模块里只有 glob）。本地 grep 逐项确认无裸引用残留后再推。
  （最终结论待回填：run id 与各 job 结论）
- **最终结论（run [51629894076](https://github.com/yeraph-plus/aiya-music-player/actions/runs/51629894076)，commit cd389e2，2026-12-24）**：
  - ✅ Rust + 前端 + e2e · ✅ Linux · 跨平台 crate 测试 · ✅ beets 契约与维护 smoke
  - ❌ cargo-audit：RUSTSEC 依赖通告（cookie/serde_json×3/url/chrono/paste 等），
    **拆分前已存在**，与本任务无关，属独立依赖升级任务
  - 七轮收敛总计：54+ 编译错 → E0449 → fmt 漂移 → E0446 → clippy 未用导入
    → EOF 空行，每轮错误类别单一化，最终主 job 与 Linux job 全绿。
  - 教训两条（对下次"本机无工具链 + CI 验证"流程）：①删除类编辑后必须
    检查文件尾空行（rustfmt EOF 单换行要求，本地 check-style 查不到）；
    ②clippy 未用导入要在删完后对同文件测试模块再甄别一遍——顶层导入
    在 test target 下会因测试引用而"被用"，lib/test 两轮报错集合不同。
