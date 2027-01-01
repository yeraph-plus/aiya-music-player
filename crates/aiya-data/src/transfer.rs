//! 文件搬运引擎（移动/拷贝，docs/84）。
//!
//! 范围：计划（清洗 / 冲突裁决）+ 执行（fs-more 单文件搬运 + mtime 收尾）。
//! 取消、进度事件、任务槽归 src-tauri 命令面；本模块是纯数据域，进 Linux CI
//! 双平台测试（tempfile 集成测试）。
//!
//! 两条**契约**（谁改谁负责）：
//! 1. **mtime 收尾**：每个搬运成功的文件，目标 mtime 必须恢复成源的值。
//!    曲库扫描的改名/移动对账（scanner.rs relocate，L412 起）靠
//!    (size, mtime) 完全相等匹配——fs-more 的拷贝**不保留 mtime**
//!    （docs.rs copy.rs 源码核实：写完数据只 flush，无时间戳处理），
//!    std::fs::copy 在 Unix 也不保留（Windows CopyFileW 保留是平台巧合
//!    不是契约）。不收尾 = 曲库内移动**静默**断歌单引用：旧行标 missing、
//!    新路径重复插行（新 id），界面一切正常。
//! 2. **冲突在计划期一次性消解**：执行期的目标路径必须不存在（fs-more 侧
//!    `CollidingFileBehaviour::Abort` 当保险丝）。运行期撞上 = 计划 bug，
//!    宁可响不可静默覆盖。

use std::collections::HashSet;
use std::fs::FileTimes;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use fs_more::file::{copy_file, move_file, FileCopyOptions, FileMoveOptions};
use thiserror::Error;

/// 搬运动作：拷贝（源保留）/ 移动（同卷 rename，跨卷 copy+delete，fs-more 回落）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferMode {
    Copy,
    Move,
}

/// 同名冲突策略（docs/84 §1-4，与资源管理器一致：不覆盖、不哈希后缀）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamePolicy {
    /// 目标已存在则跳过该条
    Skip,
    /// `name (1).ext` 起顺序追加到首个空位
    Rename,
}

#[derive(Debug, Error)]
pub enum TransferError {
    /// 清洗后为空（纯点/空格名，或入库层就报空名）
    #[error("name is empty after sanitizing")]
    EmptyName,
    /// 目标目录建不出来（不存在且不可创建 / 无权限 / 盘不可写）
    #[error("target directory not usable: {0}")]
    Target(String),
}

/// 一条已消解完冲突的搬运项：源 → 最终目标。执行期直接照做。
#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub source: PathBuf,
    pub target: PathBuf,
}

/// 音频 + 可选歌词（词目标名随音频目标名走，词曲在目标机上不分离）。
#[derive(Debug, Clone)]
pub struct PlannedEntry {
    pub audio: PlannedFile,
    pub lrc: Option<PlannedFile>,
}

/// 计划结果。构建即预检：`root` 已 `create_dir_all`（目标不可写在这里就响，
/// 不等执行循环），冲突全部消解，执行期零决策。
#[derive(Debug)]
pub struct TransferPlan {
    pub mode: TransferMode,
    pub policy: NamePolicy,
    /// 实际落盘根：平铺整理 = target_dir；导出歌单 = target_dir/<清洗后的歌单名>
    pub root: PathBuf,
    pub entries: Vec<PlannedEntry>,
    /// 计划期跳过数：源不存在（missing/丢文件）+ policy=Skip 的同名撞车 +
    /// 词撞车被 Skip（词不跟，音频照搬）
    pub skipped: usize,
    /// 计划期跳过的**明细**（显示名：文件名；缺名退回完整路径），与
    /// `skipped` 计数同口径（真机反馈：receipt 要能列出跳过了哪些）
    pub skipped_files: Vec<String>,
}

/// 执行期因冲突改名而成功的音频（源名 → 目标名，receipt 明细用）。
#[derive(Debug, Clone)]
pub struct RenamedFile {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone)]
pub struct TransferProgress {
    pub done: usize,
    pub total: usize,
    /// 当前文件名（进度显示用）
    pub current: String,
}

#[derive(Debug, Clone)]
pub struct TransferFailure {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct TransferSummary {
    /// 音频成功数（copy/move 合计——一次任务只有一种 mode，receipt 由调用方带）
    pub transferred: usize,
    pub lrc_transferred: usize,
    /// 因冲突改名而成功的音频数（明细见 `renamed_files`）
    pub renamed: usize,
    pub skipped: usize,
    /// 改名明细（源名 → 目标名），receipt 的 li 列表用
    pub renamed_files: Vec<RenamedFile>,
    /// 跳过明细（计划期收集，显示名），receipt 的 li 列表用
    pub skipped_files: Vec<String>,
    pub failed: Vec<TransferFailure>,
    pub cancelled: bool,
}

/// Windows 文件名保留设备名（按"首个点之前的主名"判定，大小写不敏感；
/// `CON.notes` 与 `con` 同样保留）。
const RESERVED_DEVICE_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// 歌单名 → 磁盘安全目录名（docs/84 §1-4）。
///
/// 与入库清洗对齐：第一步直接复用 [`crate::playlist::sanitize_name`]
/// （trim + 按字符截断 `MAX_NAME_CHARS = 80`，防 UTF-8 多字节切半），磁盘层
/// 只追加文件系统规则。入库层没有非法字符处理是因为它只写数据库不上盘；
/// 歌单名今天就能合法含 `\/:*?"<>|`（建单/导入都不拦），落盘必然撞 Windows
/// 文件名规则——扩展层只补磁盘语义，不改入库语义。
pub fn sanitize_disk_name(raw: &str) -> Result<String, TransferError> {
    let base = crate::playlist::sanitize_name(raw).map_err(|_| TransferError::EmptyName)?;
    let replaced: String = base
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            // 控制字符同样落不了盘（exFAT 同拒）
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    // 尾部点/空格：Windows 落盘会静默吞掉（"a." 与 "a " 都存成 "a"），先剥掉。
    // 注意顺序：先截断（入库层）后剥离——截断可能把第 80 个字符落在点/空格上
    let stripped = replaced.trim_end_matches(['.', ' ']);
    if stripped.is_empty() {
        return Err(TransferError::EmptyName);
    }
    let stem = stripped.split('.').next().unwrap_or(stripped);
    if RESERVED_DEVICE_NAMES
        .iter()
        .any(|r| r.eq_ignore_ascii_case(stem))
    {
        return Ok(format!("_{stripped}"));
    }
    Ok(stripped.to_string())
}

/// 冲突改名枚举：`name (1).ext` 起递增到首个空位。`taken` 含本轮已计划的
/// 目标——同批两个同名源，第二个必须拿 (1)，哪怕磁盘上还不存在。
fn next_free_name(dir: &Path, original: &Path, taken: &HashSet<String>) -> PathBuf {
    let stem = original
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = original
        .extension()
        .map(|e| e.to_string_lossy().into_owned());
    let mut k: u32 = 1;
    loop {
        let candidate = match &ext {
            Some(e) => format!("{stem} ({k}).{e}"),
            None => format!("{stem} ({k})"),
        };
        let p = dir.join(candidate);
        if !p.exists() && !taken.contains(&taken_key(&p)) {
            return p;
        }
        k = k.checked_add(1).expect("more than 2^32 name collisions");
    }
}

/// 计划期的目标路径裁决。`None` = policy=Skip 且撞车（调用方计 skip）。
fn resolve_target(
    root: &Path,
    name: &Path,
    policy: NamePolicy,
    taken: &HashSet<String>,
) -> Option<PathBuf> {
    let candidate = root.join(name);
    if !candidate.exists() && !taken.contains(&taken_key(&candidate)) {
        return Some(candidate);
    }
    match policy {
        NamePolicy::Skip => None,
        NamePolicy::Rename => Some(next_free_name(root, name, taken)),
    }
}

/// taken 集合的键：Windows 文件系统大小写不敏感，同批 `a.flac` / `A.flac`
/// 是同名撞车——计划期必须按同一口径归一，否则会计划出磁盘眼里的同义异名
/// 目标，执行期撞 fs-more 的 Abort 保险丝进 failed。unix 区分大小写，键保持
/// 原样。用 String 而不是 PathBuf：HashSet<PathBuf> 的哈希比较是字节级的。
fn taken_key(p: &Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.into_owned()
    }
}

/// 构建搬运计划。`folder = Some(name)` 时落 `target_dir/<sanitize_disk_name(name)>/`
/// （导出歌单：一级歌单名文件夹，同名合并——复用现有目录不询问）；
/// `None` 时平铺进 `target_dir`（整理语义）。
pub fn build_plan(
    mode: TransferMode,
    policy: NamePolicy,
    sources: &[PathBuf],
    target_dir: &Path,
    include_lyrics: bool,
    folder: Option<&str>,
) -> Result<TransferPlan, TransferError> {
    let root = match folder {
        Some(name) => target_dir.join(sanitize_disk_name(name)?),
        None => target_dir.to_path_buf(),
    };
    std::fs::create_dir_all(&root)
        .map_err(|e| TransferError::Target(format!("{}: {e}", root.display())))?;

    let mut taken: HashSet<String> = HashSet::new();
    let mut entries = Vec::new();
    let mut skipped = 0usize;
    let mut skipped_files: Vec<String> = Vec::new();
    // 显示名：文件名优先（receipt 列表用），退回完整路径（极端：无文件名成分）
    let display_name = |p: &Path| -> String {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string())
    };

    for source in sources {
        // missing 条目不搬、计 skip（"只搬磁盘上真实存在的文件"，docs/84 §1-4）
        if !source.is_file() {
            skipped += 1;
            skipped_files.push(display_name(source));
            continue;
        }
        let Some(file_name) = source.file_name() else {
            skipped += 1;
            skipped_files.push(display_name(source));
            continue;
        };
        let Some(target) = resolve_target(&root, Path::new(file_name), policy, &taken) else {
            skipped += 1;
            skipped_files.push(display_name(source));
            continue;
        };
        taken.insert(taken_key(&target));

        // 歌词：源侧同目录同名 .lrc（与 aiya-data::lyrics 同一策略）；
        // 目标名随音频目标名走（音频改名则词同步改名），冲突同策略独立裁决
        let lrc = if include_lyrics {
            let lrc_source = source.with_extension("lrc");
            if lrc_source.is_file() {
                let lrc_name = target.with_extension("lrc");
                let lrc_target = resolve_target(&root, Path::new(&lrc_name), policy, &taken);
                match lrc_target {
                    Some(t) => {
                        taken.insert(taken_key(&t));
                        Some(PlannedFile {
                            source: lrc_source,
                            target: t,
                        })
                    }
                    // 词撞车被 Skip：音频照搬，词不跟——计入 skipped，receipt
                    // 能体现出"词没跟上"（不能静默放弃，docs/84 审查发现 ⑤）
                    None => {
                        skipped += 1;
                        skipped_files.push(display_name(&lrc_source));
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        };

        entries.push(PlannedEntry {
            audio: PlannedFile {
                source: source.clone(),
                target,
            },
            lrc,
        });
    }

    Ok(TransferPlan {
        mode,
        policy,
        root,
        entries,
        skipped,
        skipped_files,
    })
}

/// 执行计划。`progress` 每文件开始前一帧（done 从 0 计）；取消检查点在
/// **文件之间**（进行中的单个文件让它跑完，fs-more 无进程内取消钩子）。
/// 音频失败的条目词不跟（词以音频存在为前提），失败明细进 `summary.failed`。
pub fn run_transfer(
    plan: &TransferPlan,
    mut progress: impl FnMut(TransferProgress),
    cancel: &AtomicBool,
) -> TransferSummary {
    let total = plan.entries.len();
    let mut summary = TransferSummary {
        skipped: plan.skipped,
        skipped_files: plan.skipped_files.clone(),
        ..TransferSummary::default()
    };
    for (i, entry) in plan.entries.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            return summary;
        }
        let current = entry
            .audio
            .target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        progress(TransferProgress {
            done: i,
            total,
            current,
        });

        // 失败必须落明细（音频失败的条目词不跟——词以音频存在为前提）
        if let Err(reason) = transfer_one(&entry.audio, plan.mode) {
            summary.failed.push(TransferFailure {
                path: entry.audio.source.display().to_string(),
                reason,
            });
            continue;
        }
        summary.transferred += 1;
        if entry.audio.target.file_name() != entry.audio.source.file_name() {
            summary.renamed += 1;
            summary.renamed_files.push(RenamedFile {
                from: entry
                    .audio
                    .source
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                to: entry
                    .audio
                    .target
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            });
        }
        if let Some(lrc) = &entry.lrc {
            match transfer_one(lrc, plan.mode) {
                Ok(()) => summary.lrc_transferred += 1,
                Err(reason) => summary.failed.push(TransferFailure {
                    path: lrc.source.display().to_string(),
                    reason,
                }),
            }
        }
    }
    summary
}

/// 单文件搬运 + mtime 收尾（契约 1）。返回 Err = 已记入失败口径的文本。
fn transfer_one(file: &PlannedFile, mode: TransferMode) -> Result<(), String> {
    // mtime 必须在搬运前取：move 成功后源已不在
    let mtime = std::fs::metadata(&file.source)
        .ok()
        .and_then(|m| m.modified().ok());
    // copy/move 的 Ok 类型不同（FileCopyFinished vs FileMoveFinished），
    // 统一吞掉只留 Result<(), FileError>——我们不需要 Ok 的载荷
    let result = match mode {
        TransferMode::Copy => {
            copy_file(&file.source, &file.target, FileCopyOptions::default()).map(|_| ())
        }
        TransferMode::Move => {
            move_file(&file.source, &file.target, FileMoveOptions::default()).map(|_| ())
        }
    };
    result.map_err(|e| format!("{}: {e:?}", file.source.display()))?;
    if let Some(t) = mtime {
        // 恢复失败计失败（文件已到位但对账会失配，宁可报出来不静默）。
        // std 1.75+ 的 set_times 是跨平台唯一一致的做法：fs::copy 在 Windows
        // 保留 mtime 是 CopyFileW 的平台行为，Unix 根本不保留
        std::fs::set_times(&file.target, FileTimes::new().set_modified(t))
            .map_err(|e| format!("{}: mtime restore failed: {e}", file.target.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;
    use std::time::Duration;
    use tempfile::tempdir;

    fn touch(dir: &Path, name: &str, content: &[u8]) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, content).expect("写测试文件不该失败");
        p
    }

    /// 把文件 mtime 钉到显著偏离"现在"的时刻：mtime 收尾失败的话断言必红
    fn pin_mtime(p: &Path, secs: u64) {
        fs::set_times(
            p,
            FileTimes::new().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(secs)),
        )
        .unwrap();
    }

    /* sanitize_disk_name：入库语义原样通过 + 磁盘层追加 */

    #[test]
    fn sanitize_passes_ordinary_names_through() {
        // 中文、空格、括号都是合法磁盘名，入库层本来就放行
        assert_eq!(sanitize_disk_name("通勤歌单").unwrap(), "通勤歌单");
        assert_eq!(
            sanitize_disk_name("My List (2026)").unwrap(),
            "My List (2026)"
        );
    }

    #[test]
    fn sanitize_truncates_like_ingest_by_chars() {
        // 与 playlist::sanitize_name 同一常量：81 个字符截到 80（按字符不按字节）
        let raw = "曲".repeat(81);
        assert_eq!(sanitize_disk_name(&raw).unwrap().chars().count(), 80);
    }

    #[test]
    fn sanitize_replaces_forbidden_chars_with_underscore() {
        // 入库层放行的非法字符（只进库不上盘），磁盘层必须拦
        assert_eq!(
            sanitize_disk_name("a/b\\c:d*e?f\"g<h>i|j").unwrap(),
            "a_b_c_d_e_f_g_h_i_j"
        );
    }

    #[test]
    fn sanitize_strips_trailing_dots_and_spaces() {
        // 先截断后剥离：Windows 落盘会静默吞尾点尾空格
        assert_eq!(sanitize_disk_name("name. . ").unwrap(), "name");
        assert_eq!(sanitize_disk_name("name.").unwrap(), "name");
    }

    #[test]
    fn sanitize_prefixes_reserved_device_names() {
        assert_eq!(sanitize_disk_name("CON").unwrap(), "_CON");
        // 大小写不敏感 + 带扩展名同样保留（按主名判定）
        assert_eq!(sanitize_disk_name("con.notes").unwrap(), "_con.notes");
        assert_eq!(sanitize_disk_name("Com1").unwrap(), "_Com1");
        // 主名不同不算
        assert_eq!(sanitize_disk_name("CONCERT").unwrap(), "CONCERT");
    }

    #[test]
    fn sanitize_errors_when_empty_after_strip() {
        // 纯点/空格名剥离后为空：不能落一个无名目录
        assert!(matches!(
            sanitize_disk_name("..."),
            Err(TransferError::EmptyName)
        ));
        assert!(matches!(
            sanitize_disk_name("   "),
            Err(TransferError::EmptyName)
        ));
        assert!(matches!(
            sanitize_disk_name(""),
            Err(TransferError::EmptyName)
        ));
    }

    #[test]
    fn sanitize_order_is_truncate_then_replace_then_strip() {
        // 组合顺序钉死（docs/84 §1-4 + 审查发现 ⑥）：先入库层截 80，再磁盘层
        // 替换，最后剥尾点尾空格——第 80 个字符恰为非法字符时，
        // "截断 → 替换 → 剥离" 各走一步，结果是 79 个"曲"+ 一个 '_'，不被剥掉
        let illegal_tail = format!("{}{}", "曲".repeat(79), "/");
        assert_eq!(
            sanitize_disk_name(&illegal_tail).unwrap(),
            format!("{}_", "曲".repeat(79))
        );
        // 尾字符是点则被剥：79 个"曲"+ '.' → 79 个"曲"
        let dot_tail = format!("{}.", "曲".repeat(79));
        assert_eq!(sanitize_disk_name(&dot_tail).unwrap(), "曲".repeat(79));
    }

    #[test]
    fn plan_taken_is_case_insensitive_on_windows() {
        // 同批 a.flac / A.flac 在 Windows 磁盘上是同义异名：计划期必须按同一
        // 口径裁决，不能计划出两个落到同一目标的名字（审查发现 ④）。
        // unix 上此用例预期两行都进计划（磁盘真区分大小写）。
        let target = tempdir().unwrap();
        let s1 = tempdir().unwrap();
        let s2 = tempdir().unwrap();
        let a = touch(s1.path(), "a.flac", b"x");
        let a_upper = touch(s2.path(), "A.flac", b"y");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Rename,
            &[a, a_upper],
            target.path(),
            false,
            None,
        )
        .unwrap();
        if cfg!(windows) {
            // 第二个被 rename 到 "a (1).flac"——与资源管理器行为一致
            let targets: Vec<_> = plan
                .entries
                .iter()
                .map(|e| {
                    e.audio
                        .target
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            // rename 保留**源文件**的大小写（"A.flac" → "A (1).flac"，与资源
            // 管理器一致），所以按归一口径比较，不比字面大小写
            assert_eq!(
                targets.iter().map(|t| t.to_lowercase()).collect::<Vec<_>>(),
                vec!["a.flac", "a (1).flac"]
            );
        } else {
            assert_eq!(plan.entries.len(), 2);
            assert_eq!(plan.entries[1].audio.target, target.path().join("A.flac"));
        }
    }

    /* build_plan：落点 / 冲突 / 歌词配对 */

    #[test]
    fn plan_flat_targets_root_directly() {
        let target = tempdir().unwrap();
        let src_dir = tempdir().unwrap();
        let src = touch(src_dir.path(), "song.flac", b"x");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Skip,
            std::slice::from_ref(&src),
            target.path(),
            false,
            None,
        )
        .unwrap();
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(
            plan.entries[0].audio.target,
            target.path().join("song.flac")
        );
        assert!(plan.entries[0].lrc.is_none());
        // 平铺时 root 就是 target_dir 本身
        assert_eq!(plan.root, target.path());
    }

    #[test]
    fn plan_with_folder_sanitizes_and_nests() {
        let target = tempdir().unwrap();
        let src = tempdir().unwrap();
        let s = touch(src.path(), "song.flac", b"x");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Skip,
            &[s],
            target.path(),
            false,
            Some("我/的歌单"),
        )
        .unwrap();
        // 非法字符清洗进了一级文件夹名
        assert_eq!(plan.root, target.path().join("我_的歌单"));
        assert_eq!(plan.entries[0].audio.target, plan.root.join("song.flac"));
    }

    #[test]
    fn plan_conflict_skip_counts_and_excludes() {
        let dir = tempdir().unwrap();
        let a = touch(dir.path(), "a.flac", b"x");
        let b = tempdir().unwrap();
        let s = touch(b.path(), "a.flac", b"y");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Skip,
            &[s, a],
            dir.path(),
            false,
            None,
        )
        .unwrap();
        // 目标同名 a.flac 已存在 → Skip 计数；a.flac 自己（源=目标同文件）→ 照搬
        // 注意 a.flac 的源与目标相同：resolve_target 撞上磁盘上的自己 → Skip
        assert_eq!(plan.entries.len(), 0);
        assert_eq!(plan.skipped, 2);
    }

    #[test]
    fn plan_conflict_rename_enumerates() {
        let dir = tempdir().unwrap();
        touch(dir.path(), "a.flac", b"old");
        touch(dir.path(), "a (1).flac", b"old1");
        let b = tempdir().unwrap();
        let s = touch(b.path(), "a.flac", b"new");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Rename,
            &[s],
            dir.path(),
            false,
            None,
        )
        .unwrap();
        assert_eq!(plan.entries[0].audio.target, dir.path().join("a (2).flac"));
    }

    #[test]
    fn plan_same_batch_duplicates_get_distinct_names() {
        // 同批两个同名源（不同目录）：第一个占原名，第二个拿 (1)——
        // 哪怕磁盘上 (1) 还不存在（taken 集合的意义）
        let a1 = tempdir().unwrap();
        let a2 = tempdir().unwrap();
        let target = tempdir().unwrap();
        let s1 = touch(a1.path(), "01.flac", b"x");
        let s2 = touch(a2.path(), "01.flac", b"y");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Rename,
            &[s1, s2],
            target.path(),
            false,
            None,
        )
        .unwrap();
        assert_eq!(plan.entries[0].audio.target, target.path().join("01.flac"));
        assert_eq!(
            plan.entries[1].audio.target,
            target.path().join("01 (1).flac")
        );
    }

    #[test]
    fn plan_counts_missing_sources_as_skipped() {
        let target = tempdir().unwrap();
        let ghost = target.path().join("ghost.flac");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Skip,
            &[ghost],
            target.path(),
            false,
            None,
        )
        .unwrap();
        assert!(plan.entries.is_empty());
        assert_eq!(plan.skipped, 1);
    }

    #[test]
    fn plan_lrc_follows_audio_rename() {
        let dir = tempdir().unwrap();
        touch(dir.path(), "song.flac", b"old");
        touch(dir.path(), "song.lrc", b"old-words");
        let src_dir = tempdir().unwrap();
        let audio = touch(src_dir.path(), "song.flac", b"new");
        touch(src_dir.path(), "song.lrc", b"new-words");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Rename,
            &[audio],
            dir.path(),
            true,
            None,
        )
        .unwrap();
        let lrc = plan.entries[0].lrc.as_ref().expect("lrc 必须配对");
        // 音频改名 (1)，词随新主名走
        assert_eq!(
            plan.entries[0].audio.target,
            dir.path().join("song (1).flac")
        );
        assert_eq!(lrc.target, dir.path().join("song (1).lrc"));
        assert_eq!(lrc.source, src_dir.path().join("song.lrc"));
    }

    #[test]
    fn plan_without_lyrics_flag_drops_lrc() {
        let dir = tempdir().unwrap();
        let src_dir = tempdir().unwrap();
        let audio = touch(src_dir.path(), "song.flac", b"x");
        touch(src_dir.path(), "song.lrc", b"words");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Skip,
            &[audio],
            dir.path(),
            false,
            None,
        )
        .unwrap();
        assert!(plan.entries[0].lrc.is_none());
    }

    /* run_transfer：内容 / mtime 契约 / 取消 / 失败 */

    #[test]
    fn run_copy_preserves_content_and_mtime() {
        let src_dir = tempdir().unwrap();
        let target = tempdir().unwrap();
        let audio = touch(src_dir.path(), "song.flac", b"payload");
        // 词必须先于 plan 建：计划期做存在性配对，plan 后建的词不在计划里
        let lrc = touch(src_dir.path(), "song.lrc", b"words");
        // 钉一个显著偏离"现在"的 mtime：恢复失败的话断言必红
        pin_mtime(&audio, 1_000_000_000);
        pin_mtime(&lrc, 1_000_000_000);

        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Skip,
            std::slice::from_ref(&audio),
            target.path(),
            true,
            None,
        )
        .unwrap();

        let summary = run_transfer(&plan, |_| {}, &AtomicBool::new(false));
        assert!(summary.failed.is_empty(), "failed: {:?}", summary.failed);
        assert_eq!(summary.transferred, 1);
        assert_eq!(summary.lrc_transferred, 1);
        assert_eq!(summary.renamed, 0);
        assert_eq!(summary.skipped, 0);
        assert!(!summary.cancelled);

        let dst = target.path().join("song.flac");
        assert_eq!(fs::read(&dst).unwrap(), b"payload");
        // mtime 收尾契约：目标 mtime == 源 mtime（relocate 的匹配前提）
        let got = fs::metadata(&dst).unwrap().modified().unwrap();
        assert_eq!(
            got.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
            1_000_000_000
        );
        let dst_lrc = target.path().join("song.lrc");
        assert_eq!(fs::read(&dst_lrc).unwrap(), b"words");
        let got_lrc = fs::metadata(&dst_lrc).unwrap().modified().unwrap();
        assert_eq!(
            got_lrc
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            1_000_000_000
        );
        // 拷贝不删源
        assert!(audio.is_file());
    }

    #[test]
    fn run_move_removes_source_and_keeps_mtime() {
        let target = tempdir().unwrap();
        let src_dir = tempdir().unwrap();
        let audio = touch(src_dir.path(), "song.flac", b"payload");
        pin_mtime(&audio, 1_500_000_000);

        let plan = build_plan(
            TransferMode::Move,
            NamePolicy::Skip,
            std::slice::from_ref(&audio),
            target.path(),
            false,
            None,
        )
        .unwrap();
        let summary = run_transfer(&plan, |_| {}, &AtomicBool::new(false));
        assert_eq!(summary.transferred, 1);
        assert!(summary.failed.is_empty());
        // tempdir 内 = 同卷 rename 路径：源消失、内容与 mtime 都在目标上
        assert!(!audio.exists());
        let dst = target.path().join("song.flac");
        assert_eq!(fs::read(&dst).unwrap(), b"payload");
        let got = fs::metadata(&dst).unwrap().modified().unwrap();
        assert_eq!(
            got.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
            1_500_000_000
        );
    }

    #[test]
    fn run_reports_progress_per_file() {
        let src_dir = tempdir().unwrap();
        let target = tempdir().unwrap();
        let sources: Vec<PathBuf> = (0..3)
            .map(|i| touch(src_dir.path(), &format!("t{i}.flac"), b"x"))
            .collect();
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Skip,
            &sources,
            target.path(),
            false,
            None,
        )
        .unwrap();
        let mut frames = Vec::new();
        let summary = run_transfer(
            &plan,
            |p| frames.push((p.done, p.total)),
            &AtomicBool::new(false),
        );
        assert_eq!(summary.transferred, 3);
        // 每文件一帧：done 从 0 计，total 恒等于条目数
        assert_eq!(frames, vec![(0, 3), (1, 3), (2, 3)]);
    }

    #[test]
    fn run_cancel_stops_between_files() {
        let src_dir = tempdir().unwrap();
        let target = tempdir().unwrap();
        let sources: Vec<PathBuf> = (0..3)
            .map(|i| touch(src_dir.path(), &format!("t{i}.flac"), b"x"))
            .collect();
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Skip,
            &sources,
            target.path(),
            false,
            None,
        )
        .unwrap();
        // 第一帧之后置取消：已完成的不回滚，剩下的不搬。
        // cancel 走 Arc 克隆进闭包——闭包可变捕获与第二参数不能再共用同一引用
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_in = Arc::clone(&cancel);
        let mut first = true;
        let summary = run_transfer(
            &plan,
            move |_| {
                if first {
                    cancel_in.store(true, Ordering::Relaxed);
                    first = false;
                }
            },
            &cancel,
        );
        assert!(summary.cancelled);
        assert_eq!(summary.transferred, 1);
        assert!(target.path().join("t0.flac").is_file());
        assert!(!target.path().join("t1.flac").exists());
    }

    #[test]
    fn run_records_failure_when_source_vanishes_after_plan() {
        // 计划之后、执行之前源被删：失败进明细，不中断后续
        let src_dir = tempdir().unwrap();
        let target = tempdir().unwrap();
        let s1 = touch(src_dir.path(), "a.flac", b"x");
        let s2 = touch(src_dir.path(), "b.flac", b"y");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Skip,
            &[s1.clone(), s2],
            target.path(),
            false,
            None,
        )
        .unwrap();
        fs::remove_file(&s1).unwrap();
        let summary = run_transfer(&plan, |_| {}, &AtomicBool::new(false));
        assert_eq!(summary.transferred, 1);
        assert_eq!(summary.failed.len(), 1);
        assert!(summary.failed[0].path.contains("a.flac"));
        assert!(target.path().join("b.flac").is_file());
    }

    #[test]
    fn run_counts_renamed_audio() {
        let src_dir = tempdir().unwrap();
        let target = tempdir().unwrap();
        touch(target.path(), "song.flac", b"existing");
        let audio = touch(src_dir.path(), "song.flac", b"new");
        let plan = build_plan(
            TransferMode::Copy,
            NamePolicy::Rename,
            &[audio],
            target.path(),
            false,
            None,
        )
        .unwrap();
        let summary = run_transfer(&plan, |_| {}, &AtomicBool::new(false));
        assert_eq!(summary.transferred, 1);
        assert_eq!(summary.renamed, 1);
        assert!(target.path().join("song (1).flac").is_file());
    }
}
