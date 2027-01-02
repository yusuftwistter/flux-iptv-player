import React, { useMemo, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import {
  CheckCircle2,
  Clapperboard,
  Eye,
  EyeOff,
  Film,
  Lock,
  Play,
  RotateCcw,
  Search,
  Star,
  Trash2,
  X,
} from 'lucide-react';
import { useAppStore } from '@/store/useAppStore';
import { formatDuration } from '@/utils/format';
import { isCategoryLocked } from '@/utils/parental';
import { TrailerModal } from '@/components/common/TrailerModal';
import { AiMediaInsightCard } from '@/components/ai/AiMediaInsightCard';
import type { Category, SortOrder } from '@/types/iptv';

export const VodPage: React.FC = () => {
  const {
    vodCategories,
    selectedVodCategory,
    setSelectedVodCategory,
    vodSearch,
    setVodSearch,
    vodOnlyFavorites,
    setVodOnlyFavorites,
    vodSort,
    setVodSort,
    vodHasMore,
    loadVodItems,
    vodItems,
    selectedVod,
    selectedVodDetail,
    loadingVodDetail,
    openVodDetail,
    closeVodDetail,
    playVod,
    toggleFavorite,
    toggleWatched,
    continueWatching,
    removeContinueWatching,
    hiddenCategories,
    toggleCategoryHidden,
    settings,
    pinUnlocked,
    unlockParentalPin,
  } = useAppStore(
    useShallow((s) => ({
      vodCategories: s.vodCategories,
      selectedVodCategory: s.selectedVodCategory,
      setSelectedVodCategory: s.setSelectedVodCategory,
      vodSearch: s.vodSearch,
      setVodSearch: s.setVodSearch,
      vodOnlyFavorites: s.vodOnlyFavorites,
      setVodOnlyFavorites: s.setVodOnlyFavorites,
      vodSort: s.vodSort,
      setVodSort: s.setVodSort,
      vodHasMore: s.vodHasMore,
      loadVodItems: s.loadVodItems,
      vodItems: s.vodItems,
      selectedVod: s.selectedVod,
      selectedVodDetail: s.selectedVodDetail,
      loadingVodDetail: s.loadingVodDetail,
      openVodDetail: s.openVodDetail,
      closeVodDetail: s.closeVodDetail,
      playVod: s.playVod,
      toggleFavorite: s.toggleFavorite,
      toggleWatched: s.toggleWatched,
      continueWatching: s.continueWatching,
      removeContinueWatching: s.removeContinueWatching,
      hiddenCategories: s.hiddenCategories,
      toggleCategoryHidden: s.toggleCategoryHidden,
      settings: s.settings,
      pinUnlocked: s.pinUnlocked,
      unlockParentalPin: s.unlockParentalPin,
    })),
  );

  const [trailerOpen, setTrailerOpen] = useState(false);
  const [showHiddenCats, setShowHiddenCats] = useState(false);
  const [pinPromptCat, setPinPromptCat] = useState<Category | null>(null);
  const [pinInput, setPinInput] = useState('');

  const hiddenVodSet = useMemo(
    () => new Set(hiddenCategories.filter((h) => h.kind === 'vod').map((h) => h.categoryId)),
    [hiddenCategories],
  );
  const visibleCategories = useMemo(
    () =>
      showHiddenCats
        ? vodCategories
        : vodCategories.filter((c) => !hiddenVodSet.has(c.categoryId)),
    [vodCategories, hiddenVodSet, showHiddenCats],
  );

  return (
    <div className="relative flex h-full overflow-hidden">
      {/* Categories Sidebar */}
      <div className="flex w-60 shrink-0 flex-col border-r border-slate-800/80 bg-[#0a0e17]">
        <div className="flex items-center justify-between border-b border-slate-800/80 px-4 py-3.5">
          <h3 className="text-xs font-bold uppercase tracking-wider text-slate-400">
            Film Kategorileri
          </h3>
          {hiddenVodSet.size > 0 && (
            <button
              onClick={() => setShowHiddenCats((v) => !v)}
              className="text-[10px] font-semibold text-indigo-400 hover:underline"
            >
              {showHiddenCats ? 'Gizle' : `Gizli (${hiddenVodSet.size})`}
            </button>
          )}
        </div>
        <div className="flex-1 space-y-0.5 overflow-y-auto p-2">
          <button
            onClick={() => setSelectedVodCategory('ALL')}
            className={`w-full rounded-lg px-3 py-2 text-left text-xs font-medium ${
              selectedVodCategory === 'ALL'
                ? 'bg-indigo-500/20 text-indigo-300 ring-1 ring-indigo-500/30'
                : 'text-slate-300 hover:bg-slate-800/60'
            }`}
          >
            Tüm Filmler
          </button>
          {visibleCategories.map((cat) => {
            const isHidden = hiddenVodSet.has(cat.categoryId);
            const locked = !pinUnlocked && isCategoryLocked(cat, settings);
            return (
              <div
                key={cat.id}
                className={`group flex items-center gap-1 rounded-lg pr-1 ${
                  selectedVodCategory === cat.categoryId
                    ? 'bg-indigo-500/20 text-indigo-300 ring-1 ring-indigo-500/30'
                    : isHidden
                      ? 'text-slate-500 opacity-60 hover:bg-slate-800/60'
                      : 'text-slate-400 hover:bg-slate-800/60 hover:text-slate-200'
                }`}
              >
                <button
                  onClick={() => {
                    if (locked) {
                      setPinPromptCat(cat);
                      setPinInput('');
                    } else {
                      setSelectedVodCategory(cat.categoryId);
                    }
                  }}
                  className="flex min-w-0 flex-1 items-center justify-between gap-1.5 px-3 py-2 text-left text-xs font-medium"
                >
                  <span className="flex min-w-0 items-center gap-1.5 truncate">
                    {locked && <Lock className="h-3 w-3 shrink-0 text-amber-400" />}
                    <span className="truncate">{cat.name}</span>
                  </span>
                  <span className="shrink-0 font-mono text-[10px] text-slate-500">
                    {cat.itemCount}
                  </span>
                </button>
                <button
                  onClick={() => void toggleCategoryHidden('vod', cat.categoryId)}
                  className="rounded p-1 text-slate-500 opacity-0 transition hover:text-white group-hover:opacity-100"
                  title={isHidden ? 'Kategoriyi Göster' : 'Kategoriyi Gizle'}
                >
                  {isHidden ? <Eye className="h-3 w-3" /> : <EyeOff className="h-3 w-3" />}
                </button>
              </div>
            );
          })}
        </div>
      </div>

      {/* Main Grid */}
      <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
        <div className="flex flex-wrap items-center gap-3 border-b border-slate-800/80 bg-[#0b101b] p-3">
          <div className="relative max-w-md flex-1">
            <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-500" />
            <input
              type="text"
              value={vodSearch}
              onChange={(e) => setVodSearch(e.target.value)}
              placeholder="Film ara (Türkçe karakter uyumlu)..."
              className="w-full rounded-xl border border-slate-800 bg-slate-950 py-2 pl-9 pr-3 text-xs text-white placeholder-slate-500 outline-none focus:border-indigo-500"
            />
          </div>
          <select
            value={vodSort}
            onChange={(e) => setVodSort(e.target.value as SortOrder)}
            className="rounded-xl border border-slate-800 bg-slate-950 px-3 py-2 text-xs text-slate-200 outline-none focus:border-indigo-500"
          >
            <option value="recent">Yeni Eklenenler</option>
            <option value="rating_desc">IMDb Puanı (Yüksek)</option>
            <option value="year_desc">Yayın Yılı (Yeni)</option>
            <option value="name_asc">İsim (A → Z)</option>
            <option value="name_desc">İsim (Z → A)</option>
          </select>
          <button
            onClick={() => setVodOnlyFavorites(!vodOnlyFavorites)}
            className={`flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold transition ${
              vodOnlyFavorites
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
            if (vodHasMore && el.scrollHeight - el.scrollTop - el.clientHeight < 600) {
              void loadVodItems(true);
            }
          }}
        >
          {vodItems.length === 0 ? (
            <div className="py-20 text-center text-sm text-slate-500">
              Görüntülenecek film bulunamadı.
            </div>
          ) : (
            <>
              <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6">
                {vodItems.map((vod) => {
                const hasProgress = Boolean(vod.progressSec && vod.progressSec > 10);
                const pct =
                  hasProgress && vod.durationSec && vod.durationSec > 0
                    ? Math.min(100, Math.round((vod.progressSec! / vod.durationSec) * 100))
                    : 0;

                return (
                  <div
                    key={vod.id}
                    onClick={() => {
                      setTrailerOpen(false);
                      void openVodDetail(vod);
                    }}
                    className="perf-poster-card group cursor-pointer overflow-hidden rounded-2xl border border-slate-800/80 bg-slate-900/60 transition hover:border-indigo-500/60 hover:-translate-y-0.5"
                  >
                    <div className="relative aspect-[2/3] w-full overflow-hidden bg-slate-950">
                      {vod.poster ? (
                        <img
                          src={vod.poster}
                          alt={vod.name}
                          loading="lazy"
                          decoding="async"
                          className="h-full w-full object-cover transition duration-300 group-hover:scale-105"
                        />
                      ) : (
                        <div className="flex h-full items-center justify-center text-slate-700">
                          <Film className="h-10 w-10" />
                        </div>
                      )}
                      {vod.rating && (
                        <span className="absolute left-2 top-2 rounded-md bg-black/80 px-1.5 py-0.5 text-[10px] font-bold text-amber-400">
                          ★ {vod.rating}
                        </span>
                      )}
                      {vod.isWatched && (
                        <span className="absolute bottom-2 left-2 inline-flex items-center gap-1 rounded-md bg-emerald-600/90 px-1.5 py-0.5 text-[10px] font-bold text-white shadow">
                          <CheckCircle2 className="h-3 w-3" /> İzlendi
                        </span>
                      )}
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          void toggleFavorite('vod', vod.id);
                        }}
                        className={`absolute right-2 top-2 rounded-lg bg-black/75 p-1.5 transition ${
                          vod.isFavorite ? 'text-amber-400' : 'text-slate-300 hover:text-white'
                        }`}
                      >
                        <Star className={`h-3.5 w-3.5 ${vod.isFavorite ? 'fill-current' : ''}`} />
                      </button>
                      {hasProgress && (
                        <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/90 to-transparent p-2">
                          <div className="mb-1 text-[10px] font-semibold text-sky-300">
                            Kaldığı yer: {formatDuration(vod.progressSec!)}
                          </div>
                          <div className="h-1 w-full overflow-hidden rounded-full bg-white/20">
                            <div className="h-full bg-sky-400" style={{ width: `${pct || 25}%` }} />
                          </div>
                        </div>
                      )}
                    </div>
                    <div className="p-2.5">
                      <p className="truncate text-xs font-semibold text-slate-100">{vod.name}</p>
                      {vod.year && (
                        <p className="mt-0.5 truncate text-[11px] text-slate-500">{vod.year}</p>
                      )}
                    </div>
                  </div>
                );
              })}
              </div>
              {vodHasMore && (
                <div className="mt-6 flex justify-center">
                  <button
                    onClick={() => void loadVodItems(true)}
                    className="rounded-xl bg-slate-800 px-6 py-2.5 text-xs font-semibold text-slate-200 hover:bg-slate-700"
                  >
                    Daha Fazla Film Yükle ({vodItems.length} yüklü)
                  </button>
                </div>
              )}
            </>
          )}
        </div>
      </div>

      {/* Movie Detail Modal */}
      {selectedVod && (
        <div
          className="fixed inset-0 z-40 flex items-center justify-center bg-black/75 p-6 backdrop-blur-md"
          onClick={() => {
            setTrailerOpen(false);
            closeVodDetail();
          }}
        >
          <div
            className="relative flex max-h-[85vh] w-full max-w-2xl overflow-hidden rounded-3xl border border-slate-700/80 bg-[#0d121f] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            {/* Dynamic Ambient Glow from movie poster/backdrop */}
            {settings.ambientGlow !== false &&
              (selectedVodDetail?.backdrop || selectedVod.poster) && (
                <div
                  className="pointer-events-none absolute inset-0 opacity-25 blur-3xl saturate-150"
                  style={{
                    backgroundImage: `url(${selectedVodDetail?.backdrop || selectedVod.poster})`,
                    backgroundSize: 'cover',
                    backgroundPosition: 'center',
                  }}
                />
              )}
            <button
              onClick={() => {
                setTrailerOpen(false);
                closeVodDetail();
              }}
              className="absolute right-4 top-4 z-20 rounded-xl bg-slate-900/80 p-2 text-slate-400 hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>

            <div className="relative z-10 hidden w-56 shrink-0 bg-slate-950 sm:block">
              {selectedVod.poster ? (
                <img
                  src={selectedVod.poster}
                  alt={selectedVod.name}
                  className="h-full w-full object-cover"
                />
              ) : (
                <div className="flex h-full items-center justify-center text-slate-700">
                  <Film className="h-12 w-12" />
                </div>
              )}
            </div>

            <div className="relative z-10 flex flex-1 flex-col justify-between overflow-y-auto p-6">
              <div>
                <div className="flex flex-wrap items-center gap-2 text-xs text-slate-400">
                  {selectedVod.rating && Number(selectedVod.rating) > 0 && (
                    <span className="rounded bg-amber-500/20 px-2 py-0.5 font-bold text-amber-300">
                      ★ {selectedVod.rating}
                    </span>
                  )}
                  {selectedVod.year && <span>{selectedVod.year}</span>}
                  {selectedVod.duration && <span>• {selectedVod.duration}</span>}
                  {selectedVod.genre && <span>• {selectedVod.genre}</span>}
                </div>
                <h2 className="mt-2 text-xl font-bold text-white">{selectedVod.name}</h2>
                {loadingVodDetail && !selectedVod.plot && (
                  <p className="mt-3 text-xs text-slate-500">Film detayları yükleniyor...</p>
                )}
                {selectedVod.plot && (
                  <p className="mt-3 text-xs leading-relaxed text-slate-300">{selectedVod.plot}</p>
                )}
                {selectedVod.director && (
                  <p className="mt-3 text-xs text-slate-400">
                    <span className="font-semibold text-slate-200">Yönetmen:</span>{' '}
                    {selectedVod.director}
                  </p>
                )}
                {selectedVod.cast && (
                  <p className="mt-1 text-xs text-slate-400">
                    <span className="font-semibold text-slate-200">Oyuncular:</span>{' '}
                    {selectedVod.cast}
                  </p>
                )}

                <AiMediaInsightCard
                  title={selectedVod.name}
                  kind="vod"
                  year={selectedVod.year}
                  genre={selectedVod.genre}
                  existingPlot={selectedVod.plot}
                  rating={selectedVod.rating}
                  director={selectedVod.director}
                  cast={selectedVod.cast}
                  duration={selectedVod.duration}
                />
              </div>

              <div className="mt-6 flex flex-wrap gap-3">
                {selectedVod.progressSec && selectedVod.progressSec > 10 ? (
                  <>
                    <button
                      onClick={() => void playVod(selectedVod, selectedVod.progressSec!)}
                      className="flex flex-1 items-center justify-center gap-2 rounded-xl bg-sky-500 px-5 py-2.5 text-sm font-bold text-slate-950 shadow-lg shadow-sky-500/25 hover:bg-sky-400"
                    >
                      <Play className="h-4 w-4 fill-current" />
                      Devam Et ({formatDuration(selectedVod.progressSec)})
                    </button>
                    <button
                      onClick={() => void playVod(selectedVod, 0)}
                      className="flex items-center gap-1.5 rounded-xl bg-slate-800 px-4 py-2.5 text-xs font-semibold text-slate-200 hover:bg-slate-700"
                    >
                      <RotateCcw className="h-4 w-4" />
                      Baştan Başla
                    </button>
                    <button
                      onClick={() => {
                        const wp = continueWatching.find(
                          (w) => w.itemType === 'vod' && w.itemId === selectedVod.streamId,
                        );
                        if (wp) void removeContinueWatching(wp.id);
                      }}
                      className="flex items-center gap-1.5 rounded-xl bg-rose-500/15 px-3.5 py-2.5 text-xs font-semibold text-rose-300 ring-1 ring-rose-500/30 hover:bg-rose-500/25"
                      title="Kaldığı yeri sıfırla"
                    >
                      <Trash2 className="h-4 w-4" />
                      Sıfırla
                    </button>
                  </>
                ) : (
                  <button
                    onClick={() => void playVod(selectedVod, 0)}
                    className="flex flex-1 items-center justify-center gap-2 rounded-xl bg-sky-500 px-5 py-2.5 text-sm font-bold text-slate-950 shadow-lg shadow-sky-500/25 hover:bg-sky-400"
                  >
                    <Play className="h-4 w-4 fill-current" />
                    Filmi Oynat
                  </button>
                )}

                {selectedVodDetail?.youtubeTrailer && (
                  <button
                    onClick={() => setTrailerOpen(true)}
                    className="flex items-center justify-center gap-2 rounded-xl bg-rose-600/20 px-4 py-2.5 text-xs font-bold text-rose-300 ring-1 ring-rose-500/40 transition hover:bg-rose-600 hover:text-white"
                  >
                    <Clapperboard className="h-4 w-4" />
                    Fragmanı İzle
                  </button>
                )}

                <button
                  onClick={() => void toggleWatched('vod', selectedVod.streamId)}
                  className={`flex items-center gap-1.5 rounded-xl px-3.5 py-2.5 text-xs font-semibold ring-1 transition ${
                    selectedVod.isWatched
                      ? 'bg-emerald-500/20 text-emerald-300 ring-emerald-500/40'
                      : 'bg-slate-800 text-slate-300 ring-slate-700 hover:bg-slate-700'
                  }`}
                >
                  <CheckCircle2 className="h-4 w-4" />
                  {selectedVod.isWatched ? 'İzlendi ✓' : 'İzlendi İşaretle'}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {pinPromptCat && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-md"
          onClick={() => setPinPromptCat(null)}
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              if (unlockParentalPin(pinInput)) {
                setSelectedVodCategory(pinPromptCat.categoryId);
                setPinPromptCat(null);
              }
            }}
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-xs rounded-2xl border border-slate-700 bg-[#0d121f] p-6 shadow-2xl"
          >
            <div className="mb-3 flex items-center gap-2 text-sm font-bold text-amber-300">
              <Lock className="h-4 w-4" /> Ebeveyn Kilidi
            </div>
            <p className="text-xs text-slate-400">
              <strong>{pinPromptCat.name}</strong> kategorisini açmak için PIN kodunuzu girin.
            </p>
            <input
              type="password"
              inputMode="numeric"
              autoFocus
              value={pinInput}
              onChange={(e) => setPinInput(e.target.value)}
              placeholder="PIN..."
              className="mt-4 w-full rounded-xl border border-slate-700 bg-slate-950 px-3.5 py-2.5 text-center font-mono text-base tracking-widest text-white outline-none focus:border-amber-500"
            />
            <div className="mt-4 flex gap-2">
              <button
                type="submit"
                className="flex-1 rounded-xl bg-amber-500 py-2 text-xs font-bold text-slate-950 hover:bg-amber-400"
              >
                Kilidi Aç
              </button>
              <button
                type="button"
                onClick={() => setPinPromptCat(null)}
                className="rounded-xl bg-slate-800 px-3 py-2 text-xs font-semibold text-slate-300"
              >
                İptal
              </button>
            </div>
          </form>
        </div>
      )}

      {trailerOpen && selectedVod && selectedVodDetail?.youtubeTrailer && (
        <TrailerModal
          title={selectedVod.name}
          trailerRaw={selectedVodDetail.youtubeTrailer}
          onClose={() => setTrailerOpen(false)}
        />
      )}
    </div>
  );
};
