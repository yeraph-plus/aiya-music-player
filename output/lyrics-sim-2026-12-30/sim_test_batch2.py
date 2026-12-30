# -*- coding: utf-8 -*-
"""docs/83 批次新增纯函数的 Python 镜像仿真（CI 前离线验证）。

镜像 src-tauri/src/lyrics_online.rs 的 merge_translation / lrc_time_ms /
line_brackets 逻辑，逐条对应 Rust 单测断言。
"""

def lrc_time_ms(ts):
    """镜像 lrc_time_ms：mm:ss[.frac]，frac 1 位=×100、2 位=×10、3 位截断。"""
    if ':' not in ts:
        return None
    mm, rest = ts.split(':', 1)
    if '.' in rest:
        ss, frac = rest.split('.', 1)
    else:
        ss, frac = rest, ''
    try:
        mm = int(mm.strip())
        ss = int(ss.strip())
    except ValueError:
        return None
    if mm < 0 or ss < 0 or ss >= 60:
        return None
    if len(frac) == 0:
        frac_ms = 0
    elif len(frac) == 1:
        frac_ms = int(frac) * 100
    elif len(frac) == 2:
        frac_ms = int(frac) * 10
    else:
        frac_ms = int(frac[:3])
    return mm * 60000 + ss * 1000 + frac_ms


def line_brackets(line):
    """镜像 line_brackets：行首连续 [ts] 组，返回 (原文方括号串, ms)。"""
    out = []
    rest = line
    while True:
        end = rest.find(']')
        if end == -1 or not rest.startswith('['):
            break
        inner = rest[1:end]
        if not inner or not inner[0].isdigit():
            break
        ms = lrc_time_ms(inner)
        if ms is None:
            break
        out.append((rest[: end + 1], ms))
        rest = rest[end + 1:]
    return out


def split_timestamp_line(line):
    """镜像 split_timestamp_line：返回 (首戳毫秒, 正文) 或 None。"""
    brackets = line_brackets(line)
    if not brackets:
        return None
    consumed = sum(len(b) for b, _ in brackets)
    return brackets[0][1], line[consumed:]


def merge_translation(lrc, tlyric):
    """镜像 merge_translation：同戳译文行紧跟原文行；多戳逐个配对。"""
    if not tlyric.strip():
        return lrc
    trans = []
    for line in tlyric.splitlines():
        sp = split_timestamp_line(line)
        if sp is not None:
            ms, text = sp
            if text.strip() and all(m != ms for m, _ in trans):
                trans.append((ms, text))
    if not trans:
        return lrc
    out = []
    for line in lrc.splitlines():
        out.append(line)
        for bracket, ms in line_brackets(line):
            for m, text in trans:
                if m == ms:
                    out.append(bracket + text)
                    break
    return '\n'.join(out) + '\n'


failures = []

def check(name, got, want):
    if got != want:
        failures.append(f'{name}\n  got : {got!r}\n  want: {want!r}')
    else:
        print(f'  ok  {name}')


print('== lrc_time_ms ==')
check('00:10', lrc_time_ms('00:10'), 10_000)
check('01:02.5', lrc_time_ms('01:02.5'), 62_500)
check('01:02.50', lrc_time_ms('01:02.50'), 62_500)
check('01:02.503', lrc_time_ms('01:02.503'), 62_503)
check('01:02.5039', lrc_time_ms('01:02.5039'), 62_503)
check('61:00', lrc_time_ms('61:00'), 3_660_000)  # mm>59 合法（长曲）
check('00:61', lrc_time_ms('00:61'), None)  # 秒 ≥60 才非法
check('ti:晴天', lrc_time_ms('ti:晴天'), None)
check('01:aa', lrc_time_ms('01:aa'), None)

print('== merge_translation ==')
LRC = '[ti:晴天]\n[00:10.00]晴天\n[00:20.50]故事的小黄花\n[00:40][01:00]尾声\n'
TLY = '[00:10.00]Sunny day\n[00:20.50]Little yellow flowers\n'
check(
    'basic merge',
    merge_translation(LRC, TLY),
    '[ti:晴天]\n[00:10.00]晴天\n[00:10.00]Sunny day\n[00:20.50]故事的小黄花\n'
    '[00:20.50]Little yellow flowers\n[00:40][01:00]尾声\n',
)
check(
    'multi-timestamp',
    merge_translation('[00:10.00][00:40.00]副歌\n', '[00:10.00]Chorus\n[00:40.00]Chorus2\n'),
    '[00:10.00][00:40.00]副歌\n[00:10.00]Chorus\n[00:40.00]Chorus2\n',
)
check('empty tlyric noop', merge_translation(LRC, ''), LRC)
check('blank tlyric noop', merge_translation(LRC, '  \n\t\n'), LRC)
check('plain tlyric noop', merge_translation(LRC, 'Sunny day\n'), LRC)
check('timestamp mismatch unpaired', merge_translation('[00:10.00]晴天\n', '[00:10.01]Sunny day\n'), '[00:10.00]晴天\n')

print('== split_timestamp_line（行带 [length:] 类标签场景）==')
# [length:03:45] 首段非数字，应整体不配对
check('metadata tag line', split_timestamp_line('[length:03:45]text'), None)

if failures:
    print(f'\nFAILED {len(failures)}:')
    for f in failures:
        print(f)
    raise SystemExit(1)
print(f'\nALL PASS')
