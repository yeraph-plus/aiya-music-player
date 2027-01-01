//! 文件搬运的形状（docs/84）。
//!
//! 事件载荷（`files:progress` / `files:done`）与命令返回共用本模块：
//! 同一形状既是 emit 的 payload 也是 `call<T>` 的 T，UI 侧订阅与回填
//! 不需要第二份定义。

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// 任务受理结果。`planned` = 计划期确认要搬的条目数（不含计划期 skip）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileTransferStarted {
    pub job_id: String,
    #[ts(type = "number")]
    pub planned: i64,
    /// 导出歌单 = 清洗后的一级文件夹名（UI 提示落点用）；平铺整理恒 null
    pub folder: Option<String>,
}

/// 进度事件载荷（`files:progress`，每文件一帧）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileTransferProgress {
    pub job_id: String,
    #[ts(type = "number")]
    pub done: i64,
    #[ts(type = "number")]
    pub total: i64,
    /// 当前文件名（显示用）
    pub current_file: Option<String>,
}

/// 单个失败条目。`path` 是源路径，`reason` 给汇总弹窗看。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileTransferFailure {
    pub path: String,
    pub reason: String,
}

/// 改名明细条目（真机反馈：receipt 用 li 列表列出谁被重命名成了什么）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileTransferRename {
    /// 源文件名（显示用，不含路径）
    pub from: String,
    /// 实际落盘名（如 `A (1).flac`）
    pub to: String,
}

/// 终态事件载荷（`files:done`）。一次任务只有一种 mode，copied/moved
/// 不分列——`transferred` 计音频成功数，歌词另计。改名/跳过带**明细列表**
/// （计数由列表长度给出，不再单独字段——两处表达同一件事必然打架）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileTransferDone {
    pub job_id: String,
    /// copy / move
    pub mode: String,
    /// 实际落盘根（平铺 = 所选目录；导出 = 所选目录/<清洗后的歌单名>）
    pub target_dir: String,
    #[ts(type = "number")]
    pub transferred: i64,
    #[ts(type = "number")]
    pub lrc_transferred: i64,
    /// 改名明细（冲突消解：`A.flac` → `A (1).flac`）
    pub renamed: Vec<FileTransferRename>,
    /// 跳过明细（源不存在 + policy=Skip 撞车 + 词撞车；显示名）
    pub skipped: Vec<String>,
    /// 取消时已完成的不回滚，此标记如实上报
    pub cancelled: bool,
    pub failures: Vec<FileTransferFailure>,
}

/// 取消受理结果。`cancelled = false` = 任务已结束或 id 不符（幂等成功）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileTransferCancelled {
    pub cancelled: bool,
}

/// 进度快照（`file_transfer_state` 回填弹窗；窗口重开后用它续显）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileTransferState {
    pub job_id: String,
    #[ts(type = "number")]
    pub done: i64,
    #[ts(type = "number")]
    pub total: i64,
    pub current_file: Option<String>,
}

/// 回收站删除的汇总（docs/85：同步命令，不进搬运任务槽，无进度事件）。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileDeleteDone {
    /// 进回收站的文件数
    #[ts(type = "number")]
    pub deleted: i64,
    /// 随删行移出曲库的曲目数（删除失败的文件保留库行）
    #[ts(type = "number")]
    pub removed: i64,
    /// 失败明细：正在播放的文件被 std File::open 的 share mode 锁住
    /// （无 FILE_SHARE_DELETE，os error 32）是最常见失败，如实报出
    pub failures: Vec<FileDeleteFailure>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileDeleteFailure {
    pub path: String,
    pub message: String,
}
