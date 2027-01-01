import { asApiError, errorMessage, isBusy } from '../lib/errors';
import { t } from '../lib/i18n.svelte';
import { events, ipc } from '../lib/ipc';
import type { FileDeleteDone, FileTransferDone, FileTransferState } from '../lib/ipc/generated';
import type { PlaylistSummary } from '../lib/ipc/generated/PlaylistSummary';
import { library } from './library.svelte';
import { list } from './list.svelte';
import { notify } from './notify.svelte';
import { overlay } from './overlay.svelte';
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
 * 入口有四个（歌单右键拷贝/移动、歌单页导出歌单、曲库多选），全部收敛到
 * `startForPlaylist` / `startForTracks`：入口闸（占用/空态吐司）→ 打开**应用内
 * 目标目录弹窗**（粘贴/输入路径，「浏览」键发起系统选框回填，真机反馈改版）
 * → `acceptTarget` 受理 → 终态。任务进行中再点任何入口 = 已有任务占用，
 * 吐司提示并把已有弹窗续显出来。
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
   * 清洗后的歌单名文件夹）。
   *
   * 真机反馈改版：入口不再直接弹系统选框，而是先开**应用内目标目录弹窗**
   * （粘贴/输入路径，「浏览」键才发起系统选框回填）。这里只做入口闸
   * （占用/空歌单吐司）+ 打开弹窗；受理在 `acceptTarget`。
   */
  startForPlaylist(
    playlist: PlaylistSummary,
    mode: 'copy' | 'move',
    options?: { wrapFolder?: boolean; includeLyrics?: boolean; namePolicy?: 'skip' | 'rename' },
  ): void {
    if (!this.entryGate(playlist.trackCount)) return;
    overlay.dialog = {
      kind: 'pickTransferTarget',
      mode,
      scope: { kind: 'playlist', id: playlist.id },
      folder: options?.wrapFolder ? playlist.name : undefined,
      includeLyrics: options?.includeLyrics ?? true,
      namePolicy: options?.namePolicy ?? 'rename',
      trackCount: playlist.trackCount,
    };
  }

  /**
   * 曲目选择集搬运（docs/85 曲目级「移动到…」）。scope=tracks 的后端通道
   * docs/84 就已预留，这里只是接上：与歌单入口共用目标目录弹窗与任务弹窗。
   * 平铺进所选目录（无歌单名文件夹），策略/歌词取默认。
   */
  startForTracks(ids: string[], mode: 'copy' | 'move'): void {
    if (ids.length === 0) return;
    if (!this.entryGate(ids.length)) return;
    overlay.dialog = {
      kind: 'pickTransferTarget',
      mode,
      scope: { kind: 'tracks', ids },
      trackCount: ids.length,
    };
  }

  /** 入口闸：任务占用 / 空歌单（或空选择）→ 吐司说明，不开弹窗 */
  private entryGate(trackCount: number): boolean {
    if (this.running || this.starting) {
      notify.showToast(t('library.fileTask.busyToast'));
      return false;
    }
    if (trackCount === 0) {
      notify.showToast(t('library.fileTask.emptyPlaylistToast'));
      return false;
    }
    return true;
  }

  /**
   * 目标目录弹窗的受理段（docs/84 §1-5 编排的应用内弹窗版）：路径由弹窗
   * 给出（粘贴输入或「浏览」走系统选框回填），系统选框不再是唯一入口。
   * `options` 是弹窗内的选项控件值（歌词/冲突策略），不给回退 payload 初值。
   * 受理成功 → 关弹窗进 running 态；失败 → 错误条说明、**弹窗保留**
   * （路径可能有手误，改完直接重试，不用重开）。busy 前置闸照旧（弹窗
   * 挂着期间任务可能被别的入口占了）。
   */
  async acceptTarget(
    dir: string,
    options?: { includeLyrics: boolean; namePolicy: 'skip' | 'rename' },
  ): Promise<void> {
    const dlg = overlay.dialog;
    if (dlg?.kind !== 'pickTransferTarget') return;
    const target = dir.trim();
    if (!target) return;
    if (this.running || this.starting) {
      notify.showToast(t('library.fileTask.busyToast'));
      return;
    }
    this.starting = true;
    try {
      const started = await ipc.files.transferStart(dlg.scope, target, {
        mode: dlg.mode,
        includeLyrics: options?.includeLyrics ?? dlg.includeLyrics ?? true,
        namePolicy: options?.namePolicy ?? dlg.namePolicy ?? 'rename',
        folder: dlg.folder,
      });
      overlay.closeDialog();
      this.receipt = null;
      this.running = {
        jobId: started.jobId,
        done: 0,
        total: started.planned,
        currentFile: null,
      };
    } catch (e) {
      if (isBusy(e)) {
        // 两个窗口 / 双击竞态下后端闸是最后的防线：话说明白，不当故障报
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
