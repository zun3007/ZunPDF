<script lang="ts">
  import { AlertTriangle, CheckCircle2, FileKey2, Info, RefreshCw, ShieldAlert, Usb } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { rovingTabs } from '../lib/a11y';
  import { cleanImageWhiteBackgroundDataUrl, dataUrlToPngBytes, pickSavePdfDialog } from '../lib/ipc_office';
  import {
    listSigningCerts,
    pickCertificateFileDialog,
    signPdfDigital,
    verifyPdfSignatures,
  } from '../lib/ipc_phase3';
  import { studio } from '../lib/store.svelte';
  import type {
    AvailableCertificate,
    CertificateSourceKind,
    SignatureTrustLevel,
    SignatureVerificationReport,
    VerifiedSignatureEntry,
  } from '../lib/types';

  let verifyReport = $state<SignatureVerificationReport | null>(null);
  let verifying = $state(false);
  let certs = $state<AvailableCertificate[]>([]);
  let loadingCerts = $state(false);
  let source = $state<CertificateSourceKind>('WindowsStore');
  let pfxPath = $state('');
  let selectedCertId = $state('');
  let selectedModule = $state<string | null>(null);
  let selectedSlot = $state<number | null>(null);
  let pinOrPass = $state('');
  let reason = $state('');
  let locationText = $state('');
  let tsaUrl = $state('');
  let stampSealName = $state('');
  let stampPngBytes = $state<number[] | null>(null);
  let customDriverPath = $state('');
  let signing = $state(false);

  function resolveTrustLevel(item: VerifiedSignatureEntry): SignatureTrustLevel {
    if (item.trust_level) return item.trust_level;
    if (!item.integrity_valid && !item.is_usage_rights_only) return 'TamperedOrPartial';
    if (item.integrity_valid && !item.legacy_sha1_warning && !item.is_usage_rights_only) return 'VerifiedTrusted';
    return 'Unknown';
  }

  function trustBadgeLabel(level: SignatureTrustLevel): string {
    if (level === 'VerifiedTrusted') return i18n.msg.dsigTrustVerified;
    if (level === 'ValidSignatureUntrustedCa') return i18n.msg.dsigTrustUntrustedCa;
    if (level === 'TamperedOrPartial') return i18n.msg.dsigTrustTampered;
    return i18n.msg.dsigTrustUnknown;
  }

  async function handleSealPick(e: Event): Promise<void> {
    const file = (e.currentTarget as HTMLInputElement).files?.[0] ?? null;
    if (!file) return;
    try {
      const cleaned = await cleanImageWhiteBackgroundDataUrl(file, true, 232);
      const bytes = await dataUrlToPngBytes(cleaned.dataUrl);
      stampPngBytes = Array.from(bytes);
      stampSealName = file.name;
    } catch (err) {
      studio.showToast(String(err));
    }
  }

  const doc = $derived(studio.activeDoc);

  let lastVerifyKey = '';

  async function refreshVerification(path: string, expectKey?: string): Promise<void> {
    verifying = true;
    try {
      const rep = await verifyPdfSignatures(path);
      if (!expectKey || expectKey === lastVerifyKey) {
        verifyReport = rep;
      }
    } catch (err) {
      if (!expectKey || expectKey === lastVerifyKey) {
        verifyReport = null;
        studio.showToast(String(err));
      }
    } finally {
      if (!expectKey || expectKey === lastVerifyKey) {
        verifying = false;
      }
    }
  }

  async function refreshHardwareCerts(): Promise<void> {
    loadingCerts = true;
    try {
      certs = await listSigningCerts(customDriverPath.trim() || null);
      const matched = certs.find((c) => c.id === selectedCertId);
      if (matched) {
        pickCert(matched);
      } else if (certs.length > 0) {
        pickCert(certs[0]);
      } else {
        selectedCertId = '';
        selectedModule = null;
        selectedSlot = null;
        source = 'WindowsStore';
      }
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      loadingCerts = false;
    }
  }

  function switchSourceMode(mode: 'hardware' | 'Pkcs12File'): void {
    const wasPfx = source === 'Pkcs12File';
    const willPfx = mode === 'Pkcs12File';
    if (wasPfx !== willPfx) {
      pinOrPass = '';
    }
    if (willPfx) {
      source = 'Pkcs12File';
    } else {
      source = 'WindowsStore';
      void refreshHardwareCerts();
    }
  }

  function pickCert(cert: AvailableCertificate): void {
    source = cert.source;
    selectedCertId = cert.id;
    selectedModule = cert.module_path;
    selectedSlot = cert.slot_id;
  }

  $effect(() => {
    if (doc) {
      const key = `${doc.path}:${doc.versionBump}`;
      lastVerifyKey = key;
      void refreshVerification(doc.path, key);
    } else {
      lastVerifyKey = '';
      verifyReport = null;
    }
  });

  async function browsePfx(): Promise<void> {
    try {
      const picked = await pickCertificateFileDialog();
      if (picked) {
        pfxPath = picked;
        source = 'Pkcs12File';
      }
    } catch (err) {
      studio.showToast(String(err));
    }
  }

  async function runDigitalSign(): Promise<void> {
    if (!doc) return;
    const certKey = source === 'Pkcs12File' ? pfxPath : selectedCertId;
    if (!certKey.trim()) {
      studio.showToast(i18n.msg.dsigNeedCert);
      return;
    }
    const base = doc.title.replace(/\.pdf$/i, '');
    const out = await pickSavePdfDialog(`${base}_DaKySo.pdf`);
    if (!out) return;
    signing = true;
    try {
      await studio.flushAllDrafts(doc);
      const existingSigs = verifyReport?.entries.filter((e) => !e.is_usage_rights_only).length ?? 0;
      const yOffset = (existingSigs % 5) * 70;
      const picked = studio.pickedSignatureSpot;
      const res = await signPdfDigital(doc.path, out, {
        source,
        cert_path_or_id: certKey,
        pin_or_password: pinOrPass,
        module_path: source === 'Pkcs11Token' ? (customDriverPath.trim() || selectedModule) : null,
        slot_id: source === 'Pkcs11Token' ? selectedSlot : null,
        reason,
        location: locationText,
        tsa_url: tsaUrl.trim() || null,
        visible_page_index: picked ? picked.pageIndex : doc.currentPage,
        visible_rect: picked ? picked.rect : [40, 40 + yOffset, 230, 102 + yOffset],
        stamp_png_bytes: stampPngBytes,
      });
      pinOrPass = '';
      studio.pickedSignatureSpot = null;
      studio.pickSignatureSpotActive = false;
      studio.showToast(i18n.msg.dsigSuccess.replace('{name}', res.signer_name));
      if (!out.startsWith('preview://')) {
        await studio.openOrReloadPath(out, doc.password);
      } else {
        await refreshVerification(doc.path);
      }
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      signing = false;
    }
  }
</script>

<div class="dsig-wrap">
  <div class="section-box">
    <div class="section-head">
      <strong>{i18n.msg.dsigVerifyHeading}</strong>
      <button
        type="button"
        class="mini-btn"
        onclick={() => doc && void refreshVerification(doc.path)}
        disabled={verifying}
        title={i18n.msg.dsigVerifyHeading}
        aria-label={i18n.msg.dsigVerifyHeading}
      >
        <RefreshCw size={12} />
      </button>
    </div>

    {#if verifyReport && verifyReport.entries.length > 0}
      <div class="sig-list">
        {#each verifyReport.entries as item, idx (`${item.field_name}:${idx}`)}
          {@const trust = resolveTrustLevel(item)}
          <div
            class="sig-card"
            class:ok={trust === 'VerifiedTrusted'}
            class:warn={trust === 'ValidSignatureUntrustedCa' || item.legacy_sha1_warning}
            class:bad={trust === 'TamperedOrPartial'}
            class:info={item.is_usage_rights_only}
          >
            <div class="sig-top">
              {#if item.is_usage_rights_only}
                <Info size={14} />
              {:else if trust === 'TamperedOrPartial'}
                <ShieldAlert size={14} />
              {:else if trust === 'ValidSignatureUntrustedCa' || item.legacy_sha1_warning}
                <AlertTriangle size={14} />
              {:else}
                <CheckCircle2 size={14} />
              {/if}
              <span class="sig-signer">{item.signer_name}</span>
            </div>
            <div class="trust-row">
              <span class="trust-badge" class:ok={trust === 'VerifiedTrusted'} class:warn={trust === 'ValidSignatureUntrustedCa'} class:bad={trust === 'TamperedOrPartial'}>
                {trustBadgeLabel(trust)}
              </span>
              {#if item.has_tsa_timestamp}
                <span class="tsa-chip">{i18n.msg.dsigTsaPresent}</span>
              {/if}
            </div>
            <div class="sig-meta">{item.algorithm.includes('CMS') ? i18n.msg.dsigAlgFallback : item.algorithm}{item.issuer_name ? ` · ${item.issuer_name}` : ''}</div>
            {#if item.chain_subjects && item.chain_subjects.length > 0}
              <div class="sig-chain" title={item.chain_subjects.join(' → ')}>
                {i18n.msg.dsigChainLabel}: {item.chain_subjects.join(' → ')}
              </div>
            {/if}
            {#if item.is_usage_rights_only}
              <div class="sig-note">{i18n.msg.dsigUsageRightsNote}</div>
            {:else if !item.integrity_valid}
              <div class="sig-note">{i18n.msg.dsigTamperedNote}</div>
            {:else if item.legacy_sha1_warning}
              <div class="sig-note">{i18n.msg.dsigLegacyWarn}</div>
            {:else}
              <div class="sig-note">{i18n.msg.dsigValidNote}</div>
            {/if}
          </div>
        {/each}
      </div>
    {:else}
      <p class="empty-msg">{i18n.msg.dsigNone}</p>
    {/if}
  </div>

  <div class="section-box">
    <strong class="block-title">{i18n.msg.dsigSignHeading}</strong>
    <div class="src-tabs" role="tablist" use:rovingTabs>
      <button
        type="button"
        role="tab"
        tabindex={source !== 'Pkcs12File' ? 0 : -1}
        aria-selected={source !== 'Pkcs12File'}
        class="src-btn"
        class:selected={source !== 'Pkcs12File'}
        onclick={() => switchSourceMode('hardware')}
      >
        <Usb size={13} />
        <span>{i18n.msg.dsigTabToken}</span>
      </button>
      <button
        type="button"
        role="tab"
        tabindex={source === 'Pkcs12File' ? 0 : -1}
        aria-selected={source === 'Pkcs12File'}
        class="src-btn"
        class:selected={source === 'Pkcs12File'}
        onclick={() => switchSourceMode('Pkcs12File')}
      >
        <FileKey2 size={13} />
        <span>{i18n.msg.dsigTabPfx}</span>
      </button>
    </div>

    {#if source === 'Pkcs12File'}
      <button type="button" class="pick-btn" onclick={() => browsePfx()}>
        {pfxPath ? pfxPath.split(/[/\\]/).pop() : i18n.msg.dsigPickPfx}
      </button>
      <input type="password" class="field-in" bind:value={pinOrPass} placeholder={i18n.msg.dsigPfxPassword} aria-label={i18n.msg.dsigPfxPassword} />
    {:else}
      <div class="token-row">
        <button type="button" class="mini-btn wide" onclick={() => refreshHardwareCerts()} disabled={loadingCerts}>
          <RefreshCw size={12} />
          <span>{i18n.msg.dsigScanToken}</span>
        </button>
      </div>
      {#if certs.length > 0}
        <div class="cert-list">
          {#each certs as c (c.id)}
            <button
              type="button"
              class="cert-item"
              class:picked={selectedCertId === c.id}
              aria-pressed={selectedCertId === c.id}
              onclick={() => pickCert(c)}
            >
              <strong>{c.common_name}</strong>
              <span>{c.provider_hint.includes('CNG') ? i18n.msg.dsigProviderFallback : c.provider_hint}</span>
            </button>
          {/each}
        </div>
      {:else}
        <p class="empty-msg">{i18n.msg.dsigNoCerts}</p>
      {/if}
      <input type="text" class="field-in" bind:value={customDriverPath} placeholder={i18n.msg.dsigCustomDriverHint} aria-label={i18n.msg.dsigCustomDriverHint} />
      {#if source === 'Pkcs11Token'}
        <input type="password" class="field-in" bind:value={pinOrPass} placeholder={i18n.msg.dsigTokenPin} aria-label={i18n.msg.dsigTokenPin} />
      {/if}
    {/if}

    <input type="text" class="field-in" bind:value={reason} placeholder={i18n.msg.dsigReasonPlaceholder} aria-label={i18n.msg.dsigReasonPlaceholder} />
    <input type="text" class="field-in" bind:value={locationText} placeholder={i18n.msg.dsigLocationPlaceholder} aria-label={i18n.msg.dsigLocationPlaceholder} />
    <input type="url" class="field-in" bind:value={tsaUrl} placeholder={i18n.msg.dsigTsaUrlPlaceholder} aria-label={i18n.msg.dsigTsaUrlPlaceholder} />
    <label class="pick-btn seal-pick">
      <input type="file" accept="image/png" hidden onchange={(e) => void handleSealPick(e)} />
      <span>{stampSealName || i18n.msg.dsigPickSealBtn}</span>
    </label>
    {#if stampPngBytes}
      <button type="button" class="mini-btn" onclick={() => { stampPngBytes = null; stampSealName = ''; }}>
        {i18n.msg.dsigClearSealBtn}
      </button>
    {/if}

    <button
      type="button"
      class="pick-btn"
      aria-pressed={studio.pickSignatureSpotActive}
      onclick={() => {
        studio.activeStampToPlace = null;
        studio.pickSignatureSpotActive = !studio.pickSignatureSpotActive;
      }}
    >
      {studio.pickSignatureSpotActive ? i18n.msg.signPickSpotCancel : i18n.msg.signPickSpotBtn}
    </button>
    {#if studio.pickedSignatureSpot}
      <p class="empty-msg">
        {i18n.msg.signSpotSummary.replace('{page}', String(studio.pickedSignatureSpot.pageIndex + 1))}
      </p>
    {/if}

    <button type="button" class="btn-sign" disabled={signing} onclick={() => runDigitalSign()}>
      {signing ? i18n.msg.dsigSigning : i18n.msg.dsigSignApply}
    </button>
  </div>
</div>

<style>
  .dsig-wrap { display: flex; flex-direction: column; gap: 12px; }
  .section-box { display: flex; flex-direction: column; gap: 8px; padding: 10px; border: 1px solid var(--border); border-radius: 8px; background: var(--bg-desk); }
  .section-head { display: flex; align-items: center; justify-content: space-between; font-size: 12.5px; }
  .block-title { font-size: 12.5px; }
  .sig-list { display: flex; flex-direction: column; gap: 6px; }
  .sig-card { padding: 8px; border-radius: 7px; border: 1px solid var(--border); background: var(--bg-chrome); font-size: 12px; }
  .sig-card.ok { border-color: var(--accent); background: var(--accent-soft); }
  .sig-card.warn { border-color: var(--warn-ink); background: var(--warn-soft); }
  .sig-card.bad { border-color: var(--danger); background: var(--danger-soft); }
  .sig-top { display: flex; align-items: center; gap: 6px; font-weight: 600; }
  .sig-signer { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sig-meta { color: var(--ink-muted); font-size: 12px; margin-top: 2px; }
  .sig-note { margin-top: 3px; font-size: 12px; }
  .trust-row { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; margin-top: 4px; }
  .trust-badge, .tsa-chip { font-size: 11px; font-weight: 600; padding: 1px 7px; border-radius: 999px; background: var(--bg-desk); color: var(--ink-muted); }
  .trust-badge.ok { background: var(--accent-soft); color: var(--accent); }
  .trust-badge.warn { background: var(--warn-soft); color: var(--warn-ink); }
  .trust-badge.bad { background: var(--danger-soft); color: var(--danger); }
  .sig-chain { margin-top: 3px; font-size: 11.5px; color: var(--ink-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .seal-pick { display: flex; align-items: center; justify-content: center; }
  .empty-msg { margin: 0; font-size: 12px; color: var(--ink-muted); }
  .src-tabs { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .src-btn { height: 28px; padding: 0 6px; white-space: nowrap; display: inline-flex; align-items: center; justify-content: center; gap: 5px; border: 1px solid var(--border); border-radius: 6px; background: var(--bg-chrome); color: var(--ink-muted); font-size: 12px; font-weight: 600; cursor: pointer; }
  .src-btn.selected { border-color: var(--accent); background: var(--accent-soft); color: var(--accent); }
  .mini-btn { height: 26px; padding: 0 8px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-chrome); color: var(--ink); font-size: 12px; display: inline-flex; align-items: center; justify-content: center; gap: 5px; cursor: pointer; }
  .mini-btn.wide, .pick-btn { width: 100%; height: 30px; }
  .pick-btn { border: 1px dashed var(--border-control); border-radius: 6px; background: var(--bg-chrome); color: var(--ink); font-size: 12px; cursor: pointer; }
  .cert-list { display: flex; flex-direction: column; gap: 8px; max-height: 120px; overflow-y: auto; }
  .cert-item { padding: 6px 8px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-chrome); color: var(--ink); text-align: left; display: flex; flex-direction: column; gap: 2px; font-size: 12px; cursor: pointer; }
  .cert-item.picked { border-color: var(--accent); background: var(--accent-soft); }
  .cert-item span { font-size: 12px; color: var(--ink-muted); }
  .field-in { width: 100%; height: 30px; padding: 0 9px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-chrome); color: var(--ink); font-size: 12px; }
  .btn-sign { height: 32px; border: none; border-radius: 7px; background: var(--accent); color: var(--accent-ink); font-size: 12.5px; font-weight: 600; cursor: pointer; }
  .btn-sign:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
