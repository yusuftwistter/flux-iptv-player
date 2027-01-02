import React, { useEffect, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import { Clapperboard, Clock, Film, Loader2, Sparkles, Star, Users } from 'lucide-react';
import { api, isTauriRuntime } from '@/services/api';
import { useAppStore } from '@/store/useAppStore';
import type { AiMediaInsight } from '@/types/iptv';

interface Props {
  title: string;
  kind: 'vod' | 'series';
  year?: string | null;
  genre?: string | null;
  existingPlot?: string | null;
  rating?: string | null;
  director?: string | null;
  cast?: string | null;
  duration?: string | null;
}

export const AiMediaInsightCard: React.FC<Props> = ({
  title,
  kind,
  year,
  genre,
  existingPlot,
  rating,
  director,
  cast,
  duration,
}) => {
  const {
    activeProfileId,
    aiProvider,
    playAiRecommendation,
    setActiveTab,
    closeVodDetail,
    closeSeriesDetail,
  } = useAppStore(
    useShallow((s) => ({
      activeProfileId: s.activeProfileId,
      aiProvider: s.settings.aiProvider,
      playAiRecommendation: s.playAiRecommendation,
      setActiveTab: s.setActiveTab,
      closeVodDetail: s.closeVodDetail,
      closeSeriesDetail: s.closeSeriesDetail,
    })),
  );
  const [insight, setInsight] = useState<AiMediaInsight | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setInsight(null);
    setError(null);
    setLoading(false);
  }, [title, kind, year]);

  const handleAnalyze = async () => {
    if (!isTauriRuntime()) return;
    setLoading(true);
    setError(null);
    try {
      const data = await api.aiEnrichMedia({
        profileId: activeProfileId,
        title,
        kind,
        year,
        genre,
        existingPlot,
        rating,
        director,
        cast,
        duration,
      });
      setInsight(data);
    } catch (err) {
      setError(`AI analizi alınamadı: ${String(err)}`);
    } finally {
      setLoading(false);
    }
  };

  if (!insight && !loading) {
    return (
      <div className="mt-4">
        <button
          onClick={() => void handleAnalyze()}
          className="ai-pill-btn inline-flex items-center gap-2 rounded-xl px-3.5 py-2 text-xs font-semibold text-sky-100 transition"
        >
          <Sparkles className="h-3.5 w-3.5 text-sky-300" />
          AI Değerlendirmesi &amp; Benzer Yapımlar
        </button>
        {error && <p className="mt-2 text-xs text-rose-300">{error}</p>}
      </div>
    );
  }

  return (
    <div className="ai-glow-card mt-4 rounded-2xl p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="flex items-center gap-1.5 text-[11px] font-bold text-sky-300">
          <Sparkles className="h-3.5 w-3.5" />
          AI İzleme Analizi &amp; Katalog Keşfi
        </span>
        {insight && (
          <span className="rounded-md bg-slate-950/75 px-2 py-0.5 text-[10px] font-medium text-slate-300 ring-1 ring-white/10">
            {insight.engineLabel}
            {insight.cached ? ' • Önbellek' : ''}
          </span>
        )}
      </div>

      {loading ? (
        <div className="mt-3 flex items-center gap-2 text-xs text-slate-300">
          <Loader2 className="h-3.5 w-3.5 animate-spin text-sky-400" />
          Atmosfer, tempo ve kataloğunuzdaki benzer yapımlar analiz ediliyor...
        </div>
      ) : insight ? (
        <div className="mt-3 space-y-3">
          {/* Non-repetitive critical commentary */}
          <p className="text-xs leading-relaxed text-slate-100">{insight.summary}</p>

          {/* Mood & Pacing Tags */}
          {insight.moodTags.length > 0 && (
            <div className="flex flex-wrap gap-1.5">
              {insight.moodTags.map((tag) => (
                <span
                  key={tag}
                  className="rounded-lg bg-gradient-to-r from-sky-500/15 to-violet-500/20 px-2.5 py-0.5 text-[10px] font-semibold text-sky-200 ring-1 ring-sky-500/25"
                >
                  {tag}
                </span>
              ))}
            </div>
          )}

          {/* Structured 3-point Watch Profile */}
          <div className="grid grid-cols-1 gap-2 rounded-xl bg-slate-950/55 p-3 text-[11px] text-slate-300 ring-1 ring-white/5">
            <div className="flex items-start gap-2">
              <Users className="mt-0.5 h-3.5 w-3.5 shrink-0 text-sky-400" />
              <div>
                <span className="font-semibold text-white">Kimler sevmeli: </span>
                {insight.audience}
              </div>
            </div>
            {insight.watchMoment && (
              <div className="flex items-start gap-2">
                <Clock className="mt-0.5 h-3.5 w-3.5 shrink-0 text-violet-400" />
                <div>
                  <span className="font-semibold text-white">İzleme zamanı: </span>
                  {insight.watchMoment}
                </div>
              </div>
            )}
            <div className="flex items-start gap-2">
              <Star className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-400" />
              <div>
                <span className="font-semibold text-white">Öne çıkan yönü: </span>
                {insight.highlight}
              </div>
            </div>
          </div>

          {/* Clickable Similar Titles in User's Own Catalog */}
          {insight.similarItems && insight.similarItems.length > 0 && (
            <div>
              <p className="mb-2 text-[10px] font-bold uppercase tracking-wider text-slate-400">
                Kataloğunuzdaki Benzer Yapımlar ({insight.similarItems.length})
              </p>
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                {insight.similarItems.map((sim) => (
                  <button
                    key={`${sim.kind}-${sim.id}`}
                    onClick={() => void playAiRecommendation(sim)}
                    className="group flex items-center gap-2.5 rounded-xl border border-slate-800/90 bg-slate-950/70 p-2 text-left transition hover:border-sky-500/50 hover:bg-slate-900"
                  >
                    {sim.poster ? (
                      <img
                        src={sim.poster}
                        alt={sim.name}
                        loading="lazy"
                        className="h-11 w-8 shrink-0 rounded-md bg-slate-900 object-cover"
                      />
                    ) : (
                      <div className="flex h-11 w-8 shrink-0 items-center justify-center rounded-md bg-slate-900 text-slate-500">
                        {sim.kind === 'series' ? (
                          <Clapperboard className="h-3.5 w-3.5" />
                        ) : (
                          <Film className="h-3.5 w-3.5" />
                        )}
                      </div>
                    )}
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-[11px] font-semibold text-white group-hover:text-sky-300">
                        {sim.name}
                      </p>
                      <p className="mt-0.5 truncate text-[10px] text-sky-300/90">{sim.reason}</p>
                    </div>
                  </button>
                ))}
              </div>
            </div>
          )}

          {/* Subtle upgrade tip when using local engine */}
          {(!aiProvider || aiProvider === 'local') && (
            <div className="flex items-center justify-between border-t border-white/5 pt-2 text-[10px] text-slate-400">
              <span>Bu özet katalogdan hemen üretilir. Daha uzun eleştiri için Gemini veya Ollama bağlanabilir.</span>
              <button
                onClick={() => {
                  closeVodDetail();
                  closeSeriesDetail();
                  setActiveTab('settings');
                }}
                className="shrink-0 font-semibold text-sky-400 hover:text-sky-300"
              >
                AI Ayarları →
              </button>
            </div>
          )}
        </div>
      ) : null}
    </div>
  );
};
