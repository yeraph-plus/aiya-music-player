<script lang="ts">
  import type { Snippet } from 'svelte';
  import { AlertDialog } from 'bits-ui';
  import { X } from '@lucide/svelte';
  import IconButton from './IconButton.svelte';
  import { t } from '../../lib/i18n.svelte';
  import './dialog.css';

  /**
   * 确认框壳（alertdialog 语义：阻断式确认，读屏宣告为警告对话框）。
   *
   * 视觉结构必须与 `Dialog.svelte` 逐层对齐（head + 可选 description +
   * `.k-dlg-body` 包裹的正文 + actions，同 dialog.css 一套类）——两个壳
   * 曾经各自为政（无关闭键、正文裸渲染无内边距），观感分裂是真机反馈
   * 的问题，改壳时两边要一起看。
   *
   * 与 Dialog 的两处刻意差异：
   * 1. 保留 bits-ui `AlertDialog.Root` 的 alertdialog 语义（role/宣告），
   *    并保留其对"点外部不关闭"的阻断默认——危险确认不被误触关闭。
   * 2. `dismissible = false`（阻断态）时不出关闭键、Esc 不生效。
   */
  let { title, description, autofocus, onclose, actions, children, width = 'sm', dismissible = true }: {
    title: string;
    /** 描述文本；不给 = 不渲染（标题已自说明的确认框，如删除文件清单） */
    description?: string;
    autofocus: () => void;
    onclose: () => void;
    actions: Snippet;
    /** 正文附加内容（如删除确认的曲目清单）；包在 `.k-dlg-body` 里，自带内边距 */
    children?: Snippet;
    width?: 'sm' | 'md';
    dismissible?: boolean;
  } = $props();
</script>

<AlertDialog.Root open={true} onOpenChange={open => { if (!open) onclose(); }}>
  <AlertDialog.Portal>
    <AlertDialog.Overlay class="k-dlg-overlay" />
    <AlertDialog.Content
      class={`k-dlg${width === 'md' ? ' md' : ''}`}
      escapeKeydownBehavior={dismissible ? 'close' : 'ignore'}
      onOpenAutoFocus={event => { event.preventDefault(); autofocus(); }}
    >
      <header class="k-dlg-head">
        <AlertDialog.Title class="k-dlg-title">{title}</AlertDialog.Title>
        {#if dismissible}
          <IconButton label={t('common.close')} size="sm" onclick={onclose}>
            <X size={14} />
          </IconButton>
        {/if}
      </header>
      {#if description}
        <AlertDialog.Description class="k-dlg-desc">{description}</AlertDialog.Description>
      {/if}
      {#if children}
        <div class="k-dlg-body">
          {@render children()}
        </div>
      {/if}
      <footer class="k-dlg-actions">{@render actions()}</footer>
    </AlertDialog.Content>
  </AlertDialog.Portal>
</AlertDialog.Root>
