import React, { useEffect, useRef, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import {
  ArrowRight,
  Clapperboard,
  Film,
  Loader2,
  Play,
  Search,
  Sparkles,
  Tv2,
  Wand2,
  X,
} from 'lucide-react';
import { api } from '@/services/api';
import { useAppStore } from '@/store/useAppStore';
import type { AiAssistantResponse, AiRecommendation, LocalLlmStatus } from '@/types/iptv';

const QUICK_PROMPTS = [
  'Şu an hangi spor kanallarında canlı maç var?',
  '2024 sonrası 7.5+ puanlı film öner',
  'Gerilim veya aksiyon ne izlesem?',
  'Yüksek puanlı sürükleyici dizi öner',
  'Çoklu ekranı aç',
];

export const AiCommandPalette: React.FC = () => {
  const {
    isAiPaletteOpen,
    setAiPaletteOpen,
    activeProfileId,
    settings,
    setActiveTab,
    playAiRecommendation,
    executeAiAction,
  } = useAppStore(
    useShallow((s) => ({
      isAiPaletteOpen: s.isAiPaletteOpen,
      setAiPaletteOpen: s.setAiPaletteOpen,
      activeProfileId: s.activeProfileId,
      settings: s.settings,
      setActiveTab: s.setActiveTab,
      playAiRecommendation: s.playAiRecommendation,
      executeAiAction: s.executeAiAction,
    })),
  );

  const [query, setQuery] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<AiAssistantResponse | null>(null);
  const [localStatus, setLocalStatus] = useState<LocalLlmStatus | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const localProvider = !settings.aiProvider || settings.aiProvider === 'local';

  useEffect(() => {
    if (isAiPaletteOpen) {
      setTimeout(() => inputRef.current?.focus(), 40);
    }
  }, [isAiPaletteOpen]);

  useEffect(() => {
    if (!isAiPaletteOpen || !localProvider) return;
    let cancelled = false;
    let timer: number | null = null;
    const poll = async (first: boolean) => {
      try {
        const status = first ? await api.localLlmPrepare() : await api.localLlmStatus();
        if (cancelled) return;
        setLocalStatus(status);
        // Only keep polling while downloading or warming up into memory.
        const stillBusy = status.downloading || (status.ready && !status.loaded);
        if (stillBusy) {
          timer = window.setTimeout(() => void poll(false), 1200);
        }
      } catch {
        if (!cancelled) setLocalStatus(null);
      }
    };
    void poll(true);
    return () => {
      cancelled = true;
      if (timer !== null) window.clearTimeout(timer);
    };
  }, [isAiPaletteOpen, localProvider]);

  useEffect(() => {
    if (!isAiPaletteOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setAiPaletteOpen(false);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [isAiPaletteOpen, setAiPaletteOpen]);

  if (!isAiPaletteOpen) return null;

  const submitQuery = async (text: string) => {
    const cleaned = text.trim();
    if (!cleaned) return;
    if (!activeProfileId) {
      setError('AI önerisi almak için önce bir IPTV profili ekleyin ve seçin.');
      return;
    }
    setQuery(cleaned);
    setLoading(true);
    setError(null);
    try {
      const resp = await api.aiAssistantQuery(activeProfileId, cleaned);
      setResult(resp);
      if (
        resp.action &&
        resp.action.actionType !== 'play_vod' &&
        resp.action.actionType !== 'open_series'
      ) {
        await executeAiAction(resp.action, resp.recommendations);
      }
    } catch (err) {
      setError(`AI isteği başarısız oldu: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  };

  const renderKindIcon = (kind: AiRecommendation['kind']) => {
    if (kind === 'live') return <Tv2 className="h-3.5 w-3.5 text-sky-400" />;
    if (kind === 'series') return <Clapperboard className="h-3.5 w-3.5 text-violet-400" />;
    return <Film className="h-3.5 w-3.5 text-indigo-400" />;
  };

  const providerLabel =
    settings.aiProvider === 'gemini'
      ? `Gemini (${settings.aiModel || 'gemini-2.5-flash'})`
      : settings.aiProvider === 'openai'
        ? `OpenAI (${settings.aiModel || 'gpt-4o-mini'})`
        : settings.aiProvider === 'openrouter'
          ? `OpenRouter (${settings.aiModel || 'auto'})`
          : settings.aiProvider === 'ollama'
            ? `Ollama Yerel (${settings.aiModel || 'llama3.2'})`
            : localStatus?.ready
              ? localStatus.modelLabel || 'Yerel Hafif Model'
              : 'Yerel Akıllı Motor';

  return (
    <div
      className="fixed inset-0 z-[70] flex items-start justify-center bg-black/75 px-4 pt-16"
      onClick={() => setAiPaletteOpen(false)}
    >
      <div
        className="ai-glow-card flex max-h-[82vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Top Input Bar */}
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void submitQuery(query);
          }}
          className="flex items-center gap-3 border-b border-slate-800/80 bg-slate-950/70 px-4 py-3.5"
        >
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-sky-500/25 to-violet-500/25 text-sky-300 ring-1 ring-sky-500/30">
            {loading ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <Sparkles className="h-4 w-4" />
            )}
          </div>
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Ne izlemek istersiniz? (Ör: 2024 sonrası yüksek puanlı gerilim filmi öner...)"
            className="flex-1 bg-transparent text-sm text-white placeholder-slate-400 outline-none"
          />
          {query && (
            <button
              type="button"
              onClick={() => {
                setQuery('');
                setResult(null);
                setError(null);
              }}
              className="rounded-lg p-1.5 text-slate-500 hover:bg-slate-800 hover:text-slate-200"
              title="Temizle"
            >
              <X className="h-4 w-4" />
            </button>
          )}
          <button
            type="submit"
            disabled={loading || !query.trim()}
            className="flex items-center gap-1.5 rounded-xl bg-gradient-to-r from-sky-500 to-violet-500 px-3.5 py-2 text-xs font-semibold text-white shadow-lg shadow-sky-500/20 transition hover:brightness-110 disabled:opacity-40"
          >
            Sor
            <ArrowRight className="h-3.5 w-3.5" />
          </button>
        </form>

        {/* Engine Status Strip */}
        <div className="flex items-center justify-between border-b border-slate-800/60 bg-slate-900/40 px-4 py-2 text-[11px] text-slate-400">
          <div className="flex items-center gap-2">
            <span className="inline-block h-2 w-2 rounded-full bg-emerald-400 shadow-sm shadow-emerald-400/70" />
            <span>
              Aktif Motor: <strong className="text-slate-200">{providerLabel}</strong>
            </span>
          </div>
          <button
            onClick={() => {
              setAiPaletteOpen(false);
              setActiveTab('settings');
            }}
            className="text-sky-400 hover:text-sky-300"
          >
            AI Ayarlarını Değiştir
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-4">
          {error && (
            <div className="mb-4 rounded-xl border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-xs text-rose-200">
              {error}
            </div>
          )}

          {!result && !loading && (
            <div>
              <div className="mb-2.5 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                <Wand2 className="h-3.5 w-3.5 text-sky-400" />
                Hızlı AI Komutları
              </div>
              <div className="flex flex-wrap gap-2">
                {QUICK_PROMPTS.map((p) => (
                  <button
                    key={p}
                    onClick={() => void submitQuery(p)}
                    className="rounded-xl border border-slate-700/80 bg-slate-900/70 px-3 py-2 text-left text-xs text-slate-200 transition hover:border-sky-500/50 hover:bg-sky-500/10 hover:text-white"
                  >
                    {p}
                  </button>
                ))}
              </div>
              <p className="mt-4 text-[11px] leading-relaxed text-slate-500">
                İpucu: Kendi IPTV kataloğunuzdaki canlı kanallar, aktif EPG yayınları, filmler ve
                diziler üzerinden gerçek öneriler üretilir. &quot;Sesi 60 yap&quot; veya &quot;TV
                rehberini aç&quot; gibi kontrol komutlarını da yazabilirsiniz.
              </p>
              {localProvider && localStatus && (
                <div className="mt-3 space-y-1.5">
                  <p className="text-[11px] leading-relaxed text-slate-400">{localStatus.message}</p>
                  {localStatus.downloading && (
                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
                      <div
                        className="h-full rounded-full bg-gradient-to-r from-sky-500 to-violet-500 transition-all duration-300"
                        style={{ width: `${Math.max(4, Math.round(localStatus.progress * 100))}%` }}
                      />
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

          {loading && (
            <div className="flex flex-col items-center justify-center py-10 text-center">
              <div className="mb-3 flex h-12 w-12 items-center justify-center rounded-2xl bg-gradient-to-br from-sky-500/20 to-violet-500/25 ring-1 ring-sky-500/30">
                <Sparkles className="h-6 w-6 animate-pulse text-sky-300" />
              </div>
              <p className="text-sm font-medium text-slate-200">
                Kataloğunuz analiz ediliyor...
              </p>
              <p className="mt-1 text-xs text-slate-500">{providerLabel}</p>
            </div>
          )}

          {result && !loading && (
            <div className="space-y-4">
              {/* Natural Reply */}
              <div className="rounded-xl border border-sky-500/25 bg-gradient-to-r from-sky-500/10 via-indigo-500/10 to-violet-500/10 p-3.5 text-sm leading-relaxed text-slate-100">
                <div className="mb-1 flex items-center gap-1.5 text-[11px] font-semibold text-sky-300">
                  <Sparkles className="h-3.5 w-3.5" />
                  {result.engineLabel}
                </div>
                {result.reply}
              </div>

              {/* Grounded Recommendations */}
              {result.recommendations.length > 0 && (
                <div className="space-y-2">
                  <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
                    Kataloğunuzdan Öneriler ({result.recommendations.length})
                  </div>
                  <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                    {result.recommendations.map((rec) => (
                      <button
                        key={`${rec.kind}-${rec.id}`}
                        onClick={() => void playAiRecommendation(rec)}
                        className="group flex items-center gap-3 rounded-xl border border-slate-800/90 bg-slate-900/75 p-2.5 text-left transition hover:border-sky-500/50 hover:bg-slate-900"
                      >
                        {rec.poster ? (
                          <img
                            src={rec.poster}
                            alt=""
                            loading="lazy"
                            className="h-14 w-12 shrink-0 rounded-lg bg-slate-950 object-cover"
                          />
                        ) : (
                          <div className="flex h-14 w-12 shrink-0 items-center justify-center rounded-lg bg-slate-950 text-slate-500">
                            {renderKindIcon(rec.kind)}
                          </div>
                        )}
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            {renderKindIcon(rec.kind)}
                            <span className="truncate text-xs font-semibold text-white group-hover:text-sky-300">
                              {rec.name}
                            </span>
                          </div>
                          {rec.subtitle && (
                            <p className="mt-0.5 truncate text-[11px] text-slate-400">
                              {rec.subtitle}
                            </p>
                          )}
                          <p className="mt-0.5 line-clamp-2 text-[11px] text-sky-300/90">
                            {rec.reason}
                          </p>
                          <div className="mt-1 flex items-center gap-1.5">
                            {rec.badge && (
                              <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[10px] font-medium text-slate-300">
                                {rec.badge}
                              </span>
                            )}
                            {rec.rating && (
                              <span className="text-[10px] font-semibold text-amber-400">
                                ★ {rec.rating}
                              </span>
                            )}
                            {rec.year && (
                              <span className="text-[10px] text-slate-500">{rec.year}</span>
                            )}
                          </div>
                        </div>
                        <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-sky-500/15 text-sky-400 transition group-hover:bg-sky-500 group-hover:text-slate-950">
                          <Play className="ml-0.5 h-3.5 w-3.5 fill-current" />
                        </div>
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}
        </div>

        {/* Footer Hints */}
        <div className="flex items-center justify-between border-t border-slate-800/80 bg-slate-950/60 px-4 py-2 text-[11px] text-slate-500">
          <div className="flex items-center gap-3">
            <span className="flex items-center gap-1">
              <Search className="h-3 w-3" /> Enter: Sor
            </span>
            <span>ESC: Kapat</span>
          </div>
          <span>Kısayol: Ctrl + K</span>
        </div>
      </div>
    </div>
  );
};
