# -*- coding: utf-8 -*-
"""workbench 单家契约：用户库的配置生成与外科式同步。

索引家退役后只剩一个家；这一批全部是**安全前提**，测试照着门禁写：

  [1] fresh 渲染：三行起步 + required 并集 + 用户清单优先
  [2] 环境两态：BEETSDIR 与 AIYA_BEETS_HOME 分家必须拒绝启动
  [3] status（真子进程）：库路径/配置目录/数据根/整理根如实上报
  [4] 锁跟数据根走：不同 AIYA_BEETS_HOME 的锁互不影响
  [5] BEETSDIR 冲突：启动即一条 E_CONFIG 信封，退出码 2
  [6] workbench directory 外科式同步（工具事实跟着变，别的行不动）
  [7] workbench plugins 外科式同步（选中 / 缺键 / 空数组三向）
  [8] 缺外部工具即剔除（写了却缺 exe 会锁死整个组件）
  [9] xtractor 段：启用且提取器在位时强制参数齐全（write:no 安全闸 /
      essentia_extractor 绝对路径 / 提取档位 highlevel.compute=1 + svm_models
      逐件实存），已存在 config 也能外科式恢复；xtractor 不在清单则不动
  [10] xtractor 缺 Essentia → 段一并不渲染（写了就是"假开"）

只用临时目录，不碰真实数据目录。
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.dirname(HERE)
TOOL_SRC = os.path.join(TOOL, "src")
VENV_PY = os.path.join(TOOL, ".venv", "Scripts", "python.exe")
if not os.path.exists(VENV_PY):
    VENV_PY = os.path.join(TOOL, ".venv", "bin", "python")
PYTHON = os.environ.get("AIYA_BEETS_PYTHON") or VENV_PY
sys.path.insert(0, TOOL_SRC)

from aiya_beets import cfg, plugins  # noqa: E402

WORK = tempfile.mkdtemp(prefix="aiya-workbench-")

HOME_WB = os.path.join(WORK, "beets")
DEST = os.path.join(WORK, "music")
os.makedirs(HOME_WB)
os.makedirs(DEST)

# 外部二进制目录：`{data_root}/beets-tool/bin`。
# 这里放一个**占位文件**就够——渲染只问"在不在"，不跑 probe（那是 bins 的事）。
BIN_DIR = os.path.join(WORK, "beets-tool", "bin")
os.makedirs(BIN_DIR)
ESSENTIA_STUB = os.path.join(BIN_DIR, "streaming_extractor_music.exe")
Path(ESSENTIA_STUB).write_bytes(b"stub")
# xtractor 的 exe 清单全集：提取器 + Qt5Core（Gaia 构建非静态链接）+ 12 件 SVM 模型（bin/models/ 子路径）。缺一件
# usable_plugins 就会把 xtractor 剔掉，渲染里就没有 xtractor 段——所以这里一次性把清单造齐。
Path(BIN_DIR, "Qt5Core.dll").write_bytes(b"stub")
for _name in cfg.XTRACTOR_MODEL_FILES:
    _mp = Path(BIN_DIR, "models", f"{_name}.history")
    _mp.parent.mkdir(parents=True, exist_ok=True)
    _mp.write_bytes(b"stub")
# 子进程与进程内都从这里找 bin/：`AIYA_BEETS_HOME` 的上一级推出来的位置
# 恰好就是 WORK/beets-tool/bin，但进程内测试没有设 HOME，所以显式指一次。
os.environ.setdefault("AIYA_BEETS_BIN_DIR", BIN_DIR)


def norm(p: str) -> str:
    """路径比较口径：与 cfg 内部一致（绝对化 + Windows 大小写归一）。"""
    return os.path.normcase(os.path.abspath(p))


def child_env(home: str, **extra) -> dict:
    """子进程环境：只给事实，且清掉父进程里可能残留的 BEETSDIR。"""
    env = dict(os.environ)
    env.pop("BEETSDIR", None)
    env.pop("AIYA_BEETS_DIR", None)
    env.pop("AIYA_BEETS_PROFILE", None)
    env["AIYA_BEETS_HOME"] = home
    env["PYTHONPATH"] = TOOL_SRC
    env["PYTHONIOENCODING"] = "utf-8"
    env["PYTHONUTF8"] = "1"
    env.update({k: v for k, v in extra.items() if v is not None})
    return env


def run_status(home: str, **extra):
    """跑一次 `status` 子进程，返回 (returncode, 解析后的 JSON 或 None, 原始 stdout)。"""
    proc = subprocess.run(
        [PYTHON, "-m", "aiya_beets", "status"],
        capture_output=True, text=True, encoding="utf-8", errors="replace",
        env=child_env(home, **extra),
    )
    line = next((x for x in proc.stdout.splitlines() if x.strip()), "")
    try:
        payload = json.loads(line) if line else None
    except json.JSONDecodeError:
        payload = None
    return proc.returncode, payload, proc.stdout


try:
    # 1. fresh 渲染：三行起步 + required 并集 + 用户清单优先
    text = cfg.render_config(Path(HOME_WB), DEST)
    assert f"library: {cfg.yaml_path(Path(HOME_WB) / 'library.db')}" in text, text
    assert f"directory: {cfg.yaml_path(DEST)}" in text, text
    line = next(ln for ln in text.splitlines() if ln.startswith("plugins:"))
    names = set(line[len("plugins:"):].split())
    # DEFAULT（profiles.workbench）∪ REQUIRED（musicbrainz），required 恒并入
    assert names == set(plugins.WORKBENCH_DEFAULT_PLUGINS) | set(plugins.REQUIRED_PLUGINS), names
    assert "xtractor:" not in text, "默认清单没有 xtractor，不该出现 xtractor 段"
    # 没给落点 → 省略 directory（瞎猜比不写更糟）
    no_root = cfg.render_config(Path(HOME_WB), None)
    assert "directory:" not in no_root, no_root
    print("[1] fresh 渲染 OK（三行 + required 并集 + 缺落点省略 directory）")

    # 2. 环境：分家必拒
    saved = {k: os.environ.get(k) for k in ("BEETSDIR", "AIYA_BEETS_HOME")}
    try:
        for k in saved:
            os.environ.pop(k, None)
        # 只有 home → 翻译出 BEETSDIR
        os.environ["AIYA_BEETS_HOME"] = HOME_WB
        cfg.apply_env()
        assert norm(os.environ["BEETSDIR"]) == norm(HOME_WB), os.environ["BEETSDIR"]
        # 两者相等 → 放行
        os.environ["BEETSDIR"] = HOME_WB
        cfg.apply_env()
        # 两者不等 → 拒绝
        os.environ["BEETSDIR"] = os.path.join(WORK, "other")
        try:
            cfg.apply_env()
            raise AssertionError("BEETSDIR 与 AIYA_BEETS_HOME 分家必须拒绝启动")
        except cfg.ConfigConflict:
            pass
    finally:
        for k, v in saved.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
    print("[2] 环境两态 OK（分家拒绝 / 相等放行 / 翻译到位）")

    # 3. status：字段如实上报
    code_wb, wb, raw_wb = run_status(HOME_WB, AIYA_BEETS_DEST=DEST)
    assert code_wb == 0 and wb, f"workbench status 失败：{raw_wb[:300]}"
    assert norm(wb["libraryPath"]) == norm(os.path.join(HOME_WB, "library.db")), wb["libraryPath"]
    assert norm(wb["configDir"]) == norm(HOME_WB), wb["configDir"]
    assert norm(wb["dataHome"]) == norm(HOME_WB), wb["dataHome"]
    assert norm(wb["libraryDirectory"]) == norm(DEST), wb["libraryDirectory"]
    print("[3] status 上报 OK（库/配置/数据根/整理根如实）")

    # 4. 锁跟数据根走：不同 AIYA_BEETS_HOME 的锁互不影响
    from aiya_beets import lockfile

    HOLDER = (
        "import sys, time;"
        "sys.path.insert(0, r'" + TOOL_SRC + "');"
        "from aiya_beets import lockfile;"
        "lockfile.acquire('apply_import');"
        "import os; print('HELD', os.getpid(), flush=True);"
        "time.sleep(20)"
    )
    OTHER_HOME = os.path.join(WORK, "beets-other")
    os.makedirs(OTHER_HOME, exist_ok=True)
    proc = subprocess.Popen(
        [PYTHON, "-c", HOLDER],
        stdout=subprocess.PIPE, text=True, encoding="utf-8", env=child_env(HOME_WB),
    )
    saved_home = os.environ.get("AIYA_BEETS_HOME")
    try:
        parts = proc.stdout.readline().strip().split()
        assert parts and parts[0] == "HELD", f"持有者没起来：{parts}"
        holder_pid = int(parts[1])
        os.environ["AIYA_BEETS_HOME"] = HOME_WB
        state, holder = lockfile.probe()
        assert state == "held" and holder and f"pid={holder_pid}" in holder, (state, holder)
        # 关键断言：换一个数据根，同一时刻必须是 free（锁不跨根）
        os.environ["AIYA_BEETS_HOME"] = OTHER_HOME
        state_other, holder_other = lockfile.probe()
        assert state_other == "free", f"这把锁影响了另一个数据根：{state_other} {holder_other}"
    finally:
        if saved_home is None:
            os.environ.pop("AIYA_BEETS_HOME", None)
        else:
            os.environ["AIYA_BEETS_HOME"] = saved_home
        if proc.poll() is None:
            if os.name == "nt":
                subprocess.run(["taskkill", "/F", "/T", "/PID", str(proc.pid)],
                               capture_output=True)
            else:
                proc.kill()
            proc.wait()
    print("[4] 锁按数据根隔离 OK")

    # 5. BEETSDIR 冲突：启动即一条 E_CONFIG，退出码 2
    code, payload, raw = run_status(HOME_WB, BEETSDIR=OTHER_HOME)
    assert code == 2, f"冲突时必须非零退出并给出信封：code={code} raw={raw[:200]}"
    assert payload and payload.get("ok") is False, raw[:300]
    assert payload["error"]["code"] == "E_CONFIG", payload
    assert "BEETSDIR" in payload["error"]["beets_message"], payload
    print("[5] BEETSDIR 冲突 fail-fast OK")

    # 6. workbench 的 directory 外科式同步
    #
    # 守的是 cfg 模块头的「directory 是例外」约束：`directory` 行一旦被省略，
    # beets 的 move/copy 就落到内置默认 ~/Music，与部署下发的落点脱节——
    # 这一行必须跟着工具事实走，且永远补得回来。
    #
    # 同时守住"用户的家不能被覆盖"：其余行必须**逐字节**保留。
    USER_WB = (
        "# 我自己的注释，不许动\n"
        "library: '/somewhere/library.db'\n"
        "plugins: replaygain lyrics myplugin\n"
        "path_formats:\n"
        "    default: '$artist/$title'\n"
    )
    wb_home = Path(WORK) / "wb-sync"
    wb_home.mkdir(parents=True, exist_ok=True)
    wb_cfg = wb_home / "config.yaml"
    wb_cfg.write_text(USER_WB, encoding="utf-8", newline="\n")

    saved = {k: os.environ.get(k) for k in ("AIYA_BEETS_HOME", "AIYA_BEETS_DEST")}
    try:
        os.environ["AIYA_BEETS_HOME"] = str(wb_home)
        os.environ["AIYA_BEETS_DEST"] = "D:/Music/整理"
        cfg.ensure_config(wb_home)
        after = wb_cfg.read_text(encoding="utf-8")

        assert "directory: 'D:/Music/整理'" in after, after
        # 外科式：去掉新插的那一行，剩余必须与用户原文逐字节相同
        rest = "".join(
            ln for ln in after.splitlines(keepends=True)
            if not ln.startswith("directory:")
        )
        assert rest == USER_WB, "除 directory 外必须逐字节保留：\n%r\n%r" % (USER_WB, rest)

        # 换落点 → 只改那一行，其他照旧
        os.environ["AIYA_BEETS_DEST"] = "D:/Music/新整理"
        cfg.ensure_config(wb_home)
        moved = wb_cfg.read_text(encoding="utf-8")
        assert "directory: 'D:/Music/新整理'" in moved, moved
        assert "D:/Music/整理" not in moved, "旧落点必须被替换，不能两行并存"
        rest2 = "".join(
            ln for ln in moved.splitlines(keepends=True)
            if not ln.startswith("directory:")
        )
        assert rest2 == USER_WB, "换落点不该动别的行"
        print("[6] workbench directory 外科式同步 OK")

        # [7] settings.json 的插件清单驱动 config 的 plugins 行（+ REQUIRED_PLUGINS
        # 并集：musicbrainz 是刮削燃料，恒并入启用行——见 plugins.py）
        #
        # 装了不启用等于白装：记了 lyrics、安装器装了 bs4，而 config 里
        # 没有 lyrics，插件永远不会加载。所以这一行必须跟着 settings 走。
        # 同时它也必须和 directory 一样是**外科式**同步：用户自己写的注释、
        # path_formats、myplugin 之外的行一个字都不能动。
        before10 = wb_cfg.read_text(encoding="utf-8")
        (wb_home / "settings.json").write_text(
            json.dumps({"plugins": ["lyrics", "fetchart"]}), encoding="utf-8", newline="\n"
        )
        cfg.ensure_config(wb_home)
        after10 = wb_cfg.read_text(encoding="utf-8")
        plugins_line = next(ln for ln in after10.splitlines() if ln.startswith("plugins:"))
        # 整行精确断言（不是前缀子串）：并集漏掉或多并、顺序错乱都要在这里红
        assert plugins_line.strip() == "plugins: lyrics fetchart musicbrainz", plugins_line
        assert "myplugin" not in after10, "用户手改的旧清单必须被工具事实替换，不能两行并存"
        rest_after = "".join(
            ln for ln in after10.splitlines(keepends=True) if not ln.startswith("plugins:")
        )
        rest_before = "".join(
            ln for ln in before10.splitlines(keepends=True) if not ln.startswith("plugins:")
        )
        assert rest_after == rest_before, "同步 plugins 不该动别的行"

        # 并集不重复：chosen 已含 musicbrainz 时渲染行里仍只有一个
        (wb_home / "settings.json").write_text(
            json.dumps({"plugins": ["lyrics", "fetchart", "musicbrainz"]}),
            encoding="utf-8",
            newline="\n",
        )
        cfg.ensure_config(wb_home)
        plugins_line = next(
            ln
            for ln in wb_cfg.read_text(encoding="utf-8").splitlines()
            if ln.startswith("plugins:")
        )
        assert plugins_line.strip() == "plugins: lyrics fetchart musicbrainz", plugins_line

        # 反方向一：没有这个键 = 没记过 → 不许回滚他手改的那行
        (wb_home / "settings.json").write_text("{}", encoding="utf-8", newline="\n")
        cfg.ensure_config(wb_home)
        assert "plugins: lyrics fetchart musicbrainz" in wb_cfg.read_text(encoding="utf-8"), (
            "settings 里少了 plugins 键时不该动 config"
        )

        # 反方向二：空数组同样算"没记过"（不能被读成"清空所有插件"）
        (wb_home / "settings.json").write_text(
            json.dumps({"plugins": []}), encoding="utf-8", newline="\n"
        )
        cfg.ensure_config(wb_home)
        assert "plugins: lyrics fetchart musicbrainz" in wb_cfg.read_text(encoding="utf-8"), (
            "空数组 = 没记过，不该清空"
        )

        # 空清单的渲染形状：写 `[]` 而不是留空（留空是 YAML 的 None）
        assert (
            cfg._sync_plugins("library: x\nplugins: a b\n", []) == "library: x\nplugins: []\n"
        ), "空清单必须渲染成 plugins: []"
        print("[7] workbench plugins 外科式同步 OK（三向：选中 / 缺键 / 空数组）")

        # 8. 缺外部工具 → 不写进 plugins
        #
        # 守的是一个比"少个功能"严重得多的事实：`plugins: replaygain` 而 PATH 上
        # 没有 ffmpeg 时，beets 的**任何**子命令都起不来（实测
        # `UserError: replaygain initialization failed: could not find ffmpeg`）。
        # 所以"写了但缺 exe"必须在渲染侧就被剔掉，否则一次手滑配置就锁死整个组件。
        empty_bin = Path(WORK) / "no-bin"
        empty_bin.mkdir(exist_ok=True)
        prev_bin = os.environ.get("AIYA_BEETS_BIN_DIR")
        os.environ["AIYA_BEETS_BIN_DIR"] = str(empty_bin)
        try:
            # 勾了 replaygain 但没 ffmpeg → 只留不需要 exe 的
            (wb_home / "settings.json").write_text(
                json.dumps({"plugins": ["replaygain", "lyrics"]}),
                encoding="utf-8", newline="\n",
            )
            cfg.ensure_config(wb_home)
            got = wb_cfg.read_text(encoding="utf-8")
            assert "plugins: lyrics" in got, got
            assert "replaygain" not in got, got
            print("[8] 缺外部工具即剔除 OK（只留可用的）")
        finally:
            if prev_bin is None:
                os.environ.pop("AIYA_BEETS_BIN_DIR", None)
            else:
                os.environ["AIYA_BEETS_BIN_DIR"] = prev_bin

        # [9] xtractor 段：启用且提取器在位时强制参数齐全
        #
        # 守三件事：write 必须钉 no（插件默认 yes 会把 bpm 写回音频文件——
        # 那是用户最不想发生的事）；essentia_extractor 必须是绝对路径（默认值
        # 是占位符，spawn 一个不存在的程序只会每首一次 Value error）；提取档位
        # 必须嵌套且 compute=1、svm_models 逐件实存（关掉 = danceability/mood
        # 永远空字段；模型没下齐时提取器静默跳过 = 同样的"字段全空"）。
        # 旧世界（AB win-i686 没编 Gaia2、必须钉 compute: 0）见 git 历史。
        (wb_home / "settings.json").write_text(
            json.dumps({"plugins": ["lyrics", "xtractor"]}), encoding="utf-8", newline="\n"
        )
        cfg.ensure_config(wb_home)
        full = wb_cfg.read_text(encoding="utf-8")
        assert "plugins: lyrics xtractor musicbrainz" in full, full
        xtr = full.split("xtractor:", 1)[1]
        assert "    write: no" in xtr, f"安全闸缺失：\n{full}"
        assert "    essentia_extractor:" in xtr, full
        assert norm(ESSENTIA_STUB) in norm(xtr), f"提取器必须是绝对路径：\n{full}"
        assert "extractor_profile:" in full, full
        assert "        highlevel:\n            compute: 1" in full, (
            f"档位必须是嵌套的 highlevel.compute: 1（扁点号键 confuse 查不到）：\n{full}"
        )
        assert full.count(".history") == len(cfg.XTRACTOR_MODEL_FILES), (
            f"svm_models 必须逐件列出 {len(cfg.XTRACTOR_MODEL_FILES)} 个模型：\n{full}"
        )

        # 外科式恢复：用户把 write 改成 yes → 下次启动自动钉回 no，其余行不动
        before_fix = wb_cfg.read_text(encoding="utf-8")
        tampered = before_fix.replace("    write: no", "    write: yes", 1)
        wb_cfg.write_text(tampered, encoding="utf-8", newline="\n")
        cfg.ensure_config(wb_home)
        fixed = wb_cfg.read_text(encoding="utf-8")
        assert "    write: no" in fixed.split("xtractor:", 1)[1], fixed
        # 除 xtractor 段外逐字节保留
        strip_xt = lambda s: cfg._XTRACTOR_SECTION.sub("", s)
        assert strip_xt(fixed) == strip_xt(before_fix), "恢复段不该动别的行"

        # 无尾随换行的手改文件（编辑器删了 EOF 换行）同样必须整段恢复：
        # 段正则若吃不到最后一行，sub 会在新段尾部留下旧 `write: yes`
        # 形成重复键（YAML 取后者 = 安全闸失效），恢复后段内 write 恰一个
        tampered_eof = before_fix.replace("    write: no", "    write: yes", 1).rstrip("\n")
        wb_cfg.write_text(tampered_eof, encoding="utf-8", newline="")
        cfg.ensure_config(wb_home)
        fixed_eof = wb_cfg.read_text(encoding="utf-8")
        xt_eof = cfg.xtractor_section_text(fixed_eof)
        assert xt_eof is not None, "无尾换行文件恢复后段必须仍在"
        assert xt_eof.count("    write:") == 1 and "    write: no" in xt_eof, (
            f"write 必须恰出现一次且为 no（重复键 = 闸失效）：\n{fixed_eof}"
        )

        # xtractor 不在清单 → 段一个字都不动（残留段对 beets 无害，手删是用户的自由）
        (wb_home / "settings.json").write_text(
            json.dumps({"plugins": ["lyrics"]}), encoding="utf-8", newline="\n"
        )
        before_off = cfg.xtractor_section_text(fixed)
        cfg.ensure_config(wb_home)
        after_off = cfg.xtractor_section_text(wb_cfg.read_text(encoding="utf-8"))
        assert after_off == before_off, "xtractor 退出清单不该动它的段"
        print("[9] xtractor 段契约 OK（安全闸/绝对路径/档位齐全，外科式恢复与退出）")

        # 10. xtractor 缺 Essentia → 名字与强制参数段一并不写
        #
        # xtractor 要 Essentia 提取器；没有它写进 plugins 就是"假开"——
        # 每次 import 都吐一段 `PluginImportError: Could not import plugin xtractor`
        # 然后照常跑（退出码 0，实测）。按环境过滤掉才是诚实的做法。
        # （已存在的 config 若没有 settings 记录，plugins 行照旧不动——那是
        # [7] 反方向验证过的纪律；跑 xtractor 命令前的落盘自检兜底。）
        starved_home = Path(WORK) / "starved"
        starved_home.mkdir(exist_ok=True)
        prev_bin10 = os.environ.get("AIYA_BEETS_BIN_DIR")
        os.environ["AIYA_BEETS_BIN_DIR"] = str(empty_bin)
        try:
            starved = cfg.render_config(starved_home, DEST, ["xtractor"])
            assert "xtractor" not in starved, starved
            assert "essentia_extractor" not in starved, starved
            # settings 记过清单的存量环境：同步时同样剔除
            os.environ["AIYA_BEETS_HOME"] = str(starved_home)
            (starved_home / "settings.json").write_text(
                json.dumps({"plugins": ["lyrics", "xtractor"]}), encoding="utf-8", newline="\n"
            )
            cfg.ensure_config(starved_home)
            after10b = (starved_home / "config.yaml").read_text(encoding="utf-8")
            plugins_line = next(
                ln for ln in after10b.splitlines() if ln.startswith("plugins:")
            )
            assert "xtractor" not in plugins_line, after10b
            print("[10] xtractor 缺提取器即剔除 OK（fresh 与存量都剔）")
        finally:
            if prev_bin10 is None:
                os.environ.pop("AIYA_BEETS_BIN_DIR", None)
            else:
                os.environ["AIYA_BEETS_BIN_DIR"] = prev_bin10
    finally:
        for k, v in saved.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
finally:
    shutil.rmtree(WORK, ignore_errors=True)

print("ALL PASS")
