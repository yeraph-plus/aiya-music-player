# -*- coding: utf-8 -*-
# 镜像 lyrics_online.rs 的纯函数与测试断言，离线仿真验证（无 Rust 工具链）。
import sys

def strip_trailing_bracket_groups(s):
    opens = ('(', '（')
    closes = (')', '）')
    cur = s.rstrip()
    for _ in range(2):
        if not cur:
            break
        last = cur[-1]
        if last not in closes:
            break
        open_pos = None
        for i, c in enumerate(cur):
            if c in opens:
                open_pos = i
        if open_pos is None:
            break
        cur = cur[:open_pos].rstrip()
    return cur

def norm_key(s):
    return ''.join(c.lower() for c in strip_trailing_bracket_groups(s.strip()) if not c.isspace())

def form_encode(s):
    import urllib.parse
    return urllib.parse.quote(s, safe='')

fails = []
def check(desc, a, b):
    if a != b:
        fails.append(f"{desc}: left={a!r} right={b!r}")

# norm_strips_version_suffix
check('t1', norm_key('晴天 (Live)'), norm_key('晴天'))
check('t2', norm_key('晴天（伴奏）'), norm_key('晴天'))
check('t3', norm_key('歌 (Live) (Remix)'), norm_key('歌'))
check('t4-strip-cap', strip_trailing_bracket_groups('歌 (Live) (Remix) (Extra)'), '歌 (Live)')
check('t5-noopen', norm_key('晴天)'), '晴天)')
check('t6', norm_key('Jay Chou'), 'jaychou')

# pick_prefers_exact_name_and_artist
class C:
    def __init__(self, name, artist, dur):
        self.name, self.artist, self.duration_ms = name, artist, dur

def pick(cands, title, artist, dur_ms):
    want = norm_key(title); want_artist = norm_key(artist)
    best = None  # (score, idx)
    for idx, c in enumerate(cands):
        name = norm_key(c.name)
        if not want or not name:
            continue
        name_eq = name == want
        name_contains = (not name_eq) and (
            (want in name and len(want) >= 2) or (name in want and len(name) >= 2))
        if not name_eq and not name_contains:
            continue
        if c.duration_ms is not None and dur_ms is not None:
            if abs(dur_ms - c.duration_ms) > 3000:
                continue
        a = norm_key(c.artist)
        artist_eq = bool(want_artist) and a == want_artist
        artist_contains = (not artist_eq) and bool(want_artist) and (
            (want_artist in a and len(want_artist) >= 2) or (a in want_artist and len(a) >= 2))
        score = 4 if name_eq else 1
        if artist_eq: score += 2
        elif artist_contains: score += 1
        if best is None or score > best[0]:
            best = (score, idx)
    return None if best is None else cands[best[1]]

cs = [C('晴天 (原唱 周杰伦)', 'RyaVocal', 270738), C('晴天', '周杰伦', 270200), C('晴天', '舟子', 252760)]
b = pick(cs, '晴天', '周杰伦', 269940)
check('pick1-name', norm_key(b.name), '晴天'); check('pick1-artist', b.artist, '周杰伦')

cs = [C('晴天', '周杰伦', 112373)]
check('pick2', pick(cs, '晴天', '周杰伦', 269940) is not None, False)

cs = [C('晴天', '周杰伦', None)]
check('pick3a', pick(cs, '晴天', '周杰伦', 269940) is not None, True)
cs = [C('晴天', '周杰伦', 269940)]
check('pick3b', pick(cs, '晴天', '周杰伦', None) is not None, True)

cs = [C('晴天 (Album Version)', '周杰伦', 270000)]
check('pick4a', pick(cs, '晴天', '周杰伦', 269940) is not None, True)
cs = [C('爱呀', '某人', None)]
check('pick4b', pick(cs, '爱', '某人', None) is not None, False)

cs = [C('晴天版', '周杰伦', None), C('晴天', '舟子', None)]
b = pick(cs, '晴天', '周杰伦', None)
check('pick5', b.artist, '舟子')

# form_encode
e = form_encode('周杰伦 晴天')
check('enc1', ' ' in e, False); check('enc2', e.startswith('%'), True)
check('enc3', form_encode('100%'), '100%25')

if fails:
    print('FAIL:'); [print(' -', f) for f in fails]; sys.exit(1)
print('ALL PASS (13 checks)')
