"""卸载：宿主对 bundle 目录整层删除前的过闸与算账脚本（`install` 的反向操作）。

## 边界

现行安装形态是便携包：安装产物是 bundle 自足解释器带起来的整层——beets
本体、pip 依赖、用户勾选的插件全在包内 site-packages，没有 venv。卸载
对象就是这一整层（beets 无更新路径，只有安装与卸载），账目与放行都按
bundle 形态算。

**数据不归它管**：`beets/`（用户库的 library.db / config / ops.jsonl）与
`beets-index/`（索引家退役遗留：分析库 / enrich.db）虽然也在
数据目录内，但它们是用户资产、不是安装产物——删了它们等于销毁用户没让删
的分析结果，一律留盘不清。

## 为什么删目录而不是 `pip uninstall`

venv 是私有的：删目录既彻底又不依赖 pip 的状态。逐包 uninstall 会漏掉
`__pycache__`、空的 `bin/`、以及 pip 自己不认识的残留（比如 ——target 装进去的
`aiya_beets` 源码目录）。

## 目标（唯一形态）

    uninstall --target {data_root}/beets-tool    # 整层：bundle + bin（宿主用）

卸载要撤回"安装往这一层放的**全部**东西"——bundle 自足解释器和 bin/ 里的
外置工具都不在任何子目录内。没有别的目标形态：两轨时代的 venv 安装已退役。

## 安全闸

这个脚本会 `rmtree`，参数来自外部（宿主/命令行）。所以：
1. 必须是**已存在**的目录，且 resolves 后仍是它自己（不被 junction 骗）；
2. 必须看起来是安装产物（`beets-tool` 目录名，或 `venv/` `bundle/` `bin/`
   任一存在——后者兼容旧装残留的目录形状），否则拒绝——防止把 `D:\\Music` 传进来；
3. 拒绝盘根 / 用户主目录 / Windows 与 Program Files；
4. **拒绝删除自己所在的目录树**：Windows 上运行中的 exe 删不掉（实测
   `DeleteFileW` 返回 0、错误码 5 access denied，同目录的普通文件返回 1 可删）。
   从 venv 里跑 `uninstall --target <venv>` 必然删一半就失败，所以真删时直接
   拒绝并说明"由外部执行"。`--dry-run` 不受这条限制——**宿主正是靠它拿计划**。
5. 先统计再删，把"删了什么、多少字节"报给宿主（UI 要显示，用户要能判断）。

## 为什么宿主只借用 `--dry-run`

`aiya-beets uninstall` 的执行体就在被删目录里（第 4 条），所以"交接给工具侧删"
在 Windows 上不成立。实际分工是：**工具侧出计划并过闸，宿主执行删除**。
这样四道闸照旧生效，而删除动作由不在目录树内的进程做。
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import sys
from pathlib import Path

def emit(obj: dict) -> None:
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def _dangerous(target: Path) -> str | None:
    """返回拒绝理由；None = 可以删。"""
    parts = target.parts
    # 盘根（Windows: ("C:\\",) / POSIX: ("/",)）
    if len(parts) <= 1:
        return "target is a drive root"
    home = Path.home().resolve()
    try:
        if target.resolve() == home:
            return "target is the user home directory"
    except OSError:
        pass
    for env_key in ("SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"):
        val = os.environ.get(env_key)
        if not val:
            continue
        try:
            sysdir = Path(val).resolve()
        except OSError:
            continue
        try:
            if target.resolve() == sysdir or sysdir in target.resolve().parents:
                return f"target is inside the system directory {sysdir}"
        except OSError:
            pass
    return None


def _measure(target: Path) -> tuple[int, int]:
    """(文件数, 字节数)。先把账算清再删——删完就没法报了。"""
    files = 0
    size = 0
    for root, _dirs, names in os.walk(target):
        for name in names:
            p = Path(root) / name
            try:
                if p.is_symlink():
                    continue  # 不跟随，也不算它的体积
                size += p.stat().st_size
                files += 1
            except OSError:
                continue
    return files, size


def _looks_like_install(target: Path) -> str | None:
    """返回拒绝理由；None = 看起来是安装产物。

    目标必须是"目录名是 beets-tool，或含 venv/bundle/bin 任一"：卸载对象
    就是安装器自己造出来的整层，不是任何目录都可能满足的形状。
    """
    if target.name == "beets-tool":
        return None
    if any((target / name).is_dir() for name in ("venv", "bundle", "bin")):
        return None
    return f"does not look like a beets-tool install directory (not beets-tool and has no venv/bundle/bin): {target}"


def _contains_self(target: Path) -> bool:
    """目标目录树里有没有**当前解释器**。

    Windows 上运行中的 exe 持有映像节锁，`rmtree` 到它必然失败（实测
    `DeleteFileW` 错误码 5）。从 venv 里卸载 venv 就会撞上——那不是"用户没退出
    应用"这类可恢复的错，是结构上不可能成功，所以要提前拒，别删一半。
    """
    try:
        Path(sys.executable).resolve().relative_to(target)
        return True
    except (ValueError, OSError):
        return False


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(
        prog="aiya-beets uninstall",
        description="remove installed artifacts (dependencies / beets / plugins / external tools); data directories are untouched",
    )
    ap.add_argument("--target", required=True, help="the whole beets-tool install layer (bundle + bin)")
    ap.add_argument("--dry-run", action="store_true", help="report what would be removed without deleting")
    args = ap.parse_args(argv)

    raw = Path(args.target)
    if not raw.exists():
        # 幂等：已经没有了就是成功，不是错误（重装前先卸载的脚本会撞到这点）
        emit({"type": "done", "stage": "done", "removed": False,
              "target": str(raw), "files": 0, "bytes": 0,
              "message": "directory does not exist, nothing to uninstall"})
        return 0
    if raw.is_symlink():
        emit({"type": "error", "stage": "prepare",
              "message": f"target is a symlink, refusing to follow: {raw}"})
        return 2

    target = raw.resolve()
    why = _dangerous(target)
    if why:
        emit({"type": "error", "stage": "prepare", "message": f"uninstall refused: {why} ({target})"})
        return 2

    why = _looks_like_install(target)
    if why:
        emit({"type": "error", "stage": "prepare", "message": f"uninstall refused: {why}"})
        return 2

    files, size = _measure(target)
    emit({
        "type": "progress", "stage": "prepare",
        "message": f"will remove {target} ({files} files, {size / 2**20:.1f} MB)",
    })
    if args.dry_run:
        emit({"type": "done", "stage": "done", "removed": False, "target": str(target),
              "files": files, "bytes": size, "dryRun": True})
        return 0

    if _contains_self(target):
        emit({
            "type": "error", "stage": "prepare",
            "message": (
                f"refusing to delete: the current interpreter lives inside the target directory ({sys.executable}). "
                "A running exe cannot be deleted on Windows; let the host or a script in another directory do it"
            ),
        })
        return 2

    try:
        shutil.rmtree(target)
    except OSError as e:
        # 最常见的原因：sidecar 还在跑、或用户的杀软正扫着目录
        emit({
            "type": "error", "stage": "remove",
            "message": f"failed to delete ({type(e).__name__}: {e}). Quit the app and try again",
        })
        return 3
    if target.exists():
        emit({"type": "error", "stage": "remove", "message": f"directory still exists after deletion: {target}"})
        return 3

    emit({"type": "done", "stage": "done", "removed": True, "target": str(target),
          "files": files, "bytes": size,
          "message": "environment removed; the organize and analysis libraries are untouched (managed by the app)"})
    return 0
