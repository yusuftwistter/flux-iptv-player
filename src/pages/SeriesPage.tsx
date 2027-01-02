import React, { useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import { ArrowLeft, CheckCircle2, Clapperboard, Play, RotateCcw, Search, Star } from 'lucide-react';
import { useAppStore } from '@/store/useAppStore';
import { formatDuration } from '@/utils/format';
import { TrailerModal } from '@/components/common/TrailerModal';
import { AiMediaInsightCard } from '@/components/ai/AiMediaInsightCard';
import type { SortOrder } from '@/types/iptv';

function seasonEpisodeCode(seasonNum: number, episodeNum: number) {
  return `S${String(seasonNum).padStart(2, '0')}E${String(episodeNum).padStart(2, '0')}`;
}

export const SeriesPage: React.FC = () => {
  const {
    seriesCategories,
    selectedSeriesCategory,
    setSelectedSeriesCategory,
    seriesSearch,
    setSeriesSearch,
    seriesOnlyFavorites,
    setSeriesOnlyFavorites,
    seriesSort,
    setSeriesSort,
    seriesHasMore,
    loadSeriesItems,
    seriesItems,
    selectedSeriesDetail,
    loadingSeriesDetail,
    openSeriesDetail,
    closeSeriesDetail,
    playEpisode,
    toggleFavorite,
    toggleWatched,
    settings,
  } = useAppStore(
    useShallow((s) => ({
      seriesCategories: s.seriesCategories,
      selectedSeriesCategory: s.selectedSeriesCategory,
      setSelectedSeriesCategory: s.setSelectedSeriesCategory,
      seriesSearch: s.seriesSearch,
      setSeriesSearch: s.setSeriesSearch,
      seriesOnlyFavorites: s.seriesOnlyFavorites,
      setSeriesOnlyFavorites: s.setSeriesOnlyFavorites,
      seriesSort: s.seriesSort,
      setSeriesSort: s.setSeriesSort,
      seriesHasMore: s.seriesHasMore,
      loadSeriesItems: s.loadSeriesItems,
      seriesItems: s.seriesItems,
      selectedSeriesDetail: s.selectedSeriesDetail,
      loadingSeriesDetail: s.loadingSeriesDetail,
      openSeriesDetail: s.openSeriesDetail,
      closeSeriesDetail: s.closeSeriesDetail,
      playEpisode: s.playEpisode,
      toggleFavorite: s.toggleFavorite,
      toggleWatched: s.toggleWatched,
      settings: s.settings,
    })),
  );

  const [activeSeasonNum, setActiveSeasonNum] = useState<number | null>(null);
  const [trailerOpen, setTrailerOpen] = useState(false);

  // Full Series Detail View
  if (selectedSeriesDetail || loadingSeriesDetail) {
    const detail = selectedSeriesDetail;
    const seasons = detail?.seasons ?? [];
    const currentSeason =
      seasons.find((s) => s.seasonNumber === activeSeasonNum) ?? seasons[0] ?? null;
    const orderedEpisodes = seasons
      .slice()
      .sort((a, b) => a.seasonNumber - b.seasonNumber)
      .flatMap((season) => {
        const episodes = season.episodes
          .slice()
          .sort((a, b) => a.episodeNum - b.episodeNum);
        return episodes.map((episode, index) => ({
          episode,
          nextEpisode: episodes[index + 1] ?? null,
        }));
      });
    const continueTarget = (() => {
      if (!detail) return null;
      const candidates = orderedEpisodes.filter(
        (item) => item.episode.progressSec && item.episode.progressSec > 10,
      );
      if (candidates.length === 0) return null;
      const label = detail.series.continueLabel ?? '';
      return (
        candidates.find(
          (item) =>
            item.episode.title === label ||
            (label.length > 0 && label.includes(item.episode.title)),
        ) ?? candidates[0]
      );
    })();
    const firstEpisode = orderedEpisodes[0] ?? null;
    const nextUnwatched =
      orderedEpisodes.find((item) => !item.episode.isWatched) ?? firstEpisode;
    const seriesStarted =
      Boolean(continueTarget) || orderedEpisodes.some((item) => item.episode.isWatched);
    const startTarget = continueTarget ?? nextUnwatched;

    return (
      <div className="flex h-full flex-col overflow-hidden bg-[#080c15]">
        <div className="flex items-center gap-3 border-b border-slate-800/80 px-6 py-4">
          <button
            onClick={() => {
              setActiveSeasonNum(null);
              closeSeriesDetail();
            }}
            className="flex items-center gap-1.5 rounded-xl bg-slate-900 px-3 py-2 text-xs font-semibold text-slate-200 ring-1 ring-slate-800 hover:bg-slate-800"
          >
            <ArrowLeft className="h-4 w-4" />
            Dizilere Dön
          </button>
          {detail && <h2 className="text-lg font-bold text-white">{detail.series.name}</h2>}
        </div>

        {loadingSeriesDetail || !detail ? (
          <div className="flex flex-1 items-center justify-center text-sm text-slate-400">
            Dizi sezon ve bölümleri yükleniyor...
          </div>
        ) : (
          <div className="flex-1 overflow-y-auto p-6">
            {/* Hero Header with Dynamic Ambient Glow */}
            <div className="relative mb-6 flex flex-col gap-6 overflow-hidden rounded-2xl border border-slate-800 bg-slate-900/60 p-5 md:flex-row">
              {settings.ambientGlow !== false && (detail.backdrop || detail.series.poster) && (
                <div
                  className="pointer-events-none absolute inset-0 opacity-15 blur-xl"
                  style={{
                    backgroundImage: `url(${detail.backdrop || detail.series.poster})`,
                    backgroundSize: 'cover',
                    backgroundPosition: 'center',
                  }}
                />
              )}
              {detail.series.poster && (
                <div className="relative z-10 h-56 w-40 shrink-0 overflow-hidden rounded-xl shadow-lg">
                  <img
                    src={detail.series.poster}
                    alt={detail.series.name}
                    className="h-full w-full object-cover"
                  />
                  {continueTarget && (
                    <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/90 to-transparent p-2">
                      <div className="text-[10px] font-semibold text-sky-300">
                        Devam Et · {seasonEpisodeCode(continueTarget.episode.seasonNum, continueTarget.episode.episodeNum)}
                      </div>
                      <div className="text-[10px] text-slate-200">
                        {continueTarget.episode.seasonNum}. Sezon {continueTarget.episode.episodeNum}. Bölüm · {formatDuration(continueTarget.episode.progressSec!)}
                      </div>
                      <div className="mt-1 h-1 overflow-hidden rounded-full bg-white/20">
                        <div
                          className="h-full bg-sky-400"
                          style={{
                            width: `${
                              continueTarget.episode.totalDurationSec &&
                              continueTarget.episode.totalDurationSec > 0
                                ? Math.min(
                                    100,
                                    Math.round(
                                      (continueTarget.episode.progressSec! /
                                        continueTarget.episode.totalDurationSec) *
                                        100,
                                    ),
                                  )
                                : 25
                            }%`,
                          }}
                        />
                      </div>
                    </div>
                  )}
                </div>
              )}
              <div className="relative z-10 flex-1">
                <div className="flex flex-wrap items-center gap-2 text-xs text-slate-400">
                  {detail.series.rating && Number(detail.series.rating) > 0 && (
                    <span className="rounded bg-amber-500/20 px-2 py-0.5 font-bold text-amber-300">
                      ★ {detail.series.rating}
                    </span>
                  )}
                  {detail.series.year && <span>{detail.series.year}</span>}
                  {detail.series.genre && <span>• {detail.series.genre}</span>}
                </div>
                <h1 className="mt-2 text-2xl font-bold text-white">{detail.series.name}</h1>
                {detail.series.plot && (
                  <p className="mt-2 max-w-3xl text-xs leading-relaxed text-slate-300">
                    {detail.series.plot}
                  </p>
                )}
                {detail.series.cast && (
                  <p className="mt-3 text-xs text-slate-400">
                    <span className="font-semibold text-slate-200">Oyuncular:</span>{' '}
                    {detail.series.cast}
                  </p>
                )}
                <div className="mt-4 flex flex-wrap items-center gap-2">
                  {startTarget && (
                    <button
                      onClick={() =>
                        void playEpisode(
                          detail.series,
                          startTarget.episode,
                          startTarget.nextEpisode,
                          continueTarget ? continueTarget.episode.progressSec ?? undefined : 0,
                        )
                      }
                      className="inline-flex items-center gap-2 rounded-xl bg-purple-500 px-4 py-2 text-xs font-bold text-white shadow-lg shadow-purple-500/25 transition hover:bg-purple-400"
                    >
                      <Play className="h-4 w-4 fill-current" />
                      {continueTarget
                        ? `Devam Et · ${continueTarget.episode.seasonNum}. Sezon ${continueTarget.episode.episodeNum}. Bölüm (${formatDuration(continueTarget.episode.progressSec!)})`
                        : seriesStarted
                          ? `Devam Et · ${startTarget.episode.seasonNum}. Sezon ${startTarget.episode.episodeNum}. Bölüm`
                          : `Başlat · ${startTarget.episode.seasonNum}. Sezon ${startTarget.episode.episodeNum}. Bölüm`}
                    </button>
                  )}
                  {continueTarget && (
                    <button
                      onClick={() =>
                        void playEpisode(
                          detail.series,
                          continueTarget.episode,
                          continueTarget.nextEpisode,
                          0,
                        )
                      }
                      className="inline-flex items-center gap-2 rounded-xl bg-slate-800 px-4 py-2 text-xs font-semibold text-slate-200 ring-1 ring-slate-700 transition hover:bg-slate-700"
                    >
                      <RotateCcw className="h-4 w-4" />
                      Baştan Başla
                    </button>
                  )}
                  {detail.youtubeTrailer && (
                    <button
                      onClick={() => setTrailerOpen(true)}
                      className="inline-flex items-center gap-2 rounded-xl bg-rose-600/20 px-4 py-2 text-xs font-bold text-rose-300 ring-1 ring-rose-500/40 transition hover:bg-rose-600 hover:text-white"
                    >
                      <Clapperboard className="h-4 w-4" />
                      Fragmanı İzle
                    </button>
                  )}
                </div>

                <AiMediaInsightCard
                  title={detail.series.name}
                  kind="series"
                  year={detail.series.year}
                  genre={detail.series.genre}
                  existingPlot={detail.series.plot}
                  rating={detail.series.rating}
                  director={detail.series.director}
                  cast={detail.series.cast}
                />
              </div>
            </div>

            {/* Season Pills */}
            {seasons.length > 0 && (
              <div className="mb-4 flex flex-wrap gap-2">
                {seasons.map((s) => (
                  <button
                    key={s.seasonNumber}
                    onClick={() => setActiveSeasonNum(s.seasonNumber)}
                    className={`rounded-xl px-4 py-2 text-xs font-semibold transition ${
                      currentSeason?.seasonNumber === s.seasonNumber
                        ? 'bg-purple-500 text-white shadow-lg shadow-purple-500/25'
                        : 'bg-slate-900 text-slate-300 ring-1 ring-slate-800 hover:bg-slate-800'
                    }`}
                  >
                    {s.name} ({s.episodes.length})
                  </button>
                ))}
              </div>
            )}

            {/* Episodes Grid */}
            {currentSeason ? (
              <div className="space-y-2.5">
                {currentSeason.episodes.map((ep, idx) => {
                  const nextEp = currentSeason.episodes[idx + 1] ?? null;
                  const hasProg = Boolean(ep.progressSec && ep.progressSec > 10);
                  const pct =
                    hasProg && ep.totalDurationSec && ep.totalDurationSec > 0
                      ? Math.min(100, Math.round((ep.progressSec! / ep.totalDurationSec) * 100))
                      : 0;

                  return (
                    <div
                      key={ep.id}
                      onClick={() => void playEpisode(detail.series, ep, nextEp)}
                      className="group flex cursor-pointer items-center gap-4 rounded-2xl border border-slate-800/80 bg-slate-900/50 p-3 transition hover:border-purple-500/50 hover:bg-slate-800/70"
                    >
                      <div className="relative h-20 w-36 shrink-0 overflow-hidden rounded-xl bg-slate-950">
                        {ep.thumbnail ? (
                          <img
                            src={ep.thumbnail}
                            alt={ep.title}
                            loading="lazy"
                            decoding="async"
                            className="h-full w-full object-cover object-top opacity-80 group-hover:opacity-100"
                          />
                        ) : (
                          <div className="flex h-full items-center justify-center text-slate-700">
                            <Clapperboard className="h-6 w-6" />
                          </div>
                        )}
                        <div className="absolute inset-0 flex items-center justify-center bg-black/30 opacity-0 transition group-hover:opacity-100">
                          <span className="flex h-9 w-9 items-center justify-center rounded-full bg-purple-500 text-white">
                            <Play className="ml-0.5 h-4 w-4 fill-current" />
                          </span>
                        </div>
                        {hasProg && (
                          <div className="absolute inset-x-0 bottom-0 h-1 bg-white/20">
                            <div className="h-full bg-sky-400" style={{ width: `${pct || 25}%` }} />
                          </div>
                        )}
                      </div>

                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="rounded bg-purple-500/20 px-1.5 py-0.5 font-mono text-[10px] font-bold text-purple-300">
                            S{String(ep.seasonNum).padStart(2, '0')}E
                            {String(ep.episodeNum).padStart(2, '0')}
                          </span>
                          <p className="truncate text-sm font-semibold text-white">{ep.title}</p>
                          {ep.isWatched && (
                            <span className="inline-flex shrink-0 items-center gap-1 rounded bg-emerald-500/20 px-1.5 py-0.5 text-[10px] font-bold text-emerald-300">
                              <CheckCircle2 className="h-3 w-3" /> İzlendi
                            </span>
                          )}
                        </div>
                        {ep.plot && (
                          <p className="mt-1 line-clamp-2 text-xs text-slate-400">{ep.plot}</p>
                        )}
                        <div className="mt-1.5 flex items-center gap-3 text-[11px] text-slate-500">
                          {ep.duration && <span>{ep.duration}</span>}
                          {hasProg && (
                            <span className="font-semibold text-sky-400">
                              Kaldığı yer: {formatDuration(ep.progressSec!)}
                            </span>
                          )}
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-2">
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            void toggleWatched('episode', ep.id);
                          }}
                          className={`rounded-xl p-2 transition ${
                            ep.isWatched
                              ? 'bg-emerald-500/20 text-emerald-300'
                              : 'bg-slate-800 text-slate-400 hover:text-white'
                          }`}
                          title={ep.isWatched ? 'İzlendi işaretini kaldır' : 'İzlendi işaretle'}
                        >
                          <CheckCircle2 className="h-4 w-4" />
                        </button>
                        <button className="rounded-xl bg-purple-500/20 px-4 py-2 text-xs font-semibold text-purple-200 ring-1 ring-purple-500/30 group-hover:bg-purple-500 group-hover:text-white">
                          {hasProg ? 'Devam Et' : 'İzle'}
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            ) : (
              <div className="py-12 text-center text-sm text-slate-500">
                Bu dizi için bölüm listesi bulunamadı.
              </div>
            )}
          </div>
        )}

        {trailerOpen && detail?.youtubeTrailer && (
          <TrailerModal
            title={detail.series.name}
            trailerRaw={detail.youtubeTrailer}
            onClose={() => setTrailerOpen(false)}
          />
        )}
      </div>
    );
  }

  return (
    <div className="flex h-full overflow-hidden">
      {/* Categories */}
      <div className="flex w-56 shrink-0 flex-col border-r border-slate-800/80 bg-[#0a0e17]">
        <div className="border-b border-slate-800/80 px-4 py-3.5">
          <h3 className="text-xs font-bold uppercase tracking-wider text-slate-400">
            Dizi Kategorileri
          </h3>
        </div>
        <div className="flex-1 space-y-0.5 overflow-y-auto p-2">
          <button
            onClick={() => setSelectedSeriesCategory('ALL')}
            className={`w-full rounded-lg px-3 py-2 text-left text-xs font-medium ${
              selectedSeriesCategory === 'ALL'
                ? 'bg-purple-500/20 text-purple-300 ring-1 ring-purple-500/30'
                : 'text-slate-300 hover:bg-slate-800/60'
            }`}
          >
            Tüm Diziler
          </button>
          {seriesCategories.map((cat) => (
            <button
              key={cat.id}
              onClick={() => setSelectedSeriesCategory(cat.categoryId)}
              className={`flex w-full items-center justify-between gap-2 rounded-lg px-3 py-2 text-left text-xs font-medium ${
                selectedSeriesCategory === cat.categoryId
                  ? 'bg-purple-500/20 text-purple-300 ring-1 ring-purple-500/30'
                  : 'text-slate-400 hover:bg-slate-800/60 hover:text-slate-200'
              }`}
            >
              <span className="truncate">{cat.name}</span>
              <span className="shrink-0 font-mono text-[10px] text-slate-500">
                {cat.itemCount}
              </span>
            </button>
          ))}
        </div>
      </div>

      {/* Grid */}
      <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
        <div className="flex flex-wrap items-center gap-3 border-b border-slate-800/80 bg-[#0b101b] p-3">
          <div className="relative max-w-md flex-1">
            <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-500" />
            <input
              type="text"
              value={seriesSearch}
              onChange={(e) => setSeriesSearch(e.target.value)}
              placeholder="Dizi ara (Türkçe karakter uyumlu)..."
              className="w-full rounded-xl border border-slate-800 bg-slate-950 py-2 pl-9 pr-3 text-xs text-white placeholder-slate-500 outline-none focus:border-purple-500"
            />
          </div>
          <select
            value={seriesSort}
            onChange={(e) => setSeriesSort(e.target.value as SortOrder)}
            className="rounded-xl border border-slate-800 bg-slate-950 px-3 py-2 text-xs text-slate-200 outline-none focus:border-purple-500"
          >
            <option value="recent">Son Güncellenen</option>
            <option value="rating_desc">IMDb Puanı (Yüksek)</option>
            <option value="year_desc">Yayın Yılı (Yeni)</option>
            <option value="name_asc">İsim (A → Z)</option>
            <option value="name_desc">İsim (Z → A)</option>
          </select>
          <button
            onClick={() => setSeriesOnlyFavorites(!seriesOnlyFavorites)}
            className={`flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold transition ${
              seriesOnlyFavorites
                ? 'bg-amber-500/20 text-amber-300 ring-1 ring-amber-500/40'
                : 'bg-slate-900 text-slate-400 ring-1 ring-slate-800 hover:text-slate-200'
            }`}
          >
            <Star className="h-3.5 w-3.5" />
            Favoriler
          </button>
        </div>

        <div
          className="flex-1 overflow-y-auto p-5"
          onScroll={(e) => {
            const el = e.currentTarget;
            if (seriesHasMore && el.scrollHeight - el.scrollTop - el.clientHeight < 600) {
              void loadSeriesItems(true);
            }
          }}
        >
          {seriesItems.length === 0 ? (
            <div className="py-20 text-center text-sm text-slate-500">
              Dizi bulunamadı. Xtream Codes profili eklediğinizde diziler otomatik olarak listelenir.
            </div>
          ) : (
            <>
              <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6">
                {seriesItems.map((sr) => {
                const hasProgress = Boolean(sr.progressSec && sr.progressSec > 10);
                const pct =
                  hasProgress && sr.durationSec && sr.durationSec > 0
                    ? Math.min(100, Math.round((sr.progressSec! / sr.durationSec) * 100))
                    : 0;
                return (
                <div
                  key={sr.id}
                  onClick={() => void openSeriesDetail(sr)}
                  className="perf-poster-card group cursor-pointer overflow-hidden rounded-2xl border border-slate-800/80 bg-slate-900/60 transition hover:border-purple-500/60 hover:-translate-y-0.5"
                >
                  <div className="relative aspect-[2/3] w-full overflow-hidden bg-slate-950">
                    {sr.poster ? (
                      <img
                        src={sr.poster}
                        alt={sr.name}
                        loading="lazy"
                        decoding="async"
                        className="h-full w-full object-cover transition duration-300 group-hover:scale-105"
                      />
                    ) : (
                      <div className="flex h-full items-center justify-center text-slate-700">
                        <Clapperboard className="h-10 w-10" />
                      </div>
                    )}
                    {sr.rating && (
                      <span className="absolute left-2 top-2 rounded-md bg-black/80 px-1.5 py-0.5 text-[10px] font-bold text-amber-400">
                        ★ {sr.rating}
                      </span>
                    )}
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        void toggleFavorite('series', sr.id);
                      }}
                      className={`absolute right-2 top-2 rounded-lg bg-black/75 p-1.5 ${
                        sr.isFavorite ? 'text-amber-400' : 'text-slate-300 hover:text-white'
                      }`}
                    >
                      <Star className={`h-3.5 w-3.5 ${sr.isFavorite ? 'fill-current' : ''}`} />
                    </button>
                    {hasProgress && (
                      <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/90 to-transparent p-2">
                        <div className="mb-1 text-[10px] font-semibold text-sky-300">
                          Devam Et · {formatDuration(sr.progressSec!)}
                        </div>
                        {sr.continueLabel && (
                          <div className="mb-1 truncate text-[10px] text-slate-300">
                            {sr.continueLabel}
                          </div>
                        )}
                        <div className="h-1 w-full overflow-hidden rounded-full bg-white/20">
                          <div className="h-full bg-sky-400" style={{ width: `${pct || 25}%` }} />
                        </div>
                      </div>
                    )}
                  </div>
                  <div className="p-2.5">
                    <p className="truncate text-xs font-semibold text-slate-100">{sr.name}</p>
                    <p className="mt-0.5 truncate text-[11px] text-slate-500">
                      {hasProgress
                        ? `${sr.continueLabel ? `${sr.continueLabel} · ` : ''}Kaldığı yer: ${formatDuration(sr.progressSec!)}`
                        : sr.year || sr.genre || 'Dizi'}
                    </p>
                  </div>
                </div>
                );
              })}
              </div>
              {seriesHasMore && (
                <div className="mt-6 flex justify-center">
                  <button
                    onClick={() => void loadSeriesItems(true)}
                    className="rounded-xl bg-slate-800 px-6 py-2.5 text-xs font-semibold text-slate-200 hover:bg-slate-700"
                  >
                    Daha Fazla Dizi Yükle ({seriesItems.length} yüklü)
                  </button>
                </div>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
};
