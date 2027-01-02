import React, { useMemo } from 'react';
import { useShallow } from 'zustand/react/shallow';
import {
  Clapperboard,
  Film,
  History,
  Loader2,
  Play,
  RefreshCw,
  RotateCcw,
  Sparkles,
  Trash2,
  Tv2,
  X,
} from 'lucide-react';
import { useAppStore } from '@/store/useAppStore';
import { formatDuration } from '@/utils/format';
import logoImg from '@/assets/logo.png';

export const HomePage: React.FC = () => {
  const {
    profiles,
    activeProfileId,
    profileStats,
    channels,
    continueWatching,
    playFromWatchProgress,
    removeContinueWatching,
    playLiveChannel,
    setActiveTab,
    setLiveOnlyCatchup,
    setSelectedLiveCategory,
    setAiPaletteOpen,
    aiHighlights,
    loadingAiHighlights,
    loadAiHighlights,
    clearAiHighlights,
    playAiRecommendation,
  } = useAppStore(
    useShallow((s) => ({
      profiles: s.profiles,
      activeProfileId: s.activeProfileId,
      profileStats: s.profileStats,
      channels: s.channels,
      continueWatching: s.continueWatching,
      playFromWatchProgress: s.playFromWatchProgress,
      removeContinueWatching: s.removeContinueWatching,
      playLiveChannel: s.playLiveChannel,
      setActiveTab: s.setActiveTab,
      setLiveOnlyCatchup: s.setLiveOnlyCatchup,
      setSelectedLiveCategory: s.setSelectedLiveCategory,
      setAiPaletteOpen: s.setAiPaletteOpen,
      aiHighlights: s.aiHighlights,
      loadingAiHighlights: s.loadingAiHighlights,
      loadAiHighlights: s.loadAiHighlights,
      clearAiHighlights: s.clearAiHighlights,
      playAiRecommendation: s.playAiRecommendation,
    })),
  );

  const activeProfile = useMemo(
    () => profiles.find((p) => p.id === activeProfileId),
    [profiles, activeProfileId],
  );
  const catchupChannels = useMemo(
    () => channels.filter((c) => c.tvArchive || c.catchupDays > 0 || c.catchupType),
    [channels],
  );
  const vodContinue = useMemo(() => {
    const seen = new Set<string>();
    const result = [];
    for (const w of continueWatching) {
      if (w.itemType !== 'vod' && w.itemType !== 'episode') continue;
      const key = w.streamUrl || `${w.itemType}:${w.itemId}`;
      if (seen.has(key)) continue;
      seen.add(key);
      result.push(w);
    }
    return result;
  }, [continueWatching]);
  const recentChannels = useMemo(
    () => continueWatching.filter((w) => w.itemType === 'live'),
    [continueWatching],
  );

  if (!activeProfile) {
    return (
      <div className="flex h-full flex-col items-center justify-center p-10 text-center">
        <img
          src={logoImg}
          alt="Flux IPTV Player"
          className="mb-5 h-20 w-20 rounded-2xl object-cover shadow-2xl shadow-sky-500/25"
        />
        <h2 className="text-2xl font-bold text-white">Flux IPTV Player&apos;a Hoş Geldiniz</h2>
        <p className="mt-2 max-w-md text-sm text-slate-400">
          Xtream Codes hesabınızı veya M3U / M3U8 oynatma listenizi ekleyerek geri sarılabilir
          canlı TV, EPG, Film ve Dizi deneyimine hemen başlayın.
        </p>
        <button
          onClick={() => setActiveTab('profiles')}
          className="mt-6 rounded-xl bg-sky-500 px-6 py-2.5 text-sm font-semibold text-slate-950 shadow-lg shadow-sky-500/25 transition hover:bg-sky-400"
        >
          Profil & Kaynak Ekle
        </button>
      </div>
    );
  }

  return (
    <div className="h-full overflow-y-auto p-6 lg:p-8">
      {/* Header & Quick Stats */}
      <div className="mb-8 flex flex-wrap items-end justify-between gap-4">
        <div>
          <p className="text-xs font-semibold uppercase tracking-wider text-sky-400">
            {activeProfile.name}
          </p>
          <h2 className="mt-1 text-2xl font-bold tracking-tight text-white">Genel Bakış</h2>
        </div>

        <div className="flex flex-wrap gap-3">
          <StatChip
            icon={<Tv2 className="h-4 w-4 text-sky-400" />}
            label="Canlı Kanal"
            value={profileStats.liveCount}
            onClick={() => {
              setLiveOnlyCatchup(false);
              setActiveTab('live');
            }}
          />
          <StatChip
            icon={<RotateCcw className="h-4 w-4 text-emerald-400" />}
            label="Timeshift"
            value={profileStats.timeshiftCount}
            onClick={() => {
              setSelectedLiveCategory('ALL');
              setLiveOnlyCatchup(true);
              setActiveTab('live');
            }}
          />
          <StatChip
            icon={<Film className="h-4 w-4 text-indigo-400" />}
            label="Film (VOD)"
            value={profileStats.vodCount}
            onClick={() => setActiveTab('vod')}
          />
          <StatChip
            icon={<Clapperboard className="h-4 w-4 text-purple-400" />}
            label="Dizi"
            value={profileStats.seriesCount}
            onClick={() => setActiveTab('series')}
          />
        </div>
      </div>

      {/* AI Discovery & Daily Highlights Bar */}
      <section className="ai-glow-card mb-8 rounded-2xl p-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <div className="flex items-center gap-2">
              <Sparkles className="h-4 w-4 text-sky-300" />
              <h3 className="text-sm font-bold text-white">AI Akıllı Keşif &amp; Günün Seçkisi</h3>
              {aiHighlights && (
                <span className="rounded-md bg-slate-950/70 px-2 py-0.5 text-[10px] font-medium text-sky-300 ring-1 ring-sky-500/20">
                  {aiHighlights.engineLabel}
                </span>
              )}
            </div>
            <p className="mt-1 text-xs text-slate-400">
              {aiHighlights
                ? aiHighlights.headline
                : 'Kataloğunuzdaki canlı yayın, film ve dizilerden yapay zeka ile anında kişiselleştirilmiş öneriler alın.'}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              onClick={() => setAiPaletteOpen(true)}
              className="ai-pill-btn flex items-center gap-2 rounded-xl px-3.5 py-2 text-xs font-semibold text-sky-100 transition"
            >
              <Sparkles className="h-3.5 w-3.5 text-sky-300" />
              Ne İzlesem? (Ctrl+K)
            </button>
            <button
              onClick={() => void loadAiHighlights(Boolean(aiHighlights))}
              disabled={loadingAiHighlights}
              className="flex items-center gap-1.5 rounded-xl bg-slate-900/90 px-3.5 py-2 text-xs font-semibold text-slate-200 ring-1 ring-slate-700/80 transition hover:bg-slate-800 disabled:opacity-50"
            >
              {loadingAiHighlights ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin text-sky-400" />
              ) : (
                <RefreshCw className="h-3.5 w-3.5 text-sky-400" />
              )}
              {aiHighlights ? 'Yeni Öneriler' : 'Günün Seçkisini Üret'}
            </button>
            {aiHighlights && (
              <button
                onClick={clearAiHighlights}
                className="flex items-center gap-1 rounded-xl bg-slate-900/80 px-3 py-2 text-xs font-semibold text-slate-400 ring-1 ring-slate-800 transition hover:bg-rose-500/15 hover:text-rose-300 hover:ring-rose-500/30"
                title="Önerileri kapat"
              >
                <X className="h-3.5 w-3.5" />
                Kapat
              </button>
            )}
          </div>
        </div>

        {aiHighlights && aiHighlights.items.length > 0 && (
          <div className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-5">
            {aiHighlights.items.map((item) => (
              <button
                key={`${item.kind}-${item.id}`}
                onClick={() => void playAiRecommendation(item)}
                className="group flex items-center gap-3 rounded-xl border border-slate-800/80 bg-slate-950/65 p-2.5 text-left transition hover:border-sky-500/50 hover:bg-slate-900/90"
              >
                {item.poster ? (
                  <img
                    src={item.poster}
                    alt={item.name}
                    loading="lazy"
                    className="h-14 w-10 shrink-0 rounded-lg bg-slate-900 object-cover"
                  />
                ) : (
                  <div className="flex h-14 w-10 shrink-0 items-center justify-center rounded-lg bg-slate-900 text-slate-500">
                    {item.kind === 'live' ? (
                      <Tv2 className="h-4 w-4 text-sky-400" />
                    ) : item.kind === 'series' ? (
                      <Clapperboard className="h-4 w-4 text-violet-400" />
                    ) : (
                      <Film className="h-4 w-4 text-indigo-400" />
                    )}
                  </div>
                )}
                <div className="min-w-0 flex-1">
                  <p className="truncate text-xs font-semibold text-white group-hover:text-sky-300">
                    {item.name}
                  </p>
                  <p className="mt-0.5 line-clamp-1 text-[10px] text-slate-400">{item.reason}</p>
                  <div className="mt-1 flex items-center gap-1.5">
                    {item.badge && (
                      <span className="rounded bg-sky-500/15 px-1.5 py-0.5 text-[9px] font-semibold text-sky-300">
                        {item.badge}
                      </span>
                    )}
                    {item.rating && Number(item.rating) > 0 && (
                      <span className="text-[10px] font-bold text-amber-400">★ {item.rating}</span>
                    )}
                  </div>
                </div>
              </button>
            ))}
          </div>
        )}
      </section>

      {/* Continue Watching (VOD & Series Episodes) */}
      <section className="mb-8">
        <div className="mb-3 flex items-center justify-between">
          <h3 className="flex items-center gap-2 text-base font-semibold text-white">
            <History className="h-4 w-4 text-sky-400" />
            İzlemeye Devam Et
          </h3>
        </div>
        {vodContinue.length === 0 ? (
          <div className="rounded-2xl border border-slate-800/80 bg-slate-900/40 p-6 text-xs text-slate-400">
            Henüz yarıda bırakılmış film veya dizi bölümü yok. Bir VOD içeriği izlemeye
            başladığınızda kaldığınız saniye otomatik olarak buraya kaydedilir.
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
            {vodContinue.map((wp) => {
              const pct =
                wp.durationSec > 0
                  ? Math.min(100, Math.round((wp.positionSec / wp.durationSec) * 100))
                  : 0;
              return (
                <div
                  key={wp.id}
                  className="group relative overflow-hidden rounded-2xl border border-slate-800 bg-slate-900/70 transition hover:border-sky-500/50"
                >
                  <button
                    onClick={() => void playFromWatchProgress(wp)}
                    className="block w-full text-left"
                  >
                    <div className="relative h-36 w-full overflow-hidden bg-slate-950">
                      {wp.poster ? (
                        <img
                          src={wp.poster}
                          alt={wp.title}
                          className="h-full w-full object-cover opacity-80 transition duration-300 group-hover:scale-105 group-hover:opacity-100"
                        />
                      ) : (
                        <div className="flex h-full items-center justify-center text-slate-700">
                          <Film className="h-10 w-10" />
                        </div>
                      )}
                      <div className="absolute inset-0 bg-gradient-to-t from-slate-950 via-transparent to-transparent" />
                      <div className="absolute inset-0 flex items-center justify-center opacity-0 transition group-hover:opacity-100">
                        <span className="flex h-12 w-12 items-center justify-center rounded-full bg-sky-500 text-slate-950 shadow-xl">
                          <Play className="ml-0.5 h-5 w-5 fill-current" />
                        </span>
                      </div>
                      <span className="absolute bottom-2 right-2 rounded bg-black/75 px-1.5 py-0.5 font-mono text-[10px] text-slate-200">
                        {formatDuration(wp.positionSec)}
                        {wp.durationSec > 0 ? ` / ${formatDuration(wp.durationSec)}` : ''}
                      </span>
                    </div>
                    <div className="h-1 w-full bg-slate-800">
                      <div className="h-full bg-sky-400" style={{ width: `${pct}%` }} />
                    </div>
                    <div className="p-3">
                      <p className="truncate text-sm font-semibold text-slate-100">{wp.title}</p>
                      {wp.subtitle && (
                        <p className="mt-0.5 truncate text-xs text-slate-400">{wp.subtitle}</p>
                      )}
                    </div>
                  </button>
                  <button
                    onClick={() => void removeContinueWatching(wp.id)}
                    className="absolute right-2 top-2 rounded-lg bg-slate-950/80 p-1.5 text-slate-400 opacity-0 transition hover:text-rose-400 group-hover:opacity-100"
                    title="Listeden Kaldır"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Recent Live Channels */}
      {recentChannels.length > 0 && (
        <section className="mb-8">
          <h3 className="mb-3 flex items-center gap-2 text-base font-semibold text-white">
            <Tv2 className="h-4 w-4 text-rose-400" />
            Son İzlenen Kanallar
          </h3>
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
            {recentChannels.slice(0, 10).map((wp) => (
              <button
                key={wp.id}
                onClick={() => void playFromWatchProgress(wp)}
                className="flex items-center gap-3 rounded-xl border border-slate-800 bg-slate-900/70 p-3 text-left transition hover:border-sky-500/50 hover:bg-slate-800/80"
              >
                <div className="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-slate-950">
                  {wp.poster ? (
                    <img src={wp.poster} alt={wp.title} className="h-full w-full object-contain p-1" />
                  ) : (
                    <Tv2 className="h-5 w-5 text-slate-600" />
                  )}
                </div>
                <div className="min-w-0">
                  <p className="truncate text-xs font-semibold text-slate-100">{wp.title}</p>
                  <p className="truncate text-[11px] text-slate-400">{wp.subtitle || 'Canlı TV'}</p>
                </div>
              </button>
            ))}
          </div>
        </section>
      )}

      {/* Catch-up Featured Channels */}
      {catchupChannels.length > 0 && (
        <section>
          <div className="mb-3 flex items-center justify-between">
            <h3 className="flex items-center gap-2 text-base font-semibold text-white">
              <RotateCcw className="h-4 w-4 text-emerald-400" />
              Timeshift & Tekrar İzlenebilir Kanallar
            </h3>
            <button
              onClick={() => {
                setSelectedLiveCategory('ALL');
                setLiveOnlyCatchup(true);
                setActiveTab('live');
              }}
              className="text-xs font-semibold text-sky-400 hover:underline"
            >
              Tümünü Gör ({catchupChannels.length})
            </button>
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
            {catchupChannels.slice(0, 8).map((ch) => (
              <button
                key={ch.id}
                onClick={() => void playLiveChannel(ch)}
                className="flex items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-900/70 p-3.5 text-left transition hover:border-emerald-500/50 hover:bg-slate-800/80"
              >
                <div className="flex min-w-0 items-center gap-3">
                  <div className="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-slate-950">
                    {ch.logo ? (
                      <img src={ch.logo} alt={ch.name} className="h-full w-full object-contain p-1" />
                    ) : (
                      <Tv2 className="h-5 w-5 text-slate-600" />
                    )}
                  </div>
                  <div className="min-w-0">
                    <p className="truncate text-xs font-semibold text-white">{ch.name}</p>
                    <p className="truncate text-[11px] text-slate-400">
                      {ch.currentProgram?.title || 'Canlı Yayın'}
                    </p>
                  </div>
                </div>
                <span className="shrink-0 rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-bold text-emerald-300 ring-1 ring-emerald-500/30">
                  ↺ {ch.catchupDays || 7}G
                </span>
              </button>
            ))}
          </div>
        </section>
      )}
    </div>
  );
};

const StatChip: React.FC<{
  icon: React.ReactNode;
  label: string;
  value: number;
  onClick: () => void;
}> = ({ icon, label, value, onClick }) => (
  <button
    onClick={onClick}
    className="flex items-center gap-3 rounded-xl border border-slate-800 bg-slate-900/70 px-4 py-2.5 text-left transition hover:border-slate-700 hover:bg-slate-800/80"
  >
    {icon}
    <div>
      <p className="text-base font-bold leading-none text-white">{value.toLocaleString('tr-TR')}</p>
      <p className="mt-1 text-[11px] text-slate-400">{label}</p>
    </div>
  </button>
);
