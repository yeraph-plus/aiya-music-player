#!/usr/bin/env node
// 边界门禁：beets 解耦后，播放器核心链路与 beets 工具互不依赖。
//
// 为什么仍要机器检查：解耦靠人自觉维持不住。想加回一句
// `aiya-beets-client = …` 太自然，而一旦破口，"完全独立的子项"就退化成
// "物理分开、逻辑还黏着"。门禁的价值不在抓现行，在于让"想加"的那一刻
// 先卡一下。
//
// 三道检查：
//   1. 已删除的旧 crate / 旧目录不许回来；
//   2. 播放器核心链路（含宿主壳）的 Cargo.toml 不许出现 beets 工具依赖；
//   3. workspace 成员清单里不许出现 beets crate。

import { readFileSync, statSync, readdirSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(fileURLToPath(new URL('.', import.meta.url)), '..');

/* 第一道：被删除的旧路径必须彻底消失 —— 目录还在就说明有人照旧路径写代码了 */
const staleDirs = [
  'sidecar',
  'tools/beets-runtime',
  'crates/aiya-beets-client',
  'crates/aiya-beets-store',
  'crates/aiya-host-core',
  'protocol',
];

let violations = 0;
for (const rel of staleDirs) {
  try {
    statSync(join(ROOT, rel));
    violations++;
    console.error(`${rel}/ 仍然存在：beets 侧已解耦为独立子项 beets-tool/，播放器不再引用`);
  } catch {
    /* 不存在 = 正确 */
  }
}

/* 第二道：播放器 crate 的依赖清单不许出现 beets 工具 */
const PLAYER_CRATES = ['src-tauri', 'aiya-audio', 'aiya-audio-host', 'aiya-player', 'aiya-data', 'aiya-server', 'aiya-dto'];
const beetsDep = /aiya-beets-client|aiya_beets_client|aiya-beets-store|aiya_beets_store|aiya-host-core|aiya_host_core/;

for (const name of PLAYER_CRATES) {
  const manifest = join(ROOT, name === 'src-tauri' ? 'src-tauri' : 'crates/' + name, 'Cargo.toml');
  let text;
  try {
    text = readFileSync(manifest, 'utf8');
  } catch {
    continue; // crate 不存在就跳过
  }
  const lines = text.split('\n');
  for (const [i, line] of lines.entries()) {
    // 注释行不算依赖
    if (/^\s*#/.test(line)) continue;
    if (!beetsDep.test(line)) continue;
    violations++;
    console.error(
      `${relative(ROOT, manifest)}:${i + 1}  播放器 crate 不许依赖 beets 工具（beets 已解耦为独立子项）\n    ${line.trim()}`
    );
  }
}

/* 第三道：workspace 成员清单里不许出现 beets crate —— Cargo.toml 依赖行可以
 * 靠注释混过第二道，members 是结构层面的事实，beets 想回编译面必须过这里 */
const rootManifest = readFileSync(join(ROOT, 'Cargo.toml'), 'utf8');
const membersSection = rootManifest.match(/\[workspace\][\s\S]*?members\s*=\s*\[([\s\S]*?)\]/);
if (!membersSection) {
  violations++;
  console.error('Cargo.toml 里找不到 [workspace] members —— 门禁读不到成员清单');
} else {
  const beetsMember = /aiya-beets|aiya-host-core|beets-client|beets-store/i;
  for (const [i, line] of membersSection[1].split('\n').entries()) {
    if (/^\s*#/.test(line)) continue;
    if (!beetsMember.test(line)) continue;
    violations++;
    console.error(
      `Cargo.toml:${i + 1}  workspace members 不许收录 beets crate（beets 已解耦为独立子项）\n    ${line.trim()}`
    );
  }
}

if (violations) {
  console.error(`\n边界门禁未通过：${violations} 处越界`);
  process.exit(1);
}

console.log(
  `边界门禁通过：旧 beets 集成路径已全部移除；播放器 ${PLAYER_CRATES.length} 个 crate 不依赖 beets 工具`
);
