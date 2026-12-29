"""配置生成：`config.yaml` 长什么样、放在哪，全归这里。

## 为什么这属于工具侧

YAML 键名（`library` / `directory` / `plugins`）、单引号转义规则、哪个键可以省——
这些都是 beets 的知识。外部宿主不该知道，否则 beets 改配置格式就得跟着改宿主。
宿主/环境只提供**事实**，通过环境变量传进来：

    AIYA_BEETS_HOME    数据根
    AIYA_BEETS_DEST    整理落点（可选；没给就不写 directory）

## 两个刻意的"不"

1. **已存在的 config.yaml 里，除了 `directory` / `plugins` / `xtractor` 段，
   一个字都不动**。用户手改过的配置不能被工具每次启动覆盖；要恢复默认就删掉
   这个文件。
2. **没有落点时省略 directory 行**。瞎猜一个目录比不写更糟——猜错等于把用户的
   文件 move 到他没预期的地方（`config['directory']` 恒有内置默认 `~/Music`，
   所以"不写"和"写默认"是两件事）。

## 为什么 `directory` / `plugins` 是例外

它们**不是用户偏好，是工具事实**：整理落点（`AIYA_BEETS_DEST`）由部署决定，
用户没有编辑入口；`plugins` 跟着安装事实走（依赖装了不启用等于白装）。省略
`directory` 时 beets 的 `move/copy` 落到内置默认 `~/Music`，与部署意图脱节——
所以这两行各自单独走外科式同步（`_sync_directory` / `_sync_plugins`）：只改
这一行（没有就插在合适位置），其余行逐字节保留。契约面见 config_contract.py
的「workbench directory 外科式同步」。

## xtractor 段为什么也走外科式同步

`xtractor` 插件的 `write` 默认是 `yes`——命中即 `item.try_write()` 把 bpm 写回
音频文件，用户音频被改却没有任何报错。所以只要 xtractor 在启用清单里，
`write: no` 就是必须钉死的安全闸，`essentia_extractor`（spawn 的外部程序没有
默认位置）与 `extractor_profile`（Gaia 构建下 highlevel 全开）是它必须的运行
参数。这三类都是**工具事实**而不是用户偏好，与 `directory` 同类处理：只动
`xtractor:` 这一段，其余逐字节保留。
"""

from __future__ import annotations

import json
import os
import re
import sys
from pathlib import Path

from .plugins import (
    DEFAULT_PLUGINS,
    REQUIRED_PLUGINS,
    exe_path,
    find_forced_plugin,
    usable_plugins,
)

# 社区 x64 构建（brendanerofeev/essentia gaia-win64-2，源起 regorxxx 的
# Actions 构建），highlevel 打开——danceability / mood 等 SVM 特征由此产出；
# svm_models 指向与提取器同级的 models/ 目录（12 件 .history，随包/随装分发，
# 渲染时解析成绝对路径——模型不是可执行文件，走 binaries 表的 models/ 子路径）。
XTRACTOR_MODEL_FILES: tuple[str, ...] = (
    "danceability", "gender", "genre_rosamerica", "mood_acoustic",
    "mood_aggressive", "mood_electronic", "mood_happy", "mood_sad",
    "mood_party", "mood_relaxed", "voice_instrumental", "moods_mirex",
)


def xtractor_profile(exe: str | Path) -> dict[str, object]:
    """提取档位：highlevel 全开，模型按提取器同级的 models/ 解析成绝对路径。

    12 件的清单与 binaries 表的 `svm-*` 条目一一对应（models/<名>.history），
    缺哪件在 xtractor 命令的自检里会响，不在这里吞。
    """
    base = Path(exe).parent
    return {
        "outputFormat": "json",
        "highlevel": {
            "compute": 1,
            "svm_models": [
                yaml_path(base / "models" / f"{name}.history")
                for name in XTRACTOR_MODEL_FILES
            ],
        },
    }


class ConfigError(Exception):
    """配置层的错误基类。"""


class ConfigConflict(ConfigError):
    """环境自相矛盾（`BEETSDIR` 与 `AIYA_BEETS_HOME` 分家）。

    宁可启动失败，也不要库悄悄落到另一个位置——分家后的现象是"配置生效了
    但库不对"，排查成本远高于一条明确的启动错误。
    """


def _norm(p: str | Path) -> str:
    """路径比较口径：展开 ~、绝对化、Windows 下大小写归一。

    不用 `resolve()`：它会解析符号链接（用户把 home 链到别的盘时反而对不上），
    而且对不存在的路径行为随版本变过。这里要的是"看起来是不是同一个位置"。
    """
    return os.path.normcase(os.path.abspath(os.path.expanduser(str(p))))


def _home_env() -> str | None:
    """`AIYA_BEETS_HOME`（新名）优先，`AIYA_BEETS_DIR`（dev 脚本的旧名）兜底。"""
    for key in ("AIYA_BEETS_HOME", "AIYA_BEETS_DIR"):
        val = os.environ.get(key)
        if val:
            return val
    return None


def data_home() -> Path:
    """数据根：环境变量优先，否则用 beets 自己的默认配置目录。"""
    val = _home_env()
    if val:
        return Path(val)
    from beets import config as beets_config

    return Path(str(beets_config.config_dir()))


def apply_env() -> None:
    """把 `AIYA_BEETS_HOME` 翻译成 beets 认的 `BEETSDIR`，并校验两者不打架。

    **必须在任何 `import beets` 之前调用**：beets 在导入时就把 config_dir
    定下来了，之后再改环境变量没有用（实测：只设 AIYA_BEETS_HOME 时，
    config.yaml 写在自定义目录，而库文件仍落在 `%APPDATA%\\beets` —— 两处分裂，
    用户看到的是"配置生效了但库不对"）。

    `BEETSDIR` 不走"显式给的优先、其余不管"：锁文件、ops 登记簿、断点都按
    `data_home()` 定位。外部环境里残留的 `BEETSDIR` 会让 **beets 写 A 家、
    锁建在 B 家**——所以两者都在且不等时直接抛 `ConfigConflict`，fail-fast 不猜。
    """
    beetsdir = os.environ.get("BEETSDIR")
    home = _home_env()
    if beetsdir and home and _norm(beetsdir) != _norm(home):
        raise ConfigConflict(
            "BEETSDIR and AIYA_BEETS_HOME point to different homes, refusing to start to avoid writing the wrong library: "
            f"BEETSDIR={beetsdir}  AIYA_BEETS_HOME={home}. "
            "Both must match (they must stay in sync; remove one of them)."
        )
    if beetsdir:
        return
    if home:
        os.environ["BEETSDIR"] = str(Path(home).expanduser())


def dest_root() -> str | None:
    """**整理落点**：copy/move 的目标根（写进 `directory`）。"""
    val = (os.environ.get("AIYA_BEETS_DEST") or "").strip()
    return os.path.expanduser(val) if val else None


def yaml_path(p: str | Path) -> str:
    """YAML 单引号字符串：里面的反斜杠是字面量，Windows 路径不用再转义。

    双引号里 `\\M` 会被当成转义序列——这是这类配置文件最经典的坑。
    """
    return "'" + str(p).replace("'", "''") + "'"


def render_config(home: Path, root: str | None, plugins: list[str] | None = None) -> str:
    """生成 config.yaml 正文（纯函数，可单测）。

    刻意只有三行起步——library、可选 directory、plugins（外加 xtractor 启用时
    的强制参数段）。beets 的其余配置保持它自己的默认（用户的家，用户做主）。
    """
    return _render_workbench(home, root, plugins)


def _render_workbench(home: Path, root: str | None, plugins: list[str] | None) -> str:
    if plugins is not None:
        names = list(plugins)
    else:
        # 用户/部署记过的清单优先（装了不启用等于白装）；
        # 没记过才用表里的默认清单
        names = settings_plugins(home) or [p.name for p in DEFAULT_PLUGINS]
    # required 插件（beets 内置元数据源）恒并入：刮削燃料不随勾选集走
    names = list(names) + [n for n in REQUIRED_PLUGINS if n not in names]
    names = _drop_unusable(names, "workbench")
    lines = [
        "# Generated by AIYA Music; edited lines are preserved (delete this file to restore defaults)",
        f"library: {yaml_path(home / 'library.db')}",
    ]
    if root:
        lines.append(f"directory: {yaml_path(root)}")
    lines.append("plugins: " + " ".join(names) if names else "plugins: []")
    lines += _xtractor_section_lines(names)
    return "\n".join(lines) + "\n"


def _xtractor_section_lines(names: list[str]) -> list[str]:
    """xtractor 启用且提取器在位时的强制参数段（否则返回空——什么都不追加）。

    `write: no` 是安全闸（插件默认 yes 会把 bpm 写回音频文件）；
    `essentia_extractor` 是 spawn 的外部程序位置（没有默认值，是占位符）；
    `extractor_profile` 是 Gaia 构建的提取档位（highlevel 全开才出 danceability/mood）。
    """
    if "xtractor" not in names:
        return []
    found = exe_path("streaming_extractor_music")
    if not found:
        return []
    spec = find_forced_plugin("xtractor")
    rows: list[tuple[str, object]] = list(spec.forced) if spec else []
    rows.append(("essentia_extractor", yaml_path(found)))
    rows.append(("extractor_profile", xtractor_profile(found)))
    return ["xtractor:"] + _render_tree(rows, 4)


def _drop_unusable(names: list[str], where: str) -> list[str]:
    """剔掉"外部依赖还缺"的插件，并在 stderr 说明剔了谁。

    为什么必须剔：`plugins: replaygain` 而 PATH 上没有 ffmpeg 时，beets 的**任何**
    子命令都起不来（插件在启动时初始化，`UserError` 直接抛）。写了却缺 exe，
    不是"该功能降级"，是"组件不可用"。

    为什么只在这里剔、不改 `settings.json`：用户的选择要留着。等他补上工具
    （`aiya-beets bins`）之后，下一次渲染自动恢复启用——不需要重新勾一遍。
    """
    kept = usable_plugins(names)
    dropped = [n for n in names if n not in kept]
    if dropped:
        # stderr 而不是 stdout：协议帧只走 stdout，这条是给人排查用的
        print(
            f"[aiya-beets] {where}: {', '.join(dropped)} missing external tools, not enabled this time"
            " (aiya-beets bins can fetch them)",
            file=sys.stderr,
        )
    return kept


SETTINGS_FILE = "settings.json"


def settings_plugins(home: Path | None = None) -> list[str] | None:
    """部署记录在 `settings.json` 里的启用清单（`None` = 没记过）。

    为什么读这里而不是再开一个环境变量：`settings.json` 本来就在同一个 home
    下。给同一个事实开第二条通路，两条一旦不一致，症状就是"装了、config 里
    没启用"——这类静默不一致最难查。
    坏 JSON / 缺键 / 空数组都按"没记过"处理：配置坏了不该让组件整体不可用。
    """
    base = home or data_home()
    try:
        doc = json.loads((base / SETTINGS_FILE).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    raw = doc.get("plugins") if isinstance(doc, dict) else None
    if not isinstance(raw, list):
        return None
    names = [str(x).strip() for x in raw if isinstance(x, str) and x.strip()]
    return names or None


# `directory:` 行（含行尾），用来做外科式替换。故意只认行首：被注释掉的
# `# directory:` 不该被当成"已经有这一行"。
_DIRECTORY_LINE = re.compile(r"^directory:[^\n]*$", re.MULTILINE)


def _sync_directory(text: str, root: str) -> str:
    """把 `directory` 行改成 `root`，**其余行逐字节保留**。

    为什么不整份重渲染：workbench 是用户的家，`plugins`、`path_formats`、
    他自己加的任何行都算他的；整份重写等于每次启动回滚一次他的配置。

    但 `directory` 是例外——它是工具事实（整理落点），而且必须跟着变，
    否则第一次没配目录时省掉的那一行永远补不回来，`move/copy` 就落到 beets
    内置默认的 `~/Music`（`directory` 单独同步的原因，见模块头）。
    """
    want = f"directory: {yaml_path(root)}"
    if _DIRECTORY_LINE.search(text):
        # 用函数替换而不是字符串：路径里的反斜杠会被 re.sub 当转义序列吃掉
        return _DIRECTORY_LINE.sub(lambda _m: want, text, count=1)
    # 没有就插在 library 行之后：beets 的键顺序无所谓，但人读起来这两行挨着最自然
    lines = text.splitlines(keepends=True)
    for i, line in enumerate(lines):
        if line.startswith("library:"):
            lines.insert(i + 1, want + "\n")
            return "".join(lines)
    return want + "\n" + text


# `plugins:` 行（含行尾）。同样只认行首：注释掉的 `# plugins:` 不算。
_PLUGINS_LINE = re.compile(r"^plugins:[^\n]*$", re.MULTILINE)


def _sync_plugins(text: str, names: list[str]) -> str:
    """把 `plugins:` 行改成 `names`，**其余行逐字节保留**。

    为什么这是工具事实而不是用户偏好：安装事实（`install --plugins`）把哪些
    依赖装进包内 site-packages，config 里就该启用哪些。config 里不启用，
    等于装了个摆设。所以它要跟着 `settings.json` 走，与 `directory` 同一类
    处理（外科式替换一行）。

    空清单写成 `plugins: []` 而不是留空：空值是 YAML 的 None，
    beets 的 `as_str_seq` 对它怎么处理不值得赌。
    """
    want = "plugins: " + (" ".join(names) if names else "[]")
    if _PLUGINS_LINE.search(text):
        return _PLUGINS_LINE.sub(lambda _m: want, text, count=1)
    lines = text.splitlines(keepends=True)
    # 插在 library/directory 之后：beets 的键顺序无所谓，人读起来挨着最自然
    for anchor in ("directory:", "library:"):
        for i, line in enumerate(lines):
            if line.startswith(anchor):
                lines.insert(i + 1, want + "\n")
                return "".join(lines)
    return want + "\n" + text


def _render_tree(rows: list[tuple[str, object]], indent: int) -> list[str]:
    """按 4 空格层级渲染 `key: value`（`dict` 值往下嵌一层，`list` 值出 `- 项`）。

    为什么需要层级：xtractor 的 `extractor_profile.highlevel.compute` 是 confuse
    的**真嵌套**键。写成点号扁键（`extractor_profile.highlevel.compute: 0`）是
    查不到的——confuse 把 `config['a.b']` 拆成两层去找，而 YAML 里那是一个
    字面 key（这条在验证脚本里踩过：插件报 `Key 'extractor_profile' is not defined`）。
    列表：`svm_models` 是 essentia 配置里的真 YAML 数组，repr 一行串会让
    反斜杠翻倍、提取器拿到的是坏路径。
    """
    out: list[str] = []
    pad = " " * indent
    for key, value in rows:
        if isinstance(value, dict):
            out.append(f"{pad}{key}:")
            out += _render_tree(list(value.items()), indent + 4)
        elif isinstance(value, (list, tuple)):
            out.append(f"{pad}{key}:")
            for item in value:
                out.append(f"{pad}    - {item}")
        else:
            out.append(f"{pad}{key}: {value}")
    return out


def _plugin_names(value: object) -> list[str]:
    """`plugins:` 的两种写法都收：`xtractor lastgenre` 与 `[xtractor, lastgenre]`。"""
    if value is None:
        return []
    text = str(value).strip().strip("[]")
    return [part for part in text.replace(",", " ").split() if part]


# `xtractor:` 段（含行尾）：段头行 + 其后所有缩进行（4+ 空格）或空行。
# 只认行首：注释掉的 `# xtractor:` 不算。段尾由下一个顶层键（无缩进）终止。
# 缩进行带 `\n?`：手编辑过的文件可能没有尾随换行，若最后一行吃不到，
# sub 会在新段尾部留下旧行（重复键，YAML 取后者）——安全闸就漏了。
_XTRACTOR_SECTION = re.compile(r"^xtractor:\n(?:[ \t]+.*\n?|\n)*", re.MULTILINE)


def xtractor_section_text(text: str) -> str | None:
    """取落盘 config.yaml 里的 `xtractor:` 段原文（没有该段返回 None）。

    xtractor 命令跑之前的落盘自检用它：闸对盘上的文本做，不对内存里的
    期望值做——盘上的才是 beets 要读的。
    """
    m = _XTRACTOR_SECTION.search(text)
    return m.group(0) if m else None


def _sync_xtractor(text: str) -> str:
    """按 `plugins:` 行的最终清单，外科式同步 `xtractor:` 段，**其余逐字节保留**。

    - xtractor 在启用清单且提取器在位 → 段渲染成期望形状（替换旧段或插在
      `plugins:` 行之后）；
    - xtractor 不在清单、或提取器不在位 → **不动**：清单一侧已经把它剔掉
      （`_drop_unusable`），残留段对 beets 无害（插件不加载就不读参数），
      手删是用户的自由。

    与 `directory`/`plugins` 同一纪律：工具事实自动到位，用户偏好不碰。
    """
    names = _plugin_names(_PLUGINS_LINE.search(text).group(0)[len("plugins:"):]) if _PLUGINS_LINE.search(text) else []
    if "xtractor" not in names:
        return text
    section = "\n".join(_xtractor_section_lines(names)) + "\n"
    if not section.strip():
        return text
    if _XTRACTOR_SECTION.search(text):
        # 段内路径含反斜杠，必须用函数替换而不是字符串模板
        return _XTRACTOR_SECTION.sub(lambda _m: section, text, count=1)
    lines = text.splitlines(keepends=True)
    for i, line in enumerate(lines):
        if line.startswith("plugins:"):
            lines.insert(i + 1, section)
            return "".join(lines)
    return text


def ensure_config(home: Path | None = None) -> Path:
    """确保 config.yaml 存在且合规，返回它的路径。

    * 不存在：按模板渲染（三行 + xtractor 强制段，如启用）；
    * 已存在：只同步三类工具事实（`directory` / `plugins` / `xtractor` 段），
      其余逐字节保留。

    写入失败抛 OSError（调用方决定是警告还是致命）。
    """
    base = home or data_home()
    base.mkdir(parents=True, exist_ok=True)
    path = base / "config.yaml"

    if not path.is_file():
        path.write_text(
            render_config(base, dest_root()), encoding="utf-8", newline="\n"
        )
    else:
        text = path.read_text(encoding="utf-8")
        want = text
        root = dest_root()
        if root:
            want = _sync_directory(want, root)
        chosen = settings_plugins(base)
        if chosen:
            # 勾了但外部工具还没下载的，这一版先不启用（否则 beets 起不来）。
            # settings.json 不改：等 bins 补齐后下一次启动自动恢复。
            # required 插件（元数据源）在同步时恒并入——存量 config 没有
            # musicbrainz 的，一次会话启动就补齐。前提是 settings.plugins 有
            # 记录（chosen 非空才走这条支路）：settings 缺键/空数组的存量
            # 环境不会在这里补齐。
            want = _sync_plugins(want, _drop_unusable(list(chosen) + [n for n in REQUIRED_PLUGINS if n not in chosen], "workbench"))
        want = _sync_xtractor(want)
        if want != text:
            path.write_text(want, encoding="utf-8", newline="\n")
    return path
