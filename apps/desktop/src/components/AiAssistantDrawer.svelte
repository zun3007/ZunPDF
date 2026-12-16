<script lang="ts">
  import { RefreshCw, Send, ShieldCheck, Sparkles, Trash2, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { extractTextSpans } from '../lib/ipc';
  import { executeAiChat, listAiProviderModels, previewAiPrivacy } from '../lib/ipc_phase3';
  import { studio } from '../lib/store.svelte';
  import { studioCaches } from '../lib/studio_caches.svelte';
  import type { AiPrivacyPreview, AiProviderKind } from '../lib/types';

  let userPrompt = $state('');
  let models = $state<string[]>([]);
  let loadingModels = $state(false);
  let reviewOpen = $state(false);
  let privacyPreview = $state<AiPrivacyPreview | null>(null);
  let preparingReview = $state(false);
  let sending = $state(false);
  let contextNotice = $state('');
  let lastDocId: number | null = null;

  const doc = $derived(studio.activeDoc);
  const cfg = $derived(studioCaches.aiConfig);
  const chatTurns = $derived(doc ? (studioCaches.aiChatByTab[doc.tabId] ?? []) : []);

  $effect(() => {
    const id = doc?.docId ?? null;
    if (id !== lastDocId) {
      lastDocId = id;
      reviewOpen = false;
      privacyPreview = null;
      contextNotice = '';
    }
  });

  function buildConfig() {
    return {
      provider: cfg.provider,
      model: cfg.model.trim(),
      api_key: studioCaches.aiApiKey.trim(),
      base_url: cfg.baseUrl.trim() || null,
      openapi_spec_json: cfg.provider === 'CustomOpenApi' ? cfg.customSpec.trim() || null : null,
    };
  }

  async function fetchModels(): Promise<void> {
    loadingModels = true;
    try {
      models = await listAiProviderModels(buildConfig());
      if (models.length > 0 && !cfg.model) studioCaches.updateAiConfig({ model: models[0] });
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      loadingModels = false;
    }
  }

  async function extractCurrentDocContext(): Promise<{ text: string; notice: string }> {
    if (!doc) return { text: '', notice: '' };
    const windowSize = Math.min(doc.pageCount, 8);
    const startPage = Math.max(0, Math.min(doc.pageCount - windowSize, doc.currentPage - Math.floor(windowSize / 2)));
    const endPage = Math.min(doc.pageCount, startPage + windowSize);
    const chunks: string[] = [];
    let pagesIncluded = 0;
    let totalLen = 0;
    for (let p = startPage; p < endPage; p += 1) {
      const spans = await extractTextSpans(doc.docId, p);
      if (spans.length > 0) {
        const txt = spans.map((s) => s.text).join(' ');
        chunks.push(txt);
        totalLen += txt.length;
      }
      pagesIncluded += 1;
      if (totalLen >= 12000) break;
    }
    const raw = chunks.join('\n\n');
    const truncated = pagesIncluded < doc.pageCount || raw.length > 12000;
    const notice = truncated
      ? i18n.msg.aiContextTruncated
          .replace('{shown}', String(pagesIncluded))
          .replace('{total}', String(doc.pageCount))
      : '';
    return { text: raw.slice(0, 12000), notice };
  }

  async function preparePrivacyReview(): Promise<void> {
    if (!userPrompt.trim()) return;
    preparingReview = true;
    try {
      const extracted = await extractCurrentDocContext();
      contextNotice = extracted.notice;
      const terms = cfg.customTermsRaw.split(',').map((s) => s.trim()).filter(Boolean);
      privacyPreview = cfg.maskPii
        ? await previewAiPrivacy(extracted.text, terms)
        : { masked_text: extracted.text, total_redactions: 0, original_chars: extracted.text.length, counts: [] };
      reviewOpen = true;
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      preparingReview = false;
    }
  }

  async function confirmAndSend(): Promise<void> {
    if (!privacyPreview || !doc) return;
    sending = true;
    const promptText = userPrompt.trim();
    try {
      const terms = cfg.customTermsRaw.split(',').map((s) => s.trim()).filter(Boolean);
      const sysPrompt =
        i18n.locale === 'vi'
          ? 'Trả lời chính xác theo văn bản hợp đồng hoặc tài liệu được cung cấp.'
          : 'Answer accurately based solely on the provided document text.';
      const historyBlock = chatTurns
        .slice(-6)
        .map((t) => `${t.role === 'user' ? 'User' : 'Assistant'}: ${t.text}`)
        .join('\n');
      const fullPrompt = historyBlock ? `${historyBlock}\nUser: ${promptText}` : promptText;
      const res = await executeAiChat(buildConfig(), {
        system_prompt: sysPrompt,
        user_prompt: fullPrompt,
        document_context: privacyPreview.masked_text,
        mask_pii: cfg.maskPii,
        custom_redact_terms: terms,
        temperature: 0.2,
      });
      studioCaches.appendAiTurn(doc.tabId, { id: `u-${Date.now()}`, role: 'user', text: promptText, createdAt: Date.now() });
      studioCaches.appendAiTurn(doc.tabId, {
        id: `a-${Date.now()}`,
        role: 'assistant',
        text: res.reply_text,
        model: res.model_used,
        piiCount: res.pii_redactions_applied,
        createdAt: Date.now(),
      });
      userPrompt = '';
      reviewOpen = false;
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      sending = false;
    }
  }
</script>

{#if studio.aiEnabled && studio.aiDrawerOpen}
  <aside class="ai-drawer" aria-label={i18n.msg.aiTitle}>
    <div class="drawer-head">
      <div class="head-left"><Sparkles size={15} /> <strong>{i18n.msg.aiTitle}</strong></div>
      <div class="head-actions">
        {#if doc && chatTurns.length > 0}
          <button type="button" class="close-btn" onclick={() => studioCaches.clearAiHistory(doc.tabId)} title={i18n.msg.aiClearHistory} aria-label={i18n.msg.aiClearHistory}>
            <Trash2 size={14} />
          </button>
        {/if}
        <button type="button" class="close-btn" onclick={() => (studio.aiDrawerOpen = false)} aria-label={i18n.msg.cancel}>
          <X size={14} />
        </button>
      </div>
    </div>

    <div class="drawer-body">
      <select class="field-in" value={cfg.provider} onchange={(e) => studioCaches.updateAiConfig({ provider: e.currentTarget.value as AiProviderKind })} aria-label={i18n.msg.aiProviderLabel}>
        <option value="OpenAi">OpenAI / ChatGPT</option>
        <option value="Anthropic">Claude (Anthropic)</option>
        <option value="Gemini">Google Gemini</option>
        <option value="DeepSeek">DeepSeek</option>
        <option value="Groq">Groq</option>
        <option value="Ollama">Ollama / LM Studio (Local)</option>
        <option value="OpenRouter">OpenRouter</option>
        <option value="CustomOpenApi">{i18n.msg.aiCustomEndpoint}</option>
      </select>

      <details class="cfg-details">
        <summary class="cfg-summary">{i18n.msg.aiConfigToggle}{cfg.model.trim() ? ` · ${cfg.model.trim()}` : ''}</summary>
        <div class="cfg-body">
          <input type="password" class="field-in" bind:value={studioCaches.aiApiKey} placeholder={i18n.msg.aiApiKeyHint} aria-label={i18n.msg.aiApiKeyHint} />
          <input type="text" class="field-in" value={cfg.baseUrl} oninput={(e) => studioCaches.updateAiConfig({ baseUrl: e.currentTarget.value })} placeholder={i18n.msg.aiBaseUrlHint} aria-label={i18n.msg.aiBaseUrlHint} />
          <div class="model-row">
            <input type="text" class="field-in" value={cfg.model} oninput={(e) => studioCaches.updateAiConfig({ model: e.currentTarget.value })} list="ai-model-list" placeholder={i18n.msg.aiModelHint} aria-label={i18n.msg.aiModelHint} />
            <button type="button" class="icon-mini" onclick={() => fetchModels()} disabled={loadingModels} title={i18n.msg.aiFetchModels}>
              <RefreshCw size={13} />
            </button>
            <datalist id="ai-model-list">
              {#each models as m (m)}<option value={m}></option>{/each}
            </datalist>
          </div>
          {#if cfg.provider === 'CustomOpenApi'}
            <textarea class="field-area" rows="3" value={cfg.customSpec} oninput={(e) => studioCaches.updateAiConfig({ customSpec: e.currentTarget.value })} placeholder={i18n.msg.aiSpecPlaceholder} aria-label={i18n.msg.aiSpecPlaceholder}></textarea>
          {/if}
        </div>
      </details>

      <label class="check-row">
        <input type="checkbox" checked={cfg.maskPii} oninput={(e) => studioCaches.updateAiConfig({ maskPii: e.currentTarget.checked })} onchange={() => (reviewOpen = false)} />
        <span><ShieldCheck size={13} /> {i18n.msg.aiMaskPiiLabel}</span>
      </label>
      <input
        type="text"
        class="field-in"
        value={cfg.customTermsRaw}
        oninput={(e) => { studioCaches.updateAiConfig({ customTermsRaw: e.currentTarget.value }); reviewOpen = false; }}
        placeholder={i18n.msg.aiCustomRedactHint}
        aria-label={i18n.msg.aiCustomRedactHint}
      />

      <textarea class="field-area" rows="3" bind:value={userPrompt} placeholder={i18n.msg.aiPromptHint} aria-label={i18n.msg.aiPromptHint}></textarea>
      <button type="button" class="btn-primary" disabled={!userPrompt.trim() || preparingReview} onclick={() => preparePrivacyReview()}>
        <Send size={13} /> <span>{i18n.msg.aiReviewBeforeSend}</span>
      </button>

      {#if reviewOpen && privacyPreview}
        {@const previewCap = 1500}
        <div class="review-box">
          <strong>{i18n.msg.aiReviewTitle}</strong>
          <span class="review-stat">{i18n.msg.aiRedactedCount.replace('{count}', String(privacyPreview.total_redactions))}</span>
          {#if privacyPreview.counts.length > 0}
            <div class="pii-chips">
              {#each privacyPreview.counts as c (c.category)}
                <span class="pii-chip">{c.category}: {c.count}</span>
              {/each}
            </div>
          {/if}
          {#if contextNotice}
            <span class="ctx-note">{contextNotice}</span>
          {/if}
          <pre class="preview-pre">{privacyPreview.masked_text.slice(0, previewCap) || i18n.msg.aiNoDocText}</pre>
          {#if privacyPreview.masked_text.length > previewCap}
            <span class="review-stat">
              {i18n.msg.aiPreviewTruncated
                .replace('{shown}', String(previewCap))
                .replace('{total}', String(privacyPreview.masked_text.length))}
            </span>
          {/if}
          <div class="review-actions">
            <button type="button" class="btn-outline" onclick={() => (reviewOpen = false)}>{i18n.msg.cancel}</button>
            <button type="button" class="btn-primary" disabled={sending} onclick={() => confirmAndSend()}>
              {sending ? i18n.msg.aiSending : i18n.msg.aiConfirmSend}
            </button>
          </div>
        </div>
      {/if}

      {#if chatTurns.length > 0}
        <div class="chat-thread">
          {#each chatTurns as turn (turn.id)}
            <div class="reply-box" class:user-turn={turn.role === 'user'}>{turn.text}</div>
          {/each}
        </div>
      {/if}
    </div>
  </aside>
{/if}

<style>
  .ai-drawer { width: 312px; min-width: 280px; border-left: 1px solid var(--border); background: var(--bg-chrome); display: flex; flex-direction: column; overflow: hidden; }
  .drawer-head { padding: 12px 14px; border-bottom: 1px solid var(--border); display: flex; align-items: center; justify-content: space-between; }
  .head-left { display: flex; align-items: center; gap: 7px; color: var(--accent); font-size: 13.5px; }
  .close-btn { width: 26px; height: 26px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .drawer-body { flex: 1; overflow-y: auto; padding: 12px 14px; display: flex; flex-direction: column; gap: 9px; }
  .field-in, .field-area { width: 100%; padding: 6px 9px; border: 1px solid var(--border); border-radius: 7px; background: var(--bg-desk); color: var(--ink); font-size: 12px; }
  .field-in { height: 32px; }
  .model-row { display: flex; gap: 8px; }
  .icon-mini { width: 32px; height: 32px; border: 1px solid var(--border); border-radius: 7px; background: var(--bg-desk); color: var(--ink); cursor: pointer; flex-shrink: 0; display: inline-flex; align-items: center; justify-content: center; }
  .cfg-details { border: 1px solid var(--border); border-radius: 7px; background: var(--bg-desk); padding: 6px 8px; }
  .cfg-summary { font-size: 12px; font-weight: 600; color: var(--ink-muted); cursor: pointer; }
  .cfg-body { margin-top: 8px; display: flex; flex-direction: column; gap: 8px; }
  .check-row { display: flex; align-items: flex-start; gap: 7px; font-size: 12px; cursor: pointer; }
  .check-row input { margin-top: 2px; flex-shrink: 0; }
  .check-row span { display: inline-flex; align-items: flex-start; gap: 5px; line-height: 1.35; }
  .check-row :global(svg) { flex-shrink: 0; margin-top: 2px; }
  .btn-primary { height: 32px; border: none; border-radius: 7px; background: var(--accent); color: var(--accent-ink); font-size: 12px; font-weight: 600; display: inline-flex; align-items: center; justify-content: center; gap: 6px; cursor: pointer; padding: 0 12px; }
  .btn-primary:disabled { opacity: 0.45; cursor: not-allowed; }
  .btn-outline { height: 30px; border: 1px solid var(--border-strong); border-radius: 7px; background: transparent; color: var(--ink); font-size: 12px; padding: 0 10px; cursor: pointer; }
  .review-box { padding: 10px; border: 1px solid var(--accent); border-radius: 8px; background: var(--accent-soft); display: flex; flex-direction: column; gap: 6px; font-size: 12px; }
  .review-stat { font-size: 12px; color: var(--accent); font-weight: 600; }
  .pii-chips { display: flex; flex-wrap: wrap; gap: 4px; }
  .pii-chip { font-size: 12px; padding: 1px 6px; border-radius: 999px; background: var(--bg-chrome); color: var(--ink); border: 1px solid var(--border); }
  .ctx-note { font-size: 12px; color: var(--ink-muted); }
  .preview-pre { margin: 0; max-height: 120px; overflow-y: auto; white-space: pre-wrap; font-family: var(--font-mono); font-size: 12px; padding: 6px; border-radius: 6px; background: var(--bg-chrome); color: var(--ink); }
  .review-actions { display: flex; justify-content: flex-end; gap: 8px; }
  .head-actions { display: inline-flex; align-items: center; gap: 4px; }
  .chat-thread { display: flex; flex-direction: column; gap: 6px; }
  .reply-box { padding: 10px; border-radius: 8px; border: 1px solid var(--border); background: var(--bg-desk); font-size: 12.5px; line-height: 1.5; white-space: pre-wrap; }
  .reply-box.user-turn { border-color: var(--accent); background: var(--accent-soft); font-weight: 500; }

  @media (max-width: 720px) {
    .ai-drawer {
      width: 100%;
      min-width: 0;
      max-height: 45vh;
      border-left: none;
      border-top: 1px solid var(--border);
    }
  }
</style>
