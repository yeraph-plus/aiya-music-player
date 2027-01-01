<script lang="ts">
  import type { Snippet } from 'svelte';
  import { AlertDialog } from 'bits-ui';
  import './dialog.css';

  let { title, description, autofocus, onclose, actions, children, dismissible = true }: {
    title: string;
    /** 描述文本；不给 = 不渲染（标题已自说明的确认框，如删除文件清单） */
    description?: string;
    autofocus: () => void;
    onclose: () => void;
    actions: Snippet;
    /** 正文附加内容（如删除确认的文件名清单）；不给 = 只有描述文本 */
    children?: Snippet;
    dismissible?: boolean;
  } = $props();
</script>

<AlertDialog.Root open={true} onOpenChange={open => { if (!open) onclose(); }}>
  <AlertDialog.Portal>
    <AlertDialog.Overlay class="k-dlg-overlay" />
    <AlertDialog.Content class="k-dlg" escapeKeydownBehavior={dismissible ? 'close' : 'ignore'} onOpenAutoFocus={event => { event.preventDefault(); autofocus(); }}>
      <header class="k-dlg-head"><AlertDialog.Title class="k-dlg-title">{title}</AlertDialog.Title></header>
      {#if description}
        <AlertDialog.Description class="k-dlg-desc">{description}</AlertDialog.Description>
      {/if}
      {#if children}{@render children()}{/if}
      <footer class="k-dlg-actions">{@render actions()}</footer>
    </AlertDialog.Content>
  </AlertDialog.Portal>
</AlertDialog.Root>
