import { asApiError, errorMessage, isBusy } from '../lib/errors';
import { t } from '../lib/i18n.svelte';
import { events, ipc } from '../lib/ipc';
import type { FileDeleteDone, FileTransferDone, FileTransferState } from '../lib/ipc/generated';
import type { PlaylistSummary } from '../lib/ipc/generated/PlaylistSummary';
import { library } from './library.svelte';
import { list } from './list.svelte';
import { notify } from './notify.svelte';
import { selection } from './selection.svelte';

/**
 * 全局文件搬运任务（移动/拷贝，docs/84）。
 *
 * 单任务真源在**后端**（`file_job` 槽，重复 start 回 `busy`），本 store 只做
 * 两件事：缓存进度快照与终态 receipt 供弹窗渲染；把「选目录 → 受理 → 终态
 * → 移动后触发扫描」这条编排串起来。
 *
 * 为什么单独一个 store 而不进 `scan`：搬运与扫描是两条互不依赖的长任务，
 * 终态后的动作也不同（移动 → 触发扫描；拷贝 → 只报汇总），合在一起只会让
 * `scan` 的编排语义变糊。
 *
 * 入口有四个（歌单右键拷贝/移动、歌单页导出歌单、未来曲库多选），全部收敛
 * 到 `startForPlaylist`：目录选择（`pickFolder`，null = 用户取消）→ 受理。
 * 任务进行中再点任何入口 = 已有任务占用，吐司提示并把已有弹窗续显出来。
 */
class FileTaskStore {
  /** 进行中任务的进度快照（running = 弹窗显示进度与取消键） */
  running = $state<FileTransferState | null>(null);

  /** 终态 receipt（成功/取消/失败明细）。用户点「关闭」才清，不是自动消失——
   * 失败明细要留在屏幕上让人看清哪几首没搬成。 */
  receipt = $state<FileTransferDone | null>(null);

  /** 回收站删除的汇总（docs/85）。与搬运 receipt 分开：形状不同、
   * 无任务弹窗生命周期（同步命令立即返回），只在有失败明细时弹窗。 */
  deleteReceipt = $state<FileDeleteDone | null>(null);

  /** 受理中（pickFolder 对话框 + start 往返）：入口按钮防抖 */
  starting = $state(false);

  /** 订阅进度与终态事件（boot 时挂，返回卸载函数） */
  watch(): () => void {
    const offProgress = events.filesProgress((p) => {
      if (this.running?.jobId !== p.jobId) return;
      this.running = {
        jobId: p.jobId,
        done: p.done,
        total: p.total,
        currentFile: p.currentFile,
      };
    });
    const offDone = events.filesDone((r) => {
      if (this.running?.jobId !== r.jobId) return;
      this.running = null;
      this.receipt = r;
      // 移动完成直接触发曲库扫描（docs/84 §1-3 用户拍板）：relocate 对账
      // 在扫描里做，歌单引用靠它存活。拷贝不动曲库，不需要扫。
      if (r.mode === 'move' && !r.cancelled) {
        void library.startScan().catch((e) => {
          // 扫描失败不盖掉搬运汇总——错误条与弹窗分通道
          notify.showError(t('library.fileTask.rescanFailed', { message: errorMessage(e) }));
        });
      }
    });
    return () => {
      offProgress();
      offDone();
    };
  }

  /**
   * 对整个歌单发起搬运。`mode = 'move'` 且 `wrapFolder` 不给时是"整理"语义
   * （平铺进所选目录）；歌单页「导出歌单」传 `wrapFolder: true`（目标套一级
   * 清洗后的歌单名文件夹）。已有任务进行中 = 占用：吐司提示，弹窗仍挂着
   * （running/receipt 不动），用户自己回到那个弹窗。
   */
  async startForPlaylist(
    playlist: PlaylistSummary,
    mode: 'copy' | 'move',
    options?: { wrapFolder?: boolean; includeLyrics?: boolean; namePolicy?: 'skip' | 'rename' },
  ): Promise<void> {
    await this.accept(
      { kind: 'playlist', id: playlist.id },
      mode,
      options?.includeLyrics ?? true,
      options?.namePolicy ?? 'rename',
      options?.wrapFolder ? playlist.name : undefined,
      playlist,
    );
  }

  /**
   * 曲目选择集搬运（docs/85 曲目级「移动到…」）。scope=tracks 的后端通道
   * docs/84 就已预留，这里只是接上：与歌单入口共用受理段与任务弹窗。
   * 平铺进所选目录（无歌单名文件夹），策略/歌词取默认。
   */
  async startForTracks(ids: string[], mode: 'copy' | 'move'): Promise<void> {
    if (ids.length === 0) return;
    await this.accept({ kind: 'tracks', ids }, mode, true, 'rename', undefined, null);
  }

  /**
   * 共享受理段（docs/84 §1-5 编排）：pickFolder（null = 用户取消）→
   * 受理 → 弹窗进入 running 态。`scopeSource` 仅用于空歌单提示。
   */
  private async accept(
    scope: { kind: 'playlist'; id: string } | { kind: 'tracks'; ids: string[] },
    mode: 'copy' | 'move',
    includeLyrics: boolean,
    namePolicy: 'skip' | 'rename',
    folder: string | undefined,
    scopeSource: PlaylistSummary | null,
  ): Promise<void> {
    if (this.running || this.starting) {
      notify.showToast(t('library.fileTask.busyToast'));
      return;
    }
    if (scopeSource && scopeSource.trackCount === 0) {
      notify.showToast(t('library.fileTask.emptyPlaylistToast'));
      return;
    }
    this.starting = true;
    try {
      // 系统目录选择框；null = 用户取消，什么也不做
      const dir = await ipc.library.pickFolder();
      if (!dir) return;
      const started = await ipc.files.transferStart(scope, dir, {
        mode,
        includeLyrics,
        namePolicy,
        folder,
      });
      this.receipt = null;
      this.running = {
        jobId: started.jobId,
        done: 0,
        total: started.planned,
        currentFile: null,
      };
    } catch (e) {
      if (isBusy(e)) {
        // 理论上到不了（本 store 已有 running 前置闸），但两个窗口 /
        // 双击竞态下后端闸是最后的防线：话说明白，不当故障报
        notify.showToast(t('library.fileTask.busyToast'));
        return;
      }
      notify.showError(errorMessage(asApiError(e)));
    } finally {
      this.starting = false;
    }
  }

  /**
   * 回收站删除选择集（docs/85）。同步命令（无进度事件），成功集已由后端
   * 随删移出曲库——这里接住 receipt 后做与「从曲库移除」同款的界面收尾
   * （清选择 + 刷统计/歌单/列表），让被删的行立刻消失。
   */
  async deleteTracks(ids: string[]): Promise<void> {
    if (ids.length === 0) return;
    try {
      const receipt = await ipc.files.deleteTracks(ids);
      selection.clear();
      await library.loadStats();
      await library.loadPlaylists();
      await list.reload({ restore: true });
      if (receipt.failures.length === 0) {
        notify.showToast(t('library.fileTask.deletedToast', { n: receipt.deleted }));
        return;
      }
      // 有失败明细（如正在播放被锁）：弹窗展示，成功与失败同屏如实
      this.deleteReceipt = receipt;
    } catch (e) {
      notify.showError(errorMessage(asApiError(e)));
    }
  }

  /** 关闭删除汇总弹窗 */
  dismissDeleteReceipt(): void {
    this.deleteReceipt = null;
  }

  /** 取消进行中的任务。已搬完的不回滚，终态由 files:done 如实汇总 */
  async cancel(): Promise<void> {
    const job = this.running;
    if (!job) return;
    try {
      await ipc.files.transferCancel(job.jobId);
    } catch (e) {
      // 取消请求失败（几乎只在宿主异常时发生）：错误条说明，弹窗保持
      notify.showError(t('library.fileTask.cancelFailed', { message: errorMessage(e) }));
    }
  }

  /** 关闭终态弹窗（回到空闲态） */
  dismissReceipt(): void {
    this.receipt = null;
  }
}

export const fileTask = new FileTaskStore();
