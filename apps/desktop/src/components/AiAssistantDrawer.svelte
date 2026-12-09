<script lang="ts">
  import { RefreshCw, Send, ShieldCheck, Sparkles, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { extractTextSpans } from '../lib/ipc';
  import { executeAiChat, listAiProviderModels, previewAiPrivacy } from '../lib/ipc_phase3';
  import { studio } from '../lib/store.svelte';
  import type { AiPrivacyPreview, AiProviderKind } from '../lib/types';

  let provider = $state<AiProviderKind>('OpenAi');
  let baseUrl = $state('');
  let model = $state('');
  let apiKey = $state('');
  let customSpec = $state('');
  let customTermsRaw = $state('');
  let userPrompt = $state('');
  let maskPii = $state(true);
  let models = $state<string[]>([]);
  let loadingModels = $state(false);
  let reviewOpen = $state(false);
  let privacyPreview = $state<AiPrivacyPreview | null>(null);
  let preparingReview = $state(false);
  let sending = $state(false);
  let replyText = $state('');
  let lastDocId: number | null = null;

  const doc = $derived(studio.activeDoc);

  $effect(() => {
    const id = doc?.docId ?? null;
    if (id !== lastDocId) {
      lastDocId = id;
      reviewOpen = false;
      privacyPreview = null;
      replyText = '';
    }
  });

  function buildConfig() {
    return {
      provider,
      model: model.trim(),
      api_key: apiKey.trim(),
      base_url: baseUrl.trim() || null,
      openapi_spec_json: provider === 'CustomOpenApi' ? customSpec.trim() || null : null,
    };
  }

  async function fetchModels(): Promise<void> {
    loadingModels = true;
    try {
      models = await listAiProviderModels(buildConfig());
      if (models.length > 0 && !model) model = models[0];
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      loadingModels = false;
    }
  }

  async function extractCurrentDocContext(): Promise<string> {
    if (!doc) return '';
    const limit = Math.min(doc.pageCount, 4);
    const chunks: string[] = [];
    for (let p = 0; p < limit; p += 1) {
      const spans = await extractTextSpans(doc.docId, p);
      if (spans.length > 0) {
        chunks.push(spans.map((s) => s.text).join(' '));
      }
    }
    return chunks.join('\n\n').slice(0, 12000);
  }

  async function preparePrivacyReview(): Promise<void> {
    if (!userPrompt.trim()) return;
    preparingReview = true;
    try {
      const rawContext = await extractCurrentDocContext();
      const terms = customTermsRaw.split(',').map((s) => s.trim()).filter(Boolean);
      privacyPreview = maskPii
        ? await previewAiPrivacy(rawContext, terms)
        : { masked_text: rawContext, total_redactions: 0, original_chars: rawContext.length, counts: [] };
      reviewOpen = true;
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      preparingReview = false;
    }
  }

  async function confirmAndSend(): Promise<void> {
    if (!privacyPreview) return;
    sending = true;
    try {
      const sysPrompt =
        i18n.locale === 'vi'
          ? 'Trả lời chính xác theo văn bản hợp đồng hoặc tài liệu được cung cấp.'
          : 'Answer accurately based solely on the provided document text.';
      const res = await executeAiChat(buildConfig(), {
        system_prompt: sysPrompt,
        user_prompt: userPrompt,
        document_context: privacyPreview.masked_text,
        mask_pii: false,
        custom_redact_terms: [],
        temperature: 0.2,
      });
      replyText = res.reply_text;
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
      <button type="button" class="close-btn" onclick={() => (studio.aiDrawerOpen = false)} aria-label={i18n.msg.cancel}>
        <X size={14} />
      </button>
    </div>

    <div class="drawer-body">
      <select class="field-in" bind:value={provider} aria-label={i18n.msg.aiProviderLabel}>
        <option value="OpenAi">OpenAI / ChatGPT</option>
        <option value="Anthropic">Claude (Anthropic)</option>
        <option value="Gemini">Google Gemini</option>
        <option value="DeepSeek">DeepSeek</option>
        <option value="Groq">Groq</option>
        <option value="Ollama">Ollama / LM Studio (Local)</option>
        <option value="OpenRouter">OpenRouter</option>
        <option value="CustomOpenApi">{i18n.msg.aiCustomEndpoint}</option>
      </select>

      <input type="password" class="field-in" bind:value={apiKey} placeholder={i18n.msg.aiApiKeyHint} aria-label={i18n.msg.aiApiKeyHint} />
      <input type="text" class="field-in" bind:value={baseUrl} placeholder={i18n.msg.aiBaseUrlHint} aria-label={i18n.msg.aiBaseUrlHint} />

      <div class="model-row">
        <input type="text" class="field-in" bind:value={model} list="ai-model-list" placeholder={i18n.msg.aiModelHint} aria-label={i18n.msg.aiModelHint} />
        <button type="button" class="icon-mini" onclick={() => fetchModels()} disabled={loadingModels} title={i18n.msg.aiFetchModels}>
          <RefreshCw size={13} />
        </button>
        <datalist id="ai-model-list">
          {#each models as m (m)}<option value={m}></option>{/each}
        </datalist>
      </div>

      {#if provider === 'CustomOpenApi'}
        <textarea class="field-area" rows="3" bind:value={customSpec} placeholder={i18n.msg.aiSpecPlaceholder} aria-label={i18n.msg.aiSpecPlaceholder}></textarea>
      {/if}

      <label class="check-row">
        <input type="checkbox" bind:checked={maskPii} onchange={() => (reviewOpen = false)} />
        <span><ShieldCheck size={13} /> {i18n.msg.aiMaskPiiLabel}</span>
      </label>
      <input
        type="text"
        class="field-in"
        bind:value={customTermsRaw}
        oninput={() => (reviewOpen = false)}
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

      {#if replyText}
        <div class="reply-box">{replyText}</div>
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
  .model-row { display: flex; gap: 6px; }
  .icon-mini { width: 32px; height: 32px; border: 1px solid var(--border); border-radius: 7px; background: var(--bg-desk); color: var(--ink); cursor: pointer; flex-shrink: 0; display: inline-flex; align-items: center; justify-content: center; }
  .check-row { display: flex; align-items: flex-start; gap: 7px; font-size: 12px; cursor: pointer; }
  .check-row span { display: inline-flex; align-items: center; gap: 5px; }
  .btn-primary { height: 32px; border: none; border-radius: 7px; background: var(--accent); color: var(--accent-ink); font-size: 12px; font-weight: 600; display: inline-flex; align-items: center; justify-content: center; gap: 6px; cursor: pointer; padding: 0 12px; }
  .btn-outline { height: 30px; border: 1px solid var(--border-strong); border-radius: 7px; background: transparent; color: var(--ink); font-size: 12px; padding: 0 10px; cursor: pointer; }
  .review-box { padding: 10px; border: 1px solid var(--accent); border-radius: 8px; background: var(--accent-soft); display: flex; flex-direction: column; gap: 6px; font-size: 12px; }
  .review-stat { font-size: 11.5px; color: var(--accent); font-weight: 600; }
  .preview-pre { margin: 0; max-height: 120px; overflow-y: auto; white-space: pre-wrap; font-family: var(--font-mono); font-size: 11px; padding: 6px; border-radius: 6px; background: var(--bg-chrome); color: var(--ink); }
  .review-actions { display: flex; justify-content: flex-end; gap: 6px; }
  .reply-box { padding: 10px; border-radius: 8px; border: 1px solid var(--border); background: var(--bg-desk); font-size: 12.5px; line-height: 1.5; white-space: pre-wrap; }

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
