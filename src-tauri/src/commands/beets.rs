//! beets/enrichment 域命令与 refresh_state（26 条）。

use tauri::{AppHandle, Manager, State};

use serde_json::Value;

use super::Json;
use crate::commands::library::read_roots;
use crate::dto;
use crate::setting::{setting_get, setting_set};
use crate::state::{beets_host, AppState};
use crate::{beets, enrichment, proc, refresh};

/// beets 环境状态（设置页诊断区）。低频查询，每次现查（探测 + 一次 status 往返）。
/// 非 async 命令在主线程执行——probe 一次 discover + 一次 status 往返，
/// ~10s 上限，会冻住主线程。spawn_blocking 卸载。
///
/// 返回 `Result` 只是形态统一：`probe` 自己从不失败（失败信息进
/// `error_code` / `error_message` 字段），这里唯一的错误源是工作线程崩了。
#[tauri::command]
pub(crate) async fn beets_status(app: AppHandle) -> Result<dto::beets::BeetsStatus, dto::ApiError> {
    tauri::async_runtime::spawn_blocking(move || beets::probe(&*beets_host(&app)))
        .await
        .map_err(dto::ApiError::internal)
}

/// 启动一次只读预览（B1）：事件流走 `beets:import`。
/// 未装 beets → `beetsMissing`（UI 显示安装指引）。
/// 探测 = 一次 discover + 一次 status 往返（~10s 上限），spawn_blocking 卸载。
#[tauri::command]
pub(crate) async fn beets_preview(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    tauri::async_runtime::spawn_blocking(move || beets::start_preview(beets_host(&app), paths))
        .await
        .map_err(dto::ApiError::internal)?
        .map_err(dto::ApiError::beets_missing)?;
    Ok(dto::beets::JobStarted { started: true })
}

/// B2：应用导入决策（写标签 + 入 beets 库，不移动文件）。
/// `decisions` 保持 `Vec<Json>`：它是预览结果**原样回传**给 sidecar 的载荷
/// （含 `candidate` 深层对象），宿主只透传不解读——在这里定形状等于
/// 让宿主编译期依赖 beets 的返回结构，而那份结构是 sidecar 的事。
/// 探测最多 ~30s 阻塞，spawn_blocking 卸载。
///
/// `resume`（v2）：中断后续跑。UI 重发**同一批** decisions（会话 store 里
/// 留着），sidecar 按内容指纹跳过断点里已完成的——move/copy 中断后源文件
/// 已移走，不 resume 的重跑会对它们报错。
#[tauri::command]
pub(crate) async fn beets_apply(
    app: AppHandle,
    decisions: Vec<Json>,
    resume: Option<bool>,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    let resume = resume.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        beets::start_apply(beets_host(&app), decisions, resume)
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(dto::ApiError::beets_missing)?;
    Ok(dto::beets::JobStarted { started: true })
}

/// 取消当前 beets 导入（preview/apply）：sidecar 在下个检查点收尾，
/// 结果走 `cancelled` 事件（UI 据此解锁按钮）。
#[tauri::command]
pub(crate) fn beets_cancel() -> Result<dto::beets::CancelRequested, dto::ApiError> {
    Ok(dto::beets::CancelRequested {
        requested: beets::cancel_session(),
    })
}

/* beets 配置：待整理目录与整理输出根
 *
 * 入库模型：待整理目录（inbox，用户自选的外部目录）→ beets 整理 →
 * 唯一勾选的整理输出根（曲库目录之一）。三个约束：
 * 1. inbox 必须用户自选，且**不得与任何曲库目录重叠**（相等或在内部都算）——
 *    copy 模式下原件留在 inbox，重叠的话整理副本会被扫描器再扫一遍，重复入库；
 * 2. 整理输出根**单选**（radio），存 `beets.targetRoot`；一个都没勾时回退
 *    第一个曲库目录（老配置不受影响）；
 * 3. 保留原文件与否（copy/move）是导入时用户逐次选的（ImportPanel 的
 *    moveMode），不是这里的配置。
 *
 * 另有一个配套机制：`beets.inboxImported` 排除表。inbox 是固定目录，copy
 * 之后原件一直躺在那——不排除的话下次"整理入库"会把同一批文件再导一遍
 * （beets 库重复条目 → dump 同步 → 曲库出现离线重复行）。应用成功后 UI
 * 把源路径记进来，preview 时带 `options.excludePaths` 让工具跳过它们。
 *
 * 路径比较口径（canon_path / path_overlaps_roots / path_within_roots）只有
 * 一份，在 aiya-host-core——server 壳的同一组命令（ipc.rs）走同一个实现，
 * 分叉过的副本会漂。
 */

/// 从 settings 读一个字符串键（空串视为未设置）。
pub(crate) fn setting_str_value(conn: &rusqlite::Connection, key: &str) -> Option<String> {
    setting_get(conn, key)
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty())
}

/// 曲库目录（应用事实）。beets 的配置视图要用它判断"勾的输出根还在不在"。
fn roots_of(app: &tauri::AppHandle) -> Result<Vec<String>, dto::ApiError> {
    app.try_state::<AppState>()
        .ok_or_else(|| dto::ApiError::internal("app state unavailable"))?
        .db()
        .send(|conn| Ok(read_roots(conn)))
        .map_err(|e| dto::ApiError::internal(format!("failed to read library folders: {e}")))
}

/// beets 配置快照（UI 的待整理目录行与输出根 radio 都从这里读）。
///
/// 数据源是 `{beets}/settings.json`（模块自有），**不是**应用的 settings 表。
#[tauri::command]
pub(crate) fn beets_config_get(app: AppHandle) -> Result<dto::beets::BeetsConfig, dto::ApiError> {
    let roots = roots_of(&app)?;
    Ok(beets::config_view(&*beets_host(&app), &roots))
}

/// 设置待整理目录。`None` = 清除（顺带清空已导入记录——旧记录对新目录无意义）。
#[tauri::command]
pub(crate) fn beets_set_inbox(
    app: AppHandle,
    path: Option<String>,
) -> Result<dto::beets::BeetsConfig, dto::ApiError> {
    // 两段式（读 roots → 校验 → 写）：校验放在写之前才能把「与曲库目录重叠」
    // 表达成 invalidArg（UI 可识别的提示文案），而不是"保存了但导向重复曲目"。
    let trimmed = path.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let roots = roots_of(&app)?;
    if let Some(p) = trimmed {
        if aiya_host_core::path_overlaps_roots(p, &roots) {
            return Err(dto::ApiError::invalid_arg(
                "inbox folder must not overlap with library folders",
            ));
        }
    }
    let inbox = trimmed.map(str::to_string);
    beets::update_settings(&*beets_host(&app), move |s| {
        s.inbox_path = inbox;
        s.inbox_imported.clear();
    })
    .map_err(dto::ApiError::internal)?;
    Ok(beets::config_view(&*beets_host(&app), &roots))
}

/// 勾选整理落点（落点单独选，可以是曲库目录本身，也可以是它
/// 里面的子目录——"整理到 D:\Music\整理" 这种分法是常态）。
///
/// 必须在曲库目录**之内**：落点在曲库外，整理完的文件扫描器看不见，症状是
/// "整理成功了，曲库里没有"，而 beets 侧一切正常。
///
/// 换落点只影响未来的整理；beets 存的是绝对路径，旧条目不受影响。
#[tauri::command]
pub(crate) fn beets_set_target(
    app: AppHandle,
    path: String,
) -> Result<dto::beets::BeetsConfig, dto::ApiError> {
    let p = path.trim().to_string();
    let roots = roots_of(&app)?;
    if !aiya_host_core::path_within_roots(&p, &roots) {
        return Err(dto::ApiError::invalid_arg(
            "organize target must be inside a library folder",
        ));
    }
    let saved = p;
    beets::update_settings(&*beets_host(&app), move |s| s.target_root = Some(saved))
        .map_err(dto::ApiError::internal)?;
    Ok(beets::config_view(&*beets_host(&app), &roots))
}

/// 在资源管理器打开待整理目录（用户往里拖文件的入口）。
#[tauri::command]
pub(crate) fn beets_open_inbox(app: AppHandle) -> Result<(), dto::ApiError> {
    let inbox = beets::load_settings(&*beets_host(&app))
        .inbox_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let Some(dir) = inbox else {
        return Err(dto::ApiError::invalid_arg("no inbox folder is set"));
    };
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
    Ok(())
}

/// 记录"已从待整理目录成功导入"的源文件路径（preview 排除表）。
#[tauri::command]
pub(crate) fn beets_inbox_imported_add(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<dto::beets::BeetsConfig, dto::ApiError> {
    beets::remember_imported(&*beets_host(&app), paths).map_err(dto::ApiError::internal)?;
    let roots = roots_of(&app)?;
    Ok(beets::config_view(&*beets_host(&app), &roots))
}

// 单元测试：路径重叠/落点校验的判据与用例已随实现收编进 aiya-host-core
//（`canon_path_tests`，按平台各钉一份）——这里不再留第二份会漂的副本。

/// 自动刷新的当前配置与最近一次结果（诊断区读）。
#[tauri::command]
pub(crate) fn refresh_state(
    state: State<'_, AppState>,
) -> Result<dto::RefreshState, dto::ApiError> {
    let interval_secs = state
        .settings
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get("refreshSeconds")
        .and_then(Value::as_u64)
        // 与 refresh::interval_secs 同一口径（下限 10 / 上限 1 h），否则
        // 诊断页显示的间隔和定时器实际跑的对不上
        .map(|n| if n == 0 { 0 } else { n.clamp(10, 3600) })
        .unwrap_or(refresh::DEFAULT_INTERVAL_SECS);
    let last = state
        .last_refresh
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    Ok(dto::RefreshState {
        interval_secs,
        focused: refresh::focused(),
        last,
    })
}

/// 安装 beets 侧组件。
///
/// 安装/更新便携包（单轨）。播放器只做「下载 → 校验 → 展开 → 记下入口 →
/// 跑一次 status」，不碰 Python 工具链、不探测系统 Python。
/// 进度走 `beets:install` 事件，结束时推一条 `finished` 带新 status。
///
/// `plugins` 是预置之外的启用清单：装完写进 `settings.plugins`，
/// 工具侧渲染 config 时照它启用。
#[tauri::command]
pub(crate) async fn beets_install(
    app: AppHandle,
    plugins: Option<Vec<String>>,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    beets::start_install(beets_host(&app), plugins.unwrap_or_default())
        .map(|_| dto::beets::JobStarted { started: true })
        .map_err(dto::ApiError::internal)
}

/// 换插件（操作桥）：spawn 包内解释器跑 `install --plugins <新> --previous <旧>`，
/// pip 装/卸、外部工具补齐、配置同步全在脚本侧。进度与安装同通道。
#[tauri::command]
pub(crate) async fn beets_plugins_set(
    app: AppHandle,
    plugins: Option<Vec<String>>,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    beets::start_plugins_set(beets_host(&app), plugins.unwrap_or_default())
        .map(|_| dto::beets::JobStarted { started: true })
        .map_err(dto::ApiError::internal)
}

/// 内嵌插件表：不依赖已安装组件就能拿到的静态目录。
///
/// 回答"有哪些插件、各自要装什么"（编译期内嵌 JSON，永远可用）。
/// 装没装、缺不缺依赖的三态看 `beets_status` 的 pluginHealth。
#[tauri::command]
pub(crate) async fn beets_plugin_table(
    app: AppHandle,
) -> Result<Vec<dto::beets::BeetsPluginItem>, dto::ApiError> {
    tauri::async_runtime::spawn_blocking(move || beets::plugin_table(&*beets_host(&app)))
        .await
        .map_err(dto::ApiError::internal)?
        .map_err(dto::ApiError::internal)
}

/// 卸载组件：只删安装目录（venv / bundle / 缓存），**不动**整理库与分析库。
///
/// 进度复用 `beets:install` 事件流，结束时补 `finished` 带新 status。
#[tauri::command]
pub(crate) async fn beets_uninstall(
    app: AppHandle,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    beets::start_uninstall(beets_host(&app))
        .map(|_| dto::beets::JobStarted { started: true })
        .map_err(dto::ApiError::internal)
}

/// 在资源管理器中定位一个**绝对路径**（批 D 查重结果用）。
///
/// 为什么不复用 `library_reveal_track`：那条按 track id 查自有库拿路径，而
/// 查重结果来自 beets 库——里面可能有自有库没有的条目（例如用户在 beets
/// 侧导入过、还没对账的文件）。传路径是最直接的，也只做 `/select` 定位，
/// 不会打开文件本身。
#[tauri::command]
pub(crate) fn beets_reveal(path: String) -> Result<dto::library::RevealResult, dto::ApiError> {
    if path.trim().is_empty() || !std::path::Path::new(&path).is_file() {
        return Ok(dto::library::RevealResult {
            revealed: false,
            reason: Some("file not found".into()),
        });
    }
    let revealed = proc::reveal_in_explorer(std::path::Path::new(&path));
    Ok(dto::library::RevealResult {
        revealed,
        reason: if revealed {
            None
        } else {
            Some("failed to launch explorer".into())
        },
    })
}

/* 批 D：beets 曲库维护 */

/// 维护任务启动失败的错误分类。
///
/// 只有"没有可用的 beets 解释器/组件"该映射成 `beetsMissing`（UI 弹安装指引，
/// 与 preview/apply 一致）；"已有任务在执行"、"脚本落盘失败"这些是普通失败，
/// 塞进 `beetsMissing` 会让用户以为自己没装 beets 而反复重装。
/// 靠消息串判断是因为这条边界本身就是 String（sidecar 是外部进程）。
///
/// 两个关键词都要认：`tool_or_err` 的文案是 "beets component not installed…"
/// （不是 "interpreter"），只匹配后者会让"没装"落到 `invalidArg`，UI 就不给
/// 安装指引了。宿主侧文案是英文，组件侧（beets-tool）是中文"未安装…"，
/// 两个词都得留着。
fn map_beets_start(e: String) -> dto::ApiError {
    if e.contains("interpreter") || e.contains("未安装") || e.contains("not installed") {
        dto::ApiError::beets_missing(e)
    } else {
        dto::ApiError::invalid_arg(e)
    }
}

/// 建 beets 库基线：把自有库里的**在线**曲目按现状登记进 beets 库
/// （as-is 入库：不联网、不改标签、不移动文件）。
///
/// `paths` 为空 = 取自有库全部在线路径。UI 永远传空数组进来——让前端把
/// 上千条路径经 IPC 传一遍纯属浪费，而且它拿不到"哪些行是可播的"这个语义
/// （那是 DB 的事实，不是 UI 的）。
/// 完成后自动跑一次读模型对账（`beets_item_id` 要落库，后续 move 的路径
/// 跟随才有双键依据）。
#[tauri::command]
pub(crate) async fn beets_adopt(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    let Some(state) = app.try_state::<AppState>() else {
        return Err(dto::ApiError::internal("app state unavailable"));
    };
    let paths = if paths.is_empty() {
        state
            .db()
            .send(|conn| aiya_data::repo::online_paths(conn))
            .map_err(dto::ApiError::from)?
    } else {
        paths
    };
    tauri::async_runtime::spawn_blocking(move || beets::start_adopt(beets_host(&app), paths, true))
        .await
        .map_err(dto::ApiError::internal)?
        .map_err(map_beets_start)?;
    Ok(dto::beets::JobStarted { started: true })
}

/// 用文件里的标签刷新 beets 库。`pretend` = 只报 diff、不写库（预览）。
#[tauri::command]
pub(crate) async fn beets_update(
    app: AppHandle,
    pretend: bool,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    tauri::async_runtime::spawn_blocking(move || beets::start_update(beets_host(&app), pretend))
        .await
        .map_err(dto::ApiError::internal)?
        .map_err(map_beets_start)?;
    Ok(dto::beets::JobStarted { started: true })
}

/// 按字段组查重（只读报告，不删任何文件）。
#[tauri::command]
pub(crate) async fn beets_duplicates(
    app: AppHandle,
    keys: Vec<String>,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    tauri::async_runtime::spawn_blocking(move || beets::start_duplicates(beets_host(&app), keys))
        .await
        .map_err(dto::ApiError::internal)?
        .map_err(map_beets_start)?;
    Ok(dto::beets::JobStarted { started: true })
}

/// 按 path_formats 整理文件（`pretend` = 只出清单，不搬文件）。
///
/// `directory` 是**校验值**：sidecar 拿它跟 config.yaml 的 `directory` 比对，
/// 不一致就拒绝执行——库根只能有一处定义，两个基准搬文件会让读模型对错号。
/// 完成后自动对齐读模型（路径漂移必须立刻跟随，不等下次扫描）。
#[tauri::command]
pub(crate) async fn beets_move(
    app: AppHandle,
    directory: String,
    pretend: bool,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        beets::start_move(beets_host(&app), directory, pretend, true)
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(map_beets_start)?;
    Ok(dto::beets::JobStarted { started: true })
}

/// beets 查询页：读 beets 库（工作台家），返回一页命中。
///
/// 参数三选一（`rules` 结构化 / `raw` 逃生口 / 都不给=全库），`rules` 与
/// `raw` 同时给会被工具侧拒——不在这里做"谁优先"的判断，那只会让调用方
/// 永远不知道自己实际查了什么。
#[tauri::command]
pub(crate) async fn beets_query(
    app: AppHandle,
    rules: Option<Json>,
    raw: Option<String>,
    fields: Option<Vec<String>>,
    limit: Option<u32>,
) -> Result<dto::beets::BeetsQueryPage, dto::ApiError> {
    let raw = raw.filter(|s| !s.trim().is_empty());
    tauri::async_runtime::spawn_blocking(move || {
        beets::query_page(
            &*beets_host(&app),
            rules,
            raw,
            fields,
            limit.map(|v| v as usize),
        )
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(map_beets_start)
}

/// 可查字段清单（含插件写入的 flexible 键）+ 识别源三态。
///
/// 与 `enrichment_query` 的分工：这条查的是 **beets 库**（用户自己的库，
/// 字段取决于他装了哪些插件）；那条查的是**索引增强的结论库**（应用独占，
/// 字段固定是 xtractor 的那 20 个）。查询页用这条，智能歌单用那条。
#[tauri::command]
pub(crate) async fn beets_fields(
    app: AppHandle,
) -> Result<dto::beets::BeetsFieldCatalog, dto::ApiError> {
    tauri::async_runtime::spawn_blocking(move || beets::field_catalog(&*beets_host(&app)))
        .await
        .map_err(dto::ApiError::internal)?
        .map_err(map_beets_start)
}

/* 索引增强 */

/// 曲库索引卡的数据源：一次聚合计数 + 清单前若干条。
///
/// `include_empty` = "连上次跑空的也重算"。默认 false：`empty` 的语义是
/// "这个源对这类文件没结论"，每次分析都重试等于让那批文件永久占着清单。
#[tauri::command]
pub(crate) async fn enrichment_worklist(
    app: AppHandle,
    source: Option<String>,
    include_empty: Option<bool>,
) -> Result<dto::enrichment::EnrichmentWorklist, dto::ApiError> {
    let source = enrichment::normalize_source(source).map_err(dto::ApiError::invalid_arg)?;
    let include_empty = include_empty.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        enrichment::worklist(&*beets_host(&app), &source, include_empty)
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(dto::ApiError::internal)
}

/// 起一次分析（清单为空就不起进程）。
///
/// `force` 同时表达两件事，缺一不可：
/// - 宿主侧：把 `status='empty'` 的也捞进清单（否则"强制重算"对上次跑空的
///   文件毫无作用，用户会以为按钮坏了）；
/// - sidecar 侧：先清旧再补登（`item.remove()` + 重导），否则 beets 会把
///   "已在库"的文件直接跳过，插件根本不跑。
///
/// 清单在 `beets::start_enrich` 里现算而不是在这里：算清单要用到"曲库快照 +
/// 结论库"两份状态，把其中一半摊在命令层只会让"谁的清单"这个问题有两个答案。
#[tauri::command]
pub(crate) async fn beets_enrich_start(
    app: AppHandle,
    source: Option<String>,
    force: Option<bool>,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    let source = enrichment::normalize_source(source).map_err(dto::ApiError::invalid_arg)?;
    let force = force.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        beets::start_enrich(beets_host(&app), source, force)
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(map_beets_start)?;
    Ok(dto::beets::JobStarted { started: true })
}

/// 只读入库（索引库建索引）：把**曲库根**整批登记进索引家，不做分析。
///
/// 为什么单独一条命令：查询页读的是索引库，它空着的时候任何筛选都是 0 命中。
/// 而 `enrich` 在分析器（xtractor）未接线时整批被拒——入库不该被分析器的
/// 进度绑架。进度走 `beets:index`，终态 `indexDone`。
///
/// `root` 缺省 = 曲库根（UI 上的「建立索引 / 重建索引」）。整理完的自动补索引
/// 由宿主自己调 `beets::start_index_import` 并传落点，不经过这里——那条路径
/// 不需要 UI 参与（关掉整理页也应当补上）。
#[tauri::command]
pub(crate) async fn beets_index_import(
    app: AppHandle,
    root: Option<String>,
) -> Result<dto::beets::JobStarted, dto::ApiError> {
    tauri::async_runtime::spawn_blocking(move || beets::start_index_import(beets_host(&app), root))
        .await
        .map_err(dto::ApiError::internal)?
        .map_err(map_beets_start)?;
    Ok(dto::beets::JobStarted { started: true })
}

/// [`enrichment_query`] 的参数。放这里而不是 `dto`：它是**入参**，
/// 参数形状出错要映射成 `invalidArg`，不能靠 Tauri 自己的反序列化文案。
#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct EnrichmentQueryArgs {
    source: Option<String>,
    mood: Option<String>,
    dance_min: Option<f64>,
    dance_max: Option<f64>,
    bpm_min: Option<f64>,
    bpm_max: Option<f64>,
    limit: Option<usize>,
}

/// 按维度查（曲库页/智能歌单）。未装 beets 时返回空数组而不是报错：
/// 关联表里的历史结论与被分析的对象是否可用无关。
#[tauri::command]
pub(crate) async fn enrichment_query(
    app: AppHandle,
    query: Option<Json>,
) -> Result<Vec<dto::enrichment::EnrichmentMatch>, dto::ApiError> {
    let args: EnrichmentQueryArgs = match query {
        None => EnrichmentQueryArgs::default(),
        Some(v) => serde_json::from_value(v)
            .map_err(|e| dto::ApiError::invalid_arg(format!("invalid query parameters: {e}")))?,
    };
    let filter = aiya_beets_store::Filter {
        source: args.source,
        mood: args.mood,
        dance_min: args.dance_min,
        dance_max: args.dance_max,
        bpm_min: args.bpm_min,
        bpm_max: args.bpm_max,
        limit: args.limit,
    };
    tauri::async_runtime::spawn_blocking(move || enrichment::find(&*beets_host(&app), filter))
        .await
        .map_err(dto::ApiError::internal)?
        .map_err(dto::ApiError::internal)
}

/// 清理残留行：曲库已经没有对应曲目、且 `keepDays` 天内没更新过。
///
/// 为什么要有宽限期：换曲库根的那一分钟里所有旧路径都"找不到曲目"，
/// 立刻删等于把用户几小时的分析成果一键清零。
#[tauri::command]
pub(crate) async fn enrichment_gc(
    app: AppHandle,
    source: Option<String>,
    keep_days: Option<u32>,
) -> Result<dto::enrichment::EnrichmentGc, dto::ApiError> {
    let source = enrichment::normalize_source(source).map_err(dto::ApiError::invalid_arg)?;
    let keep_days = keep_days.unwrap_or(30).clamp(1, 3650);
    tauri::async_runtime::spawn_blocking(move || {
        enrichment::gc(&*beets_host(&app), &source, keep_days)
    })
    .await
    .map_err(dto::ApiError::internal)?
    .map_err(dto::ApiError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;
}
