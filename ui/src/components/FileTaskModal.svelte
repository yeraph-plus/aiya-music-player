<script lang="ts">
  import { ipc } from '../lib/ipc';
  import { t } from '../lib/i18n.svelte';
  import { notify } from '../stores/notify.svelte';
  import { fileTask } from '../stores/fileTask.svelte';
  import Button from './ui/Button.svelte';
  import Dialog from './ui/Dialog.svelte';
  import Progress from './ui/Progress.svelte';

  /**
   * 文件搬运任务弹窗（docs/84 §2-3）：全局唯一，挂 `AppShell`（与 Toast 同层，
   * 不进 overlay.dialog——它要能和其他对话框并存，且生命周期归 fileTask store）。
   *
   * 两态：
   * - `running`：进度 + 取消。`dismissible={false}`——任务进行中不可 Esc/点
   *   遮罩/点 X 关闭（关了它任务还在跑，用户会以为没了）；
   * - `receipt`：终态汇总（成功/改名/跳过/歌词 + 失败明细），用户点「关闭」
   *   才清——失败明细要留在屏幕上让人看清哪几首没搬成。
   *
   * 占用语义：任务进行中再点任何入口，后端回 busy，store 直接吐司提示并让
   * 本弹窗保持原样——不会出现两个任务弹窗。
   */

  const pct = $derived(
    fileTask.running && fileTask.running.total > 0
      ? Math.min(100, Math.round((fileTask.running.done / fileTask.running.total) * 100))
      : null,
  );

  const runningTitle = $derived(
    fileTask.running
      ? t('library.fileTask.runningTitle')
      : '',
  );

  /** 打开目标文件夹：失败不弹错误框（revealed:false + reason），吐司说明 */
  function openTarget(): void {
    const r = fileTask.receipt;
    if (!r) return;
    void (async () => {
      try {
        const result = await ipc.files.transferOpenTarget(r.targetDir);
        if (!result.revealed) {
          notify.showToast(
            t('library.fileTask.openTargetFailed', { reason: result.reason ?? '' }),
          );
        }
      } catch (e) {
        notify.showToast(t('library.fileTask.openTargetFailed', { reason: String(e) }));
      }
    })();
  }
</script>

{#if fileTask.running}
  <Dialog
    title={runningTitle}
    dismissible={false}
    onclose={() => {
      /* 进行中不可关：dismissible=false 已拦 Esc/遮罩/X，这里只是兜底 */
    }}
  >
    <div class="task-body">
      <Progress value={pct} label={t('library.fileTask.progressLabel')} size="md" />
      <p class="task-meta">
        {t('library.fileTask.progressText', {
          done: fileTask.running.done,
          total: fileTask.running.total,
        })}
      </p>
      {#if fileTask.running.currentFile}
        <p class="task-file">{fileTask.running.currentFile}</p>
      {/if}
    </div>
    {#snippet actions()}
      <Button variant="danger" onclick={() => void fileTask.cancel()}>
        {t('library.fileTask.cancel')}
      </Button>
    {/snippet}
  </Dialog>
{/if}

{#if fileTask.receipt}
  {@const r = fileTask.receipt}
  <Dialog
    title={r.cancelled ? t('library.fileTask.receiptCancelledTitle') : t('library.fileTask.receiptTitle')}
    description={
      r.cancelled ? t('library.fileTask.receiptCancelledHint') : undefined
    }
    onclose={() => fileTask.dismissReceipt()}
  >
    <div class="task-body">
      <p class="task-meta">
        {t(r.mode === 'move' ? 'library.fileTask.receiptMoved' : 'library.fileTask.receiptCopied', {
          n: r.transferred,
        })}
      </p>
      {#if r.lrcTransferred > 0}
        <p class="task-meta-sub">{t('library.fileTask.receiptLyrics', { n: r.lrcTransferred })}</p>
      {/if}
      {#if r.renamed.length > 0}
        <p class="task-list-title">{t('library.fileTask.renamedTitle', { n: r.renamed.length })}</p>
        <ul class="task-list">
          {#each r.renamed as rn, i (i)}
            <li>
              <span class="task-rename-from">{rn.from}</span>
              <span class="task-rename-arrow" aria-hidden="true">→</span>
              <span class="task-rename-to">{rn.to}</span>
            </li>
          {/each}
        </ul>
      {/if}
      {#if r.skipped.length > 0}
        <p class="task-list-title">{t('library.fileTask.skippedTitle', { n: r.skipped.length })}</p>
        <ul class="task-list">
          {#each r.skipped as name, i (i)}
            <li>{name}</li>
          {/each}
        </ul>
      {/if}
      {#if r.failures.length > 0}
        <p class="task-fail-title">{t('library.fileTask.failuresTitle', { n: r.failures.length })}</p>
        <ul class="task-failures">
          {#each r.failures as f}
            <li>
              <span class="task-fail-path">{f.path}</span>
              <span class="task-fail-reason">{f.reason}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
    {#snippet actions()}
      <Button onclick={openTarget}>{t('library.fileTask.openTarget')}</Button>
      <Button variant="primary" onclick={() => fileTask.dismissReceipt()}>
        {t('common.close')}
      </Button>
    {/snippet}
  </Dialog>
{/if}

{#if fileTask.deleteReceipt}
  {@const d = fileTask.deleteReceipt}
  <Dialog
    title={t('library.fileTask.deleteReceiptTitle')}
    onclose={() => fileTask.dismissDeleteReceipt()}
  >
    <div class="task-body">
      <p class="task-meta">
        {t('library.fileTask.deleteReceiptSummary', { d: d.deleted, r: d.removed })}
      </p>
      {#if d.failures.length > 0}
        <p class="task-fail-title">{t('library.fileTask.failuresTitle', { n: d.failures.length })}</p>
        <ul class="task-failures">
          {#each d.failures as f}
            <li>
              <span class="task-fail-path">{f.path}</span>
              <span class="task-fail-reason">{f.message}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
    {#snippet actions()}
      <Button variant="primary" onclick={() => fileTask.dismissDeleteReceipt()}>
        {t('common.close')}
      </Button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .task-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-width: 240px;
  }
  .task-meta {
    margin: 0;
    font-size: var(--fs-md);
    color: var(--text-1);
  }
  .task-meta-sub {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-2);
  }
  .task-list-title {
    margin: var(--space-2) 0 0;
    font-size: var(--fs-md);
    color: var(--text-1);
    font-weight: 600;
  }
  /* 改名/跳过明细：与失败列表同一节奏，单行截断 */
  .task-list {
    margin: 0;
    padding: 0;
    list-style: none;
    max-height: 160px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .task-list li {
    font-size: var(--fs-sm);
    color: var(--text-1);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .task-rename-from {
    color: var(--text-2);
  }
  .task-rename-arrow {
    margin: 0 6px;
    color: var(--text-3);
  }
  .task-rename-to {
    color: var(--text-1);
  }
  .task-file {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .task-fail-title {
    margin: var(--space-2) 0 0;
    font-size: var(--fs-md);
    color: var(--text-1);
    font-weight: 600;
  }
  .task-failures {
    margin: 0;
    padding: 0;
    list-style: none;
    max-height: 160px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .task-failures li {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--fs-sm);
  }
  .task-fail-path {
    color: var(--text-1);
    overflow-wrap: anywhere;
  }
  .task-fail-reason {
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
</style>
