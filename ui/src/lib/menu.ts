import { t } from './i18n.svelte';
import type { PlaylistSummary } from './ipc/generated/PlaylistSummary';
import type { TrackRow } from './ipc/generated/TrackRow';
import type { View } from './view.js';

/**
 * 右键菜单的内容定义。
 *
 * 抽出来的理由不是为了少写几行模板：菜单项里"哪一项该禁用"是业务规则
 * （没有艺人就不能按艺人筛选、播放列表第一项不能上移），
 * 放在模板里只能靠嵌套三元表达式表达，既难读也没法测。
 */

export interface MenuItem {
  label: string;
  action: () => void;
  disabled?: boolean;
  danger?: boolean;
  /** 选中标记（预设菜单的当前项）：组件画勾，读屏不把"✓"念进 label */
  selected?: boolean;
  /** 分组分隔线：非交互项，label/action 不参与渲染（组件画 Divider） */
  separator?: boolean;
}

export interface TrackMenuActions {
  play(): void;
  insertNext(): void;
  enqueue(): void;
  addToPlaylist(): void;
  filterByArtist(): void;
  filterByAlbum(): void;
  reveal(): void;
  /** 播放列表视图下是"从列表移除"，曲库视图下是"从曲库移除" */
  remove(): void;
  /** 把选择集的源文件拷贝到所选目录（docs/84 tracks 通道，copy 模式） */
  copyFilesTo(): void;
  /** 把选择集的源文件移动到所选目录（docs/85，走搬运任务弹窗） */
  moveFilesTo(): void;
  /** 把选择集的源文件移入回收站（docs/85，先过确认弹窗） */
  deleteFiles(): void;
}

/**
 * `multi` = 对整个选择集生效：右键的行在选择集里且不止一行。
 * 单行专属项（播放 / 下一首播放 / 查看艺人 / 查看专辑 / 在文件夹中显示）
 * 整体隐藏；批量项（加入队列 / 加入歌单 / 移除）与工具条同语义，保留。
 *
 * `self`：右键发生在哪个详情页上。专辑页的「查看专辑」指向的
 * 就是当前页（nav 视为刷新、白丢滚动位置），禁掉——列表列链接同一条规则。
 */
export function trackMenuItems(
  track: TrackRow | null,
  view: View,
  actions: TrackMenuActions,
  multi = false,
  self: 'album' | 'artist' | null = null,
): MenuItem[] {
  const inPlaylist = view.kind === 'playlist';
  // 缺失行（availability='missing'）：播放类动作禁用（文件不在磁盘上，
  // 点了必装载失败），管理/浏览动作保留——移出曲库、删除文件、查看专辑
  // 得从这里做
  const missing = track?.availability === 'missing';
  const items: MenuItem[] = [];
  // 上半：播放器内操作（动索引/队列/歌单，不碰磁盘文件）。
  // 「移除」只删索引不删文件，归这半，danger 收尾。
  if (!multi) {
    items.push(
      { label: t('lib.menu.play'), action: actions.play, disabled: !track || missing },
      { label: t('lib.menu.playNext'), action: actions.insertNext, disabled: !track || missing },
    );
  }
  items.push(
    { label: t('lib.menu.enqueue'), action: actions.enqueue, disabled: !track || missing },
    { label: t('lib.menu.addToPlaylist'), action: actions.addToPlaylist, disabled: !track },
  );
  if (!multi) {
    // 直达艺人/专辑详情页（浏览语义，非筛选动作）
    items.push(
      { label: t('lib.menu.viewArtist'), action: actions.filterByArtist, disabled: !track?.artistId || self === 'artist' },
      { label: t('lib.menu.viewAlbum'), action: actions.filterByAlbum, disabled: !track?.albumId || self === 'album' },
    );
  }
  items.push({
    label: inPlaylist ? t('lib.menu.removeFromPlaylist') : t('lib.menu.removeFromLibrary'),
    action: actions.remove,
    disabled: !track,
    danger: true,
  });
  // 分组分隔线：上半播放器内操作，下半文件操作（真机反馈的分组惯例）
  items.push({ label: '', action: () => {}, separator: true });
  // 下半：文件操作（动磁盘文件）。顺序由轻到重：显示 → 拷贝 → 移动 →
  // 删除——拷贝不动原文件比移动轻，「删除文件」进回收站最重，danger
  // 醒目 + 位置惯例（最重的动作在最下面）。
  if (!multi) {
    items.push({ label: t('lib.menu.reveal'), action: actions.reveal, disabled: !track });
  }
  items.push(
    { label: t('lib.menu.copyFilesTo'), action: actions.copyFilesTo, disabled: !track },
    { label: t('lib.menu.moveFilesTo'), action: actions.moveFilesTo, disabled: !track },
    { label: t('lib.menu.deleteFiles'), action: actions.deleteFiles, disabled: !track, danger: true },
  );
  return items;
}

export interface PlaylistMenuActions {
  play(): void;
  rename(): void;
  moveUp(): void;
  moveDown(): void;
  /** 整理：拷贝文件到所选目录（平铺，docs/84） */
  copyFiles(): void;
  /** 整理：移动文件到所选目录（完成后触发曲库扫描对账） */
  moveFiles(): void;
  clear(): void;
  remove(): void;
}

export function playlistMenuItems(
  playlist: PlaylistSummary,
  position: { index: number; total: number },
  actions: PlaylistMenuActions,
): MenuItem[] {
  return [
    { label: t('lib.menu.play'), action: actions.play },
    { label: playlist.kind === 'smart' ? t('lib.menu.editRules') : t('lib.menu.rename'), action: actions.rename },
    { label: t('lib.menu.moveUp'), action: actions.moveUp, disabled: position.index <= 0 },
    {
      label: t('lib.menu.moveDown'),
      action: actions.moveDown,
      disabled: position.index < 0 || position.index >= position.total - 1,
    },
    // 整理动作（拷贝/移动文件）：空歌单没有可搬的文件，禁用
    { label: t('lib.menu.copyFilesTo'), action: actions.copyFiles, disabled: playlist.trackCount === 0 },
    { label: t('lib.menu.moveFilesTo'), action: actions.moveFiles, disabled: playlist.trackCount === 0 },
    // 一致（曲目是真实入库行，不再是规则的投影），清空后点「刷新规则」可重新追加
    { label: t('lib.menu.clear'), action: actions.clear, disabled: playlist.trackCount === 0 },
    { label: t('lib.menu.delete'), action: actions.remove, danger: true },
  ];
}
