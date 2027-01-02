import React, { useEffect, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import {
  CheckCircle2,
  Cpu,
  Download,
  Eye,
  EyeOff,
  FolderOpen,
  HardDrive,
  Keyboard,
  Loader2,
  Lock,
  Palette,
  Save,
  ShieldCheck,
  Sparkles,
  Trash2,
  Upload,
  XCircle,
} from 'lucide-react';
import { open as openFileDialog, save as saveFileDialog } from '@tauri-apps/plugin-dialog';
import { api, isTauriRuntime } from '@/services/api';
import { DEFAULT_FLUX_USER_AGENT, useAppStore } from '@/store/useAppStore';
import type { AiProvider, AiTestResult, AppSettings, AppTheme } from '@/types/iptv';

const THEME_OPTIONS: Array<{
  id: AppTheme;
  name: string;
  desc: string;
  swatch: string;
}> = [
  {
    id: 'aurora',
    name: 'AI Aurora',
    desc: 'Mavi-mor cam derinliği (Önerilen)',
    swatch: 'from-sky-400 via-indigo-500 to-violet-500',
  },
  {
    id: 'midnight',
    name: 'Klasik Gece',
    desc: 'Sade koyu lacivert arayüz',
    swatch: 'from-slate-600 via-slate-700 to-slate-900',
  },
  {
    id: 'oled',
    name: 'OLED Siyah',
    desc: 'Saf siyah, sıfır parıltı',
    swatch: 'from-zinc-700 via-zinc-900 to-black',
  },
  {
    id: 'cinema',
    name: 'Sinema Amber',
    desc: 'Sıcak salon ışığı atmosferi',
    swatch: 'from-amber-400 via-orange-600 to-stone-900',
  },
];

const PROVIDER_DEFAULT_MODEL: Record<AiProvider, string> = {
  local: '',
  gemini: 'gemini-2.5-flash',
  openai: 'gpt-4o-mini',
  openrouter: 'google/gemini-2.0-flash-001',
  ollama: 'llama3.2',
};

export const SettingsPage: React.FC = () => {
  const { settings, saveSettings, playerEngineType, showToast, bootstrap, pinUnlocked, lockParentalPin } =
    useAppStore(
      useShallow((s) => ({
        settings: s.settings,
        saveSettings: s.saveSettings,
        playerEngineType: s.player.engine,
        showToast: s.showToast,
        bootstrap: s.bootstrap,
        pinUnlocked: s.pinUnlocked,
        lockParentalPin: s.lockParentalPin,
      })),
    );
  const [form, setForm] = useState<AppSettings>(settings);
  const [showAiKey, setShowAiKey] = useState(false);
  const [testingAi, setTestingAi] = useState(false);
  const [aiTestResult, setAiTestResult] = useState<AiTestResult | null>(null);

  useEffect(() => {
    setForm(settings);
  }, [settings]);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    await saveSettings(form);
  };

  const handleTestAi = async () => {
    if (!isTauriRuntime()) return;
    setTestingAi(true);
    setAiTestResult(null);
    try {
      const res = await api.aiTestConnection({
        provider: form.aiProvider || 'local',
        apiKey: form.aiApiKey ?? null,
        model: form.aiModel || '',
        baseUrl: form.aiBaseUrl ?? null,
      });
      setAiTestResult(res);
    } catch (err) {
      setAiTestResult({ ok: false, message: String(err), models: [] });
    } finally {
      setTestingAi(false);
    }
  };

  const handleClearAiCache = async () => {
    if (!isTauriRuntime()) return;
    try {
      await api.aiClearCache();
      showToast('AI önbelleği temizlendi.', 'success');
    } catch (err) {
      showToast(`Önbellek temizlenemedi: ${String(err)}`, 'error');
    }
  };

  const pickRecordingDir = async () => {
    if (!isTauriRuntime()) return;
    const selected = await openFileDialog({ directory: true, multiple: false });
    if (typeof selected === 'string') {
      setForm({ ...form, recordingDir: selected });
    }
  };

  const handleExportBackup = async () => {
    if (!isTauriRuntime()) return;
    const target = await saveFileDialog({
      defaultPath: 'flux-iptv-player-yedek.fluxbackup',
      filters: [{ name: 'Flux IPTV Player Yedek', extensions: ['fluxbackup', 'json'] }],
    });
    if (typeof target === 'string') {
      try {
        const count = await api.exportBackup(target);
        showToast(`Yedek kaydedildi (${count} profil dışa aktarıldı).`, 'success');
      } catch (err) {
        showToast(`Yedekleme hatası: ${String(err)}`, 'error');
      }
    }
  };

  const handleImportBackup = async () => {
    if (!isTauriRuntime()) return;
    const source = await openFileDialog({
      multiple: false,
      filters: [{ name: 'Flux IPTV Player Yedek', extensions: ['fluxbackup', 'json'] }],
    });
    if (typeof source === 'string') {
      try {
        const count = await api.importBackup(source);
        await bootstrap();
        showToast(`Yedek geri yüklendi (${count} yeni profil eklendi).`, 'success');
      } catch (err) {
        showToast(`Geri yükleme hatası: ${String(err)}`, 'error');
      }
    }
  };

  return (
    <div className="h-full overflow-y-auto p-6 lg:p-8">
      <div className="mx-auto max-w-4xl">
        <h2 className="text-2xl font-bold text-white">Ayarlar</h2>
        <p className="mt-1 text-xs text-slate-400">
          Tema, Yapay Zeka (AI) motoru, donanım hızlandırma, Timeshift ve ebeveyn kontrolleri.
        </p>

        <form onSubmit={(e) => void handleSave(e)} className="mt-6 space-y-6">
          {/* Appearance & AI Theme */}
          <section className="ai-glow-card rounded-2xl p-6">
            <h3 className="mb-4 flex items-center gap-2 text-sm font-bold text-sky-300">
              <Palette className="h-4 w-4" />
              Görünüm &amp; Tema
            </h3>

            <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
              {THEME_OPTIONS.map((t) => {
                const selected = (form.theme || 'aurora') === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => {
                      setForm({ ...form, theme: t.id });
                      document.documentElement.setAttribute('data-theme', t.id);
                    }}
                    className={`rounded-xl border p-3 text-left transition ${
                      selected
                        ? 'border-sky-400 bg-sky-500/15 ring-1 ring-sky-400/40'
                        : 'border-slate-800 bg-slate-950/60 hover:border-slate-700'
                    }`}
                  >
                    <div
                      className={`mb-2.5 h-6 w-full rounded-lg bg-gradient-to-r ${t.swatch} ring-1 ring-white/10`}
                    />
                    <p className="text-xs font-bold text-white">{t.name}</p>
                    <p className="mt-0.5 text-[10px] text-slate-400">{t.desc}</p>
                  </button>
                );
              })}
            </div>

            <label className="mt-4 flex cursor-pointer items-center justify-between rounded-xl border border-slate-800/80 bg-slate-950/60 px-4 py-3">
              <div>
                <p className="text-xs font-semibold text-slate-200">
                  Dinamik Ortam Işığı (Ambient Glow)
                </p>
                <p className="text-[11px] text-slate-500">
                  Film ve dizi detay ekranlarında afiş renklerinden yumuşak sinematik arka plan
                  ışığı oluşturur
                </p>
              </div>
              <input
                type="checkbox"
                checked={form.ambientGlow !== false}
                onChange={(e) => setForm({ ...form, ambientGlow: e.target.checked })}
                className="h-4 w-4 accent-sky-500"
              />
            </label>
          </section>

          {/* AI Engine Configuration */}
          <section className="ai-glow-card rounded-2xl p-6">
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
              <h3 className="flex items-center gap-2 text-sm font-bold text-violet-300">
                <Sparkles className="h-4 w-4 text-sky-300" />
                Yapay Zeka (AI) Asistan Motoru
              </h3>
              <button
                type="button"
                onClick={() => void handleClearAiCache()}
                className="flex items-center gap-1.5 rounded-lg bg-slate-900 px-2.5 py-1.5 text-[11px] font-medium text-slate-300 ring-1 ring-slate-700 hover:bg-slate-800"
              >
                <Trash2 className="h-3 w-3 text-slate-400" />
                AI Önbelleğini Temizle
              </button>
            </div>

            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  AI Sağlayıcı
                </label>
                <select
                  value={form.aiProvider || 'local'}
                  onChange={(e) => {
                    const prov = e.target.value as AiProvider;
                    setAiTestResult(null);
                    setForm({
                      ...form,
                      aiProvider: prov,
                      aiModel: PROVIDER_DEFAULT_MODEL[prov] || form.aiModel || '',
                      aiBaseUrl:
                        prov === 'ollama' ? form.aiBaseUrl || 'http://127.0.0.1:11434' : form.aiBaseUrl,
                    });
                  }}
                  className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
                >
                  <option value="local">Yerel Türkçe Model (Anahtarsız — Düşük bellek)</option>
                  <option value="gemini">Google Gemini (Önerilen — Ücretsiz API Katmanı)</option>
                  <option value="ollama">Ollama (Tamamen Yerel PC / İnternetsiz &amp; Ücretsiz)</option>
                  <option value="openai">OpenAI (ChatGPT API)</option>
                  <option value="openrouter">OpenRouter (Çoklu Model)</option>
                </select>
              </div>

              {(!form.aiProvider || form.aiProvider === 'local') && (
                <p className="md:col-span-2 text-[11px] leading-relaxed text-slate-400">
                  Bellek yeterse Türkçe model bir kez indirilir, yetmezse daha küçük hafif model kullanılır.
                  İkisi de bilgisayarı sürekli meşgul etmez: yalnızca soru sırasında 2 işlemci iş parçacığıyla
                  çalışır ve kısa süre sonra bellekten çıkar. Bellek yetmezse hızlı katalog araması devreye girer.
                </p>
              )}

              {form.aiProvider && form.aiProvider !== 'local' && (
                <div>
                  <label className="mb-1.5 block text-xs font-medium text-slate-300">
                    Model Adı
                  </label>
                  <input
                    type="text"
                    value={form.aiModel || ''}
                    onChange={(e) => setForm({ ...form, aiModel: e.target.value })}
                    placeholder={
                      PROVIDER_DEFAULT_MODEL[(form.aiProvider as AiProvider) || 'gemini']
                    }
                    className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
                  />
                </div>
              )}

              {(form.aiProvider === 'gemini' ||
                form.aiProvider === 'openai' ||
                form.aiProvider === 'openrouter') && (
                <div className="md:col-span-2">
                  <label className="mb-1.5 block text-xs font-medium text-slate-300">
                    API Anahtarı (Yalnızca yerel bilgisayarınızda saklanır)
                  </label>
                  <div className="relative">
                    <input
                      type={showAiKey ? 'text' : 'password'}
                      value={form.aiApiKey || ''}
                      onChange={(e) => setForm({ ...form, aiApiKey: e.target.value || null })}
                      placeholder={
                        form.aiProvider === 'gemini'
                          ? 'AIza... (aistudio.google.com üzerinden ücretsiz alınabilir)'
                          : 'sk-...'
                      }
                      className="w-full rounded-xl border border-slate-800 bg-slate-950 py-2.5 pl-3.5 pr-10 font-mono text-xs text-white outline-none focus:border-sky-500"
                    />
                    <button
                      type="button"
                      onClick={() => setShowAiKey((v) => !v)}
                      className="absolute right-3 top-1/2 -translate-y-1/2 text-slate-400 hover:text-white"
                      title={showAiKey ? 'Gizle' : 'Göster'}
                    >
                      {showAiKey ? <EyeOff className="h-4 w-4" /> : <Eye className="h-4 w-4" />}
                    </button>
                  </div>
                </div>
              )}

              {(form.aiProvider === 'ollama' ||
                form.aiProvider === 'openai' ||
                form.aiProvider === 'openrouter') && (
                <div className="md:col-span-2">
                  <label className="mb-1.5 block text-xs font-medium text-slate-300">
                    Sunucu Adresi (Opsiyonel)
                  </label>
                  <input
                    type="text"
                    value={form.aiBaseUrl || ''}
                    onChange={(e) => setForm({ ...form, aiBaseUrl: e.target.value || null })}
                    placeholder={
                      form.aiProvider === 'ollama'
                        ? 'http://127.0.0.1:11434'
                        : form.aiProvider === 'openrouter'
                          ? 'https://openrouter.ai/api/v1'
                          : 'https://api.openai.com/v1'
                    }
                    className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 font-mono text-xs text-white outline-none focus:border-sky-500"
                  />
                </div>
              )}
            </div>

            <div className="mt-4 flex flex-wrap items-center gap-3">
              <button
                type="button"
                onClick={() => void handleTestAi()}
                disabled={testingAi}
                className="ai-pill-btn flex items-center gap-2 rounded-xl px-4 py-2 text-xs font-semibold text-sky-100 transition disabled:opacity-50"
              >
                {testingAi ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Sparkles className="h-3.5 w-3.5 text-sky-300" />
                )}
                Bağlantıyı Test Et
              </button>

              {aiTestResult && (
                <div
                  className={`flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs ${
                    aiTestResult.ok
                      ? 'bg-emerald-500/15 text-emerald-300 ring-1 ring-emerald-500/30'
                      : 'bg-rose-500/15 text-rose-300 ring-1 ring-rose-500/30'
                  }`}
                >
                  {aiTestResult.ok ? (
                    <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
                  ) : (
                    <XCircle className="h-3.5 w-3.5 shrink-0" />
                  )}
                  <span>{aiTestResult.message}</span>
                </div>
              )}
            </div>

            {aiTestResult?.models && aiTestResult.models.length > 0 && (
              <div className="mt-3 flex flex-wrap items-center gap-1.5">
                <span className="text-[11px] text-slate-400">Yüklü Ollama modelleri:</span>
                {aiTestResult.models.map((m) => (
                  <button
                    key={m}
                    type="button"
                    onClick={() => setForm({ ...form, aiModel: m })}
                    className={`rounded-lg px-2 py-0.5 font-mono text-[11px] transition ${
                      form.aiModel === m
                        ? 'bg-sky-500 text-slate-950 font-bold'
                        : 'bg-slate-800 text-slate-200 hover:bg-slate-700'
                    }`}
                  >
                    {m}
                  </button>
                ))}
              </div>
            )}
          </section>

          {/* Hardware Decoding & Playback */}
          <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
            <h3 className="mb-4 flex items-center gap-2 text-sm font-bold text-sky-300">
              <Cpu className="h-4 w-4" />
              Video Motoru & Donanım Hızlandırma (`libmpv`)
            </h3>

            <div className="mb-4 flex items-center justify-between rounded-xl border border-slate-800 bg-slate-950/70 px-4 py-3 text-xs">
              <span className="text-slate-400">Aktif Oynatıcı Motoru</span>
              <span
                className={`font-mono font-bold ${
                  playerEngineType === 'libmpv' ? 'text-emerald-400' : 'text-amber-300'
                }`}
              >
                {playerEngineType === 'libmpv'
                  ? 'libmpv Native GPU (Varsayılan — MPEG-TS / HEVC / Timeshift)'
                  : 'Web HLS Yedek (libmpv bulunamadı)'}
              </span>
            </div>

            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  Donanım Dekoderi (hwdec)
                </label>
                <select
                  value={form.hwdec}
                  onChange={(e) => setForm({ ...form, hwdec: e.target.value })}
                  className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
                >
                  <option value="auto-safe">Otomatik Güvenli (Önerilen — Windows & Linux)</option>
                  <option value="d3d11va">D3D11VA (Windows Direct3D 11)</option>
                  <option value="vaapi">VA-API (Linux Intel / AMD)</option>
                  <option value="nvdec">NVDEC (Windows / Linux NVIDIA)</option>
                  <option value="no">Yazılım Çözümleme (CPU)</option>
                </select>
              </div>

              <div>
                <div className="mb-1.5 flex items-center justify-between gap-2">
                  <label className="block text-xs font-medium text-slate-300">
                    Varsayılan User-Agent
                  </label>
                  {form.defaultUserAgent === DEFAULT_FLUX_USER_AGENT ||
                  form.defaultUserAgent.trim() === '' ||
                  form.defaultUserAgent.startsWith('Flux IPTV Player/') ? (
                    <span className="rounded-md bg-emerald-500/15 px-2 py-0.5 text-[10px] font-semibold text-emerald-300 ring-1 ring-emerald-500/30">
                      Otomatik (Sürüme Göre)
                    </span>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setForm({ ...form, defaultUserAgent: DEFAULT_FLUX_USER_AGENT })}
                      className="text-[11px] font-medium text-sky-400 hover:text-sky-300"
                    >
                      Otomatiğe Sıfırla ({DEFAULT_FLUX_USER_AGENT})
                    </button>
                  )}
                </div>
                <input
                  type="text"
                  value={form.defaultUserAgent}
                  onChange={(e) => setForm({ ...form, defaultUserAgent: e.target.value })}
                  placeholder={DEFAULT_FLUX_USER_AGENT}
                  className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white placeholder-slate-500 outline-none focus:border-sky-500"
                />
                <p className="mt-1 text-[11px] text-slate-500">
                  Otomatik modda her güncellemede uygulama sürümüne göre kendiliğinden yenilenir.
                </p>
              </div>

              <label className="flex cursor-pointer items-center justify-between rounded-xl border border-slate-800 bg-slate-950/60 px-4 py-3">
                <div>
                  <p className="text-xs font-semibold text-slate-200">
                    Deinterlace (50i TV Yayınları)
                  </p>
                  <p className="text-[11px] text-slate-500">
                    Spor ve canlı TV yayınlarında tarama çizgilerini giderir
                  </p>
                </div>
                <input
                  type="checkbox"
                  checked={form.deinterlace}
                  onChange={(e) => setForm({ ...form, deinterlace: e.target.checked })}
                  className="h-4 w-4 accent-sky-500"
                />
              </label>

              <label className="flex cursor-pointer items-center justify-between rounded-xl border border-slate-800 bg-slate-950/60 px-4 py-3">
                <div>
                  <p className="text-xs font-semibold text-slate-200">Otomatik Yeniden Bağlan</p>
                  <p className="text-[11px] text-slate-500">
                    Akış koptuğunda yayını otomatik olarak toparlar
                  </p>
                </div>
                <input
                  type="checkbox"
                  checked={form.autoReconnect}
                  onChange={(e) => setForm({ ...form, autoReconnect: e.target.checked })}
                  className="h-4 w-4 accent-sky-500"
                />
              </label>
            </div>
          </section>

          {/* Local Timeshift & Catch-up Buffer */}
          <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
            <h3 className="mb-4 flex items-center gap-2 text-sm font-bold text-emerald-300">
              <HardDrive className="h-4 w-4" />
              Yerel Timeshift & Tekrar Oynatma (Catch-up) Tamponu
            </h3>

            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              <div className="md:col-span-2">
                <div className="mb-1.5 flex items-center justify-between text-xs">
                  <label className="font-medium text-slate-300">
                    Canlı Yayın Geri Sarma Tampon Boyutu (Timeshift Cache)
                  </label>
                  <span className="font-mono font-bold text-sky-300">
                    {form.timeshiftCacheMb} MB (~{Math.round(form.timeshiftCacheMb / 35)} dk HD)
                  </span>
                </div>
                <input
                  type="range"
                  min={128}
                  max={2048}
                  step={128}
                  value={form.timeshiftCacheMb}
                  onChange={(e) =>
                    setForm({ ...form, timeshiftCacheMb: Number(e.target.value) })
                  }
                  className="dvr-slider h-2 w-full rounded-full bg-slate-800"
                />
              </div>

              <label className="flex cursor-pointer items-center justify-between rounded-xl border border-slate-800 bg-slate-950/60 px-4 py-3 md:col-span-2">
                <div>
                  <p className="text-xs font-semibold text-slate-200">
                    Disk Önbelleği Kullan (`cache-on-disk`)
                  </p>
                  <p className="text-[11px] text-slate-500">
                    Uzun durdurmalarda RAM yerine geçici disk alanı kullanır (düşük bellek tüketimi)
                  </p>
                </div>
                <input
                  type="checkbox"
                  checked={form.timeshiftDiskCache}
                  onChange={(e) => setForm({ ...form, timeshiftDiskCache: e.target.checked })}
                  className="h-4 w-4 accent-emerald-500"
                />
              </label>

              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  Catch-up Program Başı Ön Payı (Dakika)
                </label>
                <input
                  type="number"
                  min={0}
                  max={15}
                  value={form.catchupPreBufferMin}
                  onChange={(e) =>
                    setForm({ ...form, catchupPreBufferMin: Number(e.target.value) })
                  }
                  className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
                />
              </div>

              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  Catch-up Program Sonu Ek Payı (Dakika)
                </label>
                <input
                  type="number"
                  min={0}
                  max={30}
                  value={form.catchupPostBufferMin}
                  onChange={(e) =>
                    setForm({ ...form, catchupPostBufferMin: Number(e.target.value) })
                  }
                  className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
                />
              </div>
            </div>
          </section>

          {/* DVR Recording Folder & Parental PIN */}
          <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
            <h3 className="mb-4 flex items-center gap-2 text-sm font-bold text-amber-300">
              <Lock className="h-4 w-4" />
              Kayıt (DVR) Klasörü & Ebeveyn Kilidi (PIN)
            </h3>

            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  Canlı Yayın Kayıt Klasörü (REC)
                </label>
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={form.recordingDir ?? ''}
                    onChange={(e) =>
                      setForm({ ...form, recordingDir: e.target.value || null })
                    }
                    placeholder="Varsayılan: Videolar/FluxIPTV Kayıtlar"
                    className="flex-1 rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white placeholder-slate-500 outline-none focus:border-sky-500"
                  />
                  <button
                    type="button"
                    onClick={() => void pickRecordingDir()}
                    className="flex items-center gap-1 rounded-xl bg-slate-800 px-3 text-xs font-semibold text-slate-200 hover:bg-slate-700"
                  >
                    <FolderOpen className="h-3.5 w-3.5" />
                    Seç
                  </button>
                </div>
              </div>

              <div>
                <div className="mb-1.5 flex items-center justify-between">
                  <label className="text-xs font-medium text-slate-300">
                    Ebeveyn Kilidi PIN Kodu (4+ Hane, Boş = Kapalı)
                  </label>
                  {pinUnlocked && form.parentalPin && (
                    <button
                      type="button"
                      onClick={lockParentalPin}
                      className="text-[11px] font-semibold text-amber-400 hover:underline"
                    >
                      Şimdi Kilitle
                    </button>
                  )}
                </div>
                <input
                  type="password"
                  inputMode="numeric"
                  maxLength={8}
                  value={form.parentalPin ?? ''}
                  onChange={(e) =>
                    setForm({ ...form, parentalPin: e.target.value.trim() || null })
                  }
                  placeholder="Örn: 1234 (+18 / Adult kategorileri kilitler)"
                  className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 font-mono text-xs text-white placeholder-slate-500 outline-none focus:border-amber-500"
                />
              </div>
            </div>
          </section>

          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => void handleExportBackup()}
                className="flex items-center gap-1.5 rounded-xl bg-slate-800 px-4 py-2.5 text-xs font-semibold text-slate-200 hover:bg-slate-700"
              >
                <Download className="h-4 w-4 text-sky-400" />
                Yedek Dışa Aktar (.fluxbackup)
              </button>
              <button
                type="button"
                onClick={() => void handleImportBackup()}
                className="flex items-center gap-1.5 rounded-xl bg-slate-800 px-4 py-2.5 text-xs font-semibold text-slate-200 hover:bg-slate-700"
              >
                <Upload className="h-4 w-4 text-emerald-400" />
                Yedek İçe Aktar
              </button>
            </div>
            <button
              type="submit"
              className="flex items-center gap-2 rounded-xl bg-sky-500 px-6 py-2.5 text-xs font-bold text-slate-950 shadow-lg shadow-sky-500/20 hover:bg-sky-400"
            >
              <Save className="h-4 w-4" />
              Ayarları Kaydet
            </button>
          </div>
        </form>

        {/* Keyboard Shortcuts Reference */}
        <section className="mt-8 rounded-2xl border border-slate-800 bg-slate-900/50 p-6">
          <h3 className="mb-4 flex items-center gap-2 text-sm font-bold text-slate-200">
            <Keyboard className="h-4 w-4 text-sky-400" />
            Oynatıcı Klavye Kısayolları
          </h3>
          <div className="grid grid-cols-2 gap-3 text-xs sm:grid-cols-3">
            {[
              ['Ctrl + K', 'AI Akıllı Asistan & Keşif'],
              ['Space / K', 'Durdur / Başlat'],
              ['C', 'Hızlı Kanal Çekmecesi'],
              ['PageUp / PageDown', 'Sonraki / Önceki Kanal'],
              ['0–9', 'Kanal Numarasıyla Atla'],
              ['Backspace', 'Önceki Kanala Dön'],
              ['← / →', 'VOD: 10sn • Timeshift: 1dk'],
              ['Shift + ← / →', 'VOD: 1dk • Timeshift: 5dk'],
              ['L', 'Canlı Yayına Dön (Timeshift)'],
              ['E', 'Program Rehberi / EPG'],
              ['F', 'Tam Ekran Aç / Kapat'],
              ['↑ / ↓ / M', 'Ses Kontrolü / Sessiz'],
              ['I', 'Teknik Yayın Bilgisi'],
            ].map(([key, desc]) => (
              <div
                key={key}
                className="flex items-center justify-between rounded-xl bg-slate-950/70 px-3 py-2"
              >
                <span className="text-slate-400">{desc}</span>
                <kbd className="rounded bg-slate-800 px-2 py-0.5 font-mono text-[11px] font-bold text-sky-300">
                  {key}
                </kbd>
              </div>
            ))}
          </div>
        </section>

        {/* Cross-platform info */}
        <section className="mt-6 rounded-2xl border border-slate-800/80 bg-slate-900/30 p-5 text-xs text-slate-400">
          <div className="flex items-center gap-2 font-semibold text-slate-200">
            <ShieldCheck className="h-4 w-4 text-emerald-400" />
            Windows & Linux Gömülü `libmpv` Desteği
          </div>
          <p className="mt-1.5 leading-relaxed">
            Windows sürümünde <code className="text-sky-300">libmpv-2.dll</code> doğrudan{' '}
            <code className="text-sky-300">Flux IPTV Player.exe</code> içine, Linux AppImage
            sürümünde ise <code className="text-sky-300">libmpv</code> ve kodekleri doğrudan paket
            içine gömülüdür (`.deb` ve Arch paketlerinde sistem <code className="text-sky-300">libmpv</code>{' '}
            bağımlılığı otomatik kurulur). Donanım hızlandırmalı (D3D11VA / VA-API / NVDEC) MPEG-TS,
            HEVC, AV1 ve AC3 oynatma varsayılan olarak aktiftir.
          </p>
        </section>
      </div>
    </div>
  );
};
