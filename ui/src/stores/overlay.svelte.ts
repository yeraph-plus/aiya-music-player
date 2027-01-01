import type { PlaylistSummary, TrackRow } from '../lib/ipc';

/**
 * 浮层状态：右键菜单 + 模态对话框。
 *
 * 为什么进 store 而不是留在 App：键盘处理（`lib/keyboard.ts`）需要判断
 * 「有没有模态开着」（开着时不该触发空格播放），而键盘处理不能再回头
 * 依赖 App 的局部变量 —— 那就是把待拆的 App 又粘回去。
 *
 * **这里只存"哪个浮层开着"，不存业务数据**：对话框要的 `ids` / `playlist`
 * 是动作的入参快照，跟着对话框一起生死，放这里最自然。
 */
export type Dialog =
  /**
   * 给了 = 编辑（手动歌单改名称、动态歌单改名称+规则）。
   * `seedIds` 是"新建并加入所选曲目"的入参快照。
   */
  | { kind: 'playlistEdit'; playlist?: PlaylistSummary; seedIds?: string[] }
  | { kind: 'deletePlaylist'; playlist: PlaylistSummary }
  | { kind: 'addToPlaylist'; ids: string[] }
  | { kind: 'removeTracks'; ids: string[] }
  | { kind: 'confirmDeleteFiles'; ids: string[]; names: string[] }
  /**
   * 搬运目标目录弹窗（真机反馈：不再直接弹系统选框）。路径在弹窗内
   * 粘贴/输入，「浏览」键才发起系统选框回填。payload 是受理段
   * （fileTask.acceptTarget）需要的全部入参快照。
   */
  | {
      kind: 'pickTransferTarget';
      mode: 'copy' | 'move';
      scope: { kind: 'playlist'; id: string } | { kind: 'tracks'; ids: string[] };
      /** 目标套一级子文件夹名（歌单整理/导出语义）；平铺 = 不给 */
      folder?: string;
      includeLyrics?: boolean;
      namePolicy?: 'skip' | 'rename';
      /** 空态提示用（空歌单/空选择在入口就拦，进弹窗的必非空） */
      trackCount: number;
    }
  /** 列表工具条的筛选器模态框；草稿状态在 OverlayHost 本地 */
  | { kind: 'trackFilter' }
  /**
   * 阻断级报错弹窗（报错三档的最高档）。
   *
   * 三档通道：后端/数据错误 → 界面错误条；不阻断运行的播放
   * 报错 → 播放条吐司；**必须用户介入才能继续**的（设备丢失、未知故障）→
   * 这里。`action` 给了就多渲染一个动作键（如「跳到下一首」）。
   */
  | {
      kind: 'alert';
      title: string;
      message: string;
      action?: { label: string; run: () => void };
    }
  | null;

export interface TrackMenu {
  x: number;
  y: number;
  index: number;
  track: TrackRow | null;
  /**
   * 多选语义：右键的行在当前选择集里且选择集 >1 行时为真
   * 菜单隐藏「播放/下一首播放/在文件夹中显示/查看艺人/查看专辑」这类
   * 单行专属项，批量项对整个选择集生效。
   */
  multi: boolean;
}

export interface PlaylistMenu {
  x: number;
  y: number;
  playlist: PlaylistSummary;
}

class OverlayStore {
  trackMenu = $state<TrackMenu | null>(null);
  playlistMenu = $state<PlaylistMenu | null>(null);
  dialog = $state<Dialog>(null);

  /**
   * 有任何模态/菜单开着吗。
   *
   * 不含设置页：设置已经是**一级页面**而不是浮层，进设置页不该吞掉全局
   * 快捷键（只有"正在录制快捷键"时才让路，那个标志在 `stores/capture`）。
   */
  get hasModal(): boolean {
    return this.dialog !== null || this.trackMenu !== null || this.playlistMenu !== null;
  }

  /**
   * 两个菜单**互斥**：右键曲目行之后再去右键侧栏歌单，不该两个都挂在屏幕上
   */
  openTrackMenu(
    x: number,
    y: number,
    index: number,
    track: TrackRow | null,
    multi = false,
  ): void {
    this.playlistMenu = null;
    this.trackMenu = { x, y, index, track, multi };
  }

  openPlaylistMenu(x: number, y: number, playlist: PlaylistSummary): void {
    this.trackMenu = null;
    this.playlistMenu = { x, y, playlist };
  }

  closeMenus(): void {
    this.trackMenu = null;
    this.playlistMenu = null;
  }

  closeDialog(): void {
    this.dialog = null;
  }

  /** 阻断级报错弹窗（三档通道的最高档，见 Dialog 联合类型里的说明） */
  showAlert(a: { title: string; message: string; action?: { label: string; run: () => void } }): void {
    this.dialog = { kind: 'alert', ...a };
  }
}

export const overlay = new OverlayStore();
