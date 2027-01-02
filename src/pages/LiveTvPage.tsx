import React, { useMemo, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import {
  CalendarClock,
  Eye,
  EyeOff,
  Lock,
  Play,
  RefreshCw,
  RotateCcw,
  Search,
  Star,
  Tv2,
} from 'lucide-react';
import { useAppStore } from '@/store/useAppStore';
import { computeEpgProgress, formatClock, formatDayLabel } from '@/utils/format';
import { isCategoryLocked } from '@/utils/parental';
import { ChannelPreviewPlayer } from '@/components/live/ChannelPreviewPlayer';
import { useWindowHidden } from '@/hooks/useWindowHidden';
import type { Category, EpgProgram } from '@/types/iptv';

export const LiveTvPage: React.FC = () => {
  const {
    activeProfileId,
    profiles,
    liveCategories,
    selectedLiveCategory,
    setSelectedLiveCategory,
    liveSearch,
    setLiveSearch,
    liveOnlyFavorites,
    setLiveOnlyFavorites,
    liveOnlyCatchup,
    setLiveOnlyCatchup,
    channels,
    selectedChannelForEpg,
    selectChannelForEpg,
    channelEpg,
    loadingEpg,
    playLiveChannel,
    playCatchupProgram,
    toggleFavorite,
    syncEpg,
    syncingEpg,
    hiddenCategories,
    toggleCategoryHidden,
    settings,
    pinUnlocked,
    unlockParentalPin,
    isPlayerOpen,
  } = useAppStore(
    useShallow((s) => ({
      activeProfileId: s.activeProfileId,
      profiles: s.profiles,
      liveCategories: s.liveCategories,
      selectedLiveCategory: s.selectedLiveCategory,
      setSelectedLiveCategory: s.setSelectedLiveCategory,
      liveSearch: s.liveSearch,
      setLiveSearch: s.setLiveSearch,
      liveOnlyFavorites: s.liveOnlyFavorites,
      setLiveOnlyFavorites: s.setLiveOnlyFavorites,
      liveOnlyCatchup: s.liveOnlyCatchup,
      setLiveOnlyCatchup: s.setLiveOnlyCatchup,
      channels: s.channels,
      selectedChannelForEpg: s.selectedChannelForEpg,
      selectChannelForEpg: s.selectChannelForEpg,
      channelEpg: s.channelEpg,
      loadingEpg: s.loadingEpg,
      playLiveChannel: s.playLiveChannel,
      playCatchupProgram: s.playCatchupProgram,
      toggleFavorite: s.toggleFavorite,
      syncEpg: s.syncEpg,
      syncingEpg: s.syncingEpg,
      hiddenCategories: s.hiddenCategories,
      toggleCategoryHidden: s.toggleCategoryHidden,
      settings: s.settings,
      pinUnlocked: s.pinUnlocked,
      unlockParentalPin: s.unlockParentalPin,
      isPlayerOpen: s.isPlayerOpen,
    })),
  );
  const windowHidden = useWindowHidden();

  const [selectedDay, setSelectedDay] = useState<string>('ALL');
  const [visibleCount, setVisibleCount] = useState<number>(120);
  const [showHiddenCats, setShowHiddenCats] = useState(false);
  const [pinPromptCat, setPinPromptCat] = useState<Category | null>(null);
  const [pinInput, setPinInput] = useState('');

  const hiddenLiveSet = useMemo(
    () => new Set(hiddenCategories.filter((h) => h.kind === 'live').map((h) => h.categoryId)),
    [hiddenCategories],
  );

  const visibleCategories = useMemo(
    () =>
      showHiddenCats
        ? liveCategories
        : liveCategories.filter((c) => !hiddenLiveSet.has(c.categoryId)),
    [liveCategories, hiddenLiveSet, showHiddenCats],
  );

  const handleSelectCategory = (cat: Category) => {
    if (!pinUnlocked && isCategoryLocked(cat, settings)) {
      setPinPromptCat(cat);
      setPinInput('');
      return;
    }
    setSelectedLiveCategory(cat.categoryId);
  };

  React.useEffect(() => {
    setVisibleCount(120);
  }, [selectedLiveCategory, liveSearch, liveOnlyFavorites, liveOnlyCatchup]);

  const epgDays = useMemo(() => {
    const map = new Map<string, EpgProgram[]>();
    for (const prog of channelEpg) {
      const label = formatDayLabel(prog.startTs);
      const list = map.get(label) ?? [];
      list.push(prog);
      map.set(label, list);
    }
    return Array.from(map.entries());
  }, [channelEpg]);

  const visibleEpg = useMemo(() => {
    if (selectedDay === 'ALL') return channelEpg;
    return channelEpg.filter((p) => formatDayLabel(p.startTs) === selectedDay);
  }, [channelEpg, selectedDay]);

  const selectedHasCatchup = Boolean(
    selectedChannelForEpg &&
      (selectedChannelForEpg.tvArchive ||
        selectedChannelForEpg.catchupDays > 0 ||
        selectedChannelForEpg.catchupType),
  );

  return (
    <div className="flex h-full overflow-hidden">
      {/* Column 1: Categories */}
      <div className="flex w-60 shrink-0 flex-col border-r border-slate-800/80 bg-[#0a0e17]">
        <div className="flex items-center justify-between border-b border-slate-800/80 px-4 py-3.5">
          <h3 className="text-xs font-bold uppercase tracking-wider text-slate-400">
            Kategoriler
          </h3>
          {hiddenLiveSet.size > 0 && (
            <button
              onClick={() => setShowHiddenCats((v) => !v)}
              className="flex items-center gap-1 text-[10px] font-semibold text-sky-400 hover:underline"
              title="Gizlenen kategorileri göster/gizle"
            >
              {showHiddenCats ? <EyeOff className="h-3 w-3" /> : <Eye className="h-3 w-3" />}
              {showHiddenCats ? 'Gizle' : `Gizli (${hiddenLiveSet.size})`}
            </button>
          )}
        </div>
        <div className="flex-1 space-y-0.5 overflow-y-auto p-2">
          <button
            onClick={() => setSelectedLiveCategory('ALL')}
            className={`flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-xs font-medium transition ${
              selectedLiveCategory === 'ALL'
                ? 'bg-sky-500/20 text-sky-300 ring-1 ring-sky-500/30'
                : 'text-slate-300 hover:bg-slate-800/60'
            }`}
          >
            <span>Tüm Kanallar</span>
          </button>
          {visibleCategories.map((cat) => {
            const isHidden = hiddenLiveSet.has(cat.categoryId);
            const locked = !pinUnlocked && isCategoryLocked(cat, settings);
            return (
              <div
                key={cat.id}
                className={`group flex items-center gap-1 rounded-lg pr-1 transition ${
                  selectedLiveCategory === cat.categoryId
                    ? 'bg-sky-500/20 text-sky-300 ring-1 ring-sky-500/30'
                    : isHidden
                      ? 'text-slate-500 opacity-60 hover:bg-slate-800/60'
                      : 'text-slate-400 hover:bg-slate-800/60 hover:text-slate-200'
                }`}
              >
                <button
                  onClick={() => handleSelectCategory(cat)}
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
                  onClick={() => void toggleCategoryHidden('live', cat.categoryId)}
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

      {/* Column 2: Channels List */}
      <div className="flex min-w-0 flex-1 flex-col overflow-hidden border-r border-slate-800/80">
        {/* Search & Filter Bar */}
        <div className="flex flex-wrap items-center gap-2 border-b border-slate-800/80 bg-[#0b101b] p-3">
          <div className="relative min-w-0 flex-1">
            <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-500" />
            <input
              type="text"
              value={liveSearch}
              onChange={(e) => setLiveSearch(e.target.value)}
              placeholder="Kanal ara..."
              className="w-full rounded-xl border border-slate-800 bg-slate-950 py-2 pl-9 pr-3 text-xs text-white placeholder-slate-500 outline-none focus:border-sky-500"
            />
          </div>

          <button
            onClick={() => setLiveOnlyCatchup(!liveOnlyCatchup)}
            className={`flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold transition ${
              liveOnlyCatchup
                ? 'bg-emerald-500/20 text-emerald-300 ring-1 ring-emerald-500/40'
                : 'bg-slate-900 text-slate-400 ring-1 ring-slate-800 hover:text-slate-200'
            }`}
            title="Yalnızca sunucu taraflı Timeshift (Catch-up / Arşiv) destekleyen kanalları listele"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            Timeshift
          </button>

          <button
            onClick={() => setLiveOnlyFavorites(!liveOnlyFavorites)}
            className={`flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold transition ${
              liveOnlyFavorites
                ? 'bg-amber-500/20 text-amber-300 ring-1 ring-amber-500/40'
                : 'bg-slate-900 text-slate-400 ring-1 ring-slate-800 hover:text-slate-200'
            }`}
          >
            <Star className="h-3.5 w-3.5" />
            Favoriler
          </button>

          {activeProfileId && (
            <button
              onClick={() => void syncEpg(activeProfileId)}
              disabled={syncingEpg}
              className="flex items-center gap-1.5 rounded-xl bg-slate-900 px-3 py-2 text-xs font-medium text-sky-300 ring-1 ring-slate-800 transition hover:bg-slate-800 disabled:opacity-50"
              title="XMLTV Program Rehberini Güncelle"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${syncingEpg ? 'animate-spin' : ''}`} />
              EPG Güncelle
            </button>
          )}
        </div>

        {/* Channels Scroll Area */}
        <div
          className="flex-1 space-y-1.5 overflow-y-auto p-3"
          onScroll={(e) => {
            const el = e.currentTarget;
            if (
              visibleCount < channels.length &&
              el.scrollHeight - el.scrollTop - el.clientHeight < 400
            ) {
              setVisibleCount((c) => c + 120);
            }
          }}
        >
          {channels.length === 0 ? (
            <div className="flex flex-col items-center justify-center py-16 text-center">
              <p className="text-sm font-semibold text-slate-300">
                {liveOnlyCatchup
                  ? 'Bu kategoride sunucu taraflı Timeshift destekleyen kanal bulunmuyor.'
                  : liveOnlyFavorites
                    ? 'Bu kategoride favori kanal bulunmuyor.'
                    : 'Arama kriterine uygun kanal bulunamadı.'}
              </p>
              <p className="mt-1 max-w-md text-xs text-slate-500">
                {liveOnlyCatchup
                  ? 'Tüm kanalları görmek için Timeshift filtresini kapatabilir veya tüm kategorilerde arayabilirsiniz.'
                  : 'Farklı bir kategori seçebilir ya da aktif filtreleri temizleyebilirsiniz.'}
              </p>
              <div className="mt-4 flex flex-wrap justify-center gap-2">
                {(liveOnlyCatchup || liveOnlyFavorites || liveSearch) && (
                  <button
                    onClick={() => {
                      setLiveOnlyCatchup(false);
                      setLiveOnlyFavorites(false);
                      setLiveSearch('');
                    }}
                    className="rounded-xl bg-sky-500 px-4 py-2 text-xs font-bold text-slate-950 transition hover:bg-sky-400"
                  >
                    Filtreleri Temizle (Tüm Kanallar)
                  </button>
                )}
                {liveOnlyCatchup && selectedLiveCategory !== 'ALL' && (
                  <button
                    onClick={() => setSelectedLiveCategory('ALL')}
                    className="rounded-xl bg-emerald-500/20 px-4 py-2 text-xs font-semibold text-emerald-300 ring-1 ring-emerald-500/40 transition hover:bg-emerald-500/30"
                  >
                    Tüm Kategorilerde Timeshift Ara
                  </button>
                )}
              </div>
            </div>
          ) : (
            channels.slice(0, visibleCount).map((ch) => {
              const hasArchive = ch.tvArchive || ch.catchupDays > 0 || Boolean(ch.catchupType);
              const isSelected = selectedChannelForEpg?.id === ch.id;
              const progPct = ch.currentProgram
                ? computeEpgProgress(ch.currentProgram.startTs, ch.currentProgram.endTs)
                : 0;

              return (
                <div
                  key={ch.id}
                  onClick={() => {
                    setSelectedDay('ALL');
                    void selectChannelForEpg(ch, false);
                  }}
                  onDoubleClick={() => void playLiveChannel(ch)}
                  className={`perf-list-row group flex cursor-pointer items-center gap-3 rounded-xl border p-2.5 transition ${
                    isSelected
                      ? 'border-sky-500/60 bg-sky-500/10'
                      : 'border-slate-800/70 bg-slate-900/50 hover:border-slate-700 hover:bg-slate-800/60'
                  }`}
                >
                  {/* Channel Number & Logo */}
                  <span className="w-7 text-right font-mono text-[11px] text-slate-500">
                    {ch.num}
                  </span>
                  <div className="flex h-11 w-11 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-slate-950 ring-1 ring-white/5">
                    {ch.logo ? (
                      <img
                        src={ch.logo}
                        alt={ch.name}
                        loading="lazy"
                        decoding="async"
                        className="h-full w-full object-contain p-1"
                      />
                    ) : (
                      <Tv2 className="h-5 w-5 text-slate-600" />
                    )}
                  </div>

                  {/* Info & Live EPG Bar */}
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <p className="truncate text-sm font-semibold text-slate-100">{ch.name}</p>
                      {hasArchive && (
                        <span
                          className="inline-flex shrink-0 items-center gap-1 rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-bold text-emerald-300 ring-1 ring-emerald-500/30"
                          title="Geri sarma ve tekrar oynatma destekliyor"
                        >
                          <RotateCcw className="h-2.5 w-2.5" />
                          {ch.catchupDays > 0 ? `${ch.catchupDays}G` : 'ARŞİV'}
                        </span>
                      )}
                    </div>

                    {ch.currentProgram ? (
                      <div className="mt-1">
                        <div className="flex items-center justify-between gap-2 text-[11px] text-slate-400">
                          <span className="truncate text-slate-300">
                            {ch.currentProgram.title}
                          </span>
                          <span className="shrink-0 font-mono text-[10px]">
                            {formatClock(ch.currentProgram.startTs)} –{' '}
                            {formatClock(ch.currentProgram.endTs)}
                          </span>
                        </div>
                        <div className="mt-1 h-1 w-full overflow-hidden rounded-full bg-slate-800">
                          <div
                            className="h-full rounded-full bg-sky-400"
                            style={{ width: `${progPct}%` }}
                          />
                        </div>
                      </div>
                    ) : (
                      <p className="mt-0.5 text-[11px] text-slate-500">
                        {hasArchive ? 'Timeshift / Arşiv destekli' : 'Canlı Yayın'}
                      </p>
                    )}
                  </div>

                  {/* Action Buttons */}
                  <div className="flex items-center gap-1">
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        void toggleFavorite('live', ch.id);
                      }}
                      className={`rounded-lg p-2 transition ${
                        ch.isFavorite
                          ? 'text-amber-400'
                          : 'text-slate-600 hover:bg-slate-800 hover:text-slate-300'
                      }`}
                      title="Favorilere Ekle / Çıkar"
                    >
                      <Star className={`h-4 w-4 ${ch.isFavorite ? 'fill-current' : ''}`} />
                    </button>

                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        void playLiveChannel(ch);
                      }}
                      className="flex h-9 w-9 items-center justify-center rounded-xl bg-sky-500 text-slate-950 shadow transition hover:bg-sky-400"
                      title="Canlı Oynat"
                    >
                      <Play className="ml-0.5 h-4 w-4 fill-current" />
                    </button>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </div>

      {/* Column 3: Live Mini Preview + EPG & Catch-up (Replay) Inspector */}
      <div className="flex w-[410px] shrink-0 flex-col bg-[#0a0e17]/90">
        {selectedChannelForEpg ? (
          <>
            <div className="border-b border-slate-800/80 p-3.5">
              {/* Live Mini Channel Preview */}
              <div className="mb-3">
                <ChannelPreviewPlayer
                  channel={selectedChannelForEpg}
                  userAgent={
                    profiles.find((p) => p.id === selectedChannelForEpg.profileId)?.userAgent ||
                    settings.defaultUserAgent
                  }
                  suspended={isPlayerOpen || windowHidden}
                  onExpandFull={(ch) => void playLiveChannel(ch)}
                />
              </div>

              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <h3 className="truncate text-sm font-bold text-white">
                    {selectedChannelForEpg.name}
                  </h3>
                  <p className="mt-0.5 text-[11px] text-slate-400">
                    {selectedHasCatchup
                      ? `Timeshift Aktif (${selectedChannelForEpg.catchupDays || 7} gün geri sarma)`
                      : 'Canlı Yayın — Program Rehberi'}
                  </p>
                </div>
                <button
                  onClick={() => void selectChannelForEpg(selectedChannelForEpg, true)}
                  className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-sky-300"
                  title="Kanal EPG'sini Yenile"
                >
                  <RefreshCw className={`h-4 w-4 ${loadingEpg ? 'animate-spin' : ''}`} />
                </button>
              </div>

              <div className="mt-2.5 flex gap-2">
                <button
                  onClick={() => void playLiveChannel(selectedChannelForEpg)}
                  className="flex flex-1 items-center justify-center gap-1.5 rounded-xl bg-sky-500 py-2 text-xs font-bold text-slate-950 transition hover:bg-sky-400"
                >
                  <Play className="h-3.5 w-3.5 fill-current" />
                  Tam Ekran İzle
                </button>
                {selectedHasCatchup && selectedChannelForEpg.currentProgram && (
                  <button
                    onClick={() =>
                      void playCatchupProgram(
                        selectedChannelForEpg,
                        selectedChannelForEpg.currentProgram!,
                        0,
                      )
                    }
                    className="flex items-center justify-center gap-1.5 rounded-xl bg-emerald-500/15 px-3 py-2 text-xs font-semibold text-emerald-300 ring-1 ring-emerald-500/35 transition hover:bg-emerald-500/25"
                  >
                    <RotateCcw className="h-3.5 w-3.5" />
                    Baştan İzle
                  </button>
                )}
              </div>

              {/* Day Filter Pills */}
              {epgDays.length > 0 && (
                <div className="mt-3 flex gap-1.5 overflow-x-auto pb-1">
                  <button
                    onClick={() => setSelectedDay('ALL')}
                    className={`shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-semibold ${
                      selectedDay === 'ALL'
                        ? 'bg-sky-500/25 text-sky-300'
                        : 'bg-slate-900 text-slate-400 hover:text-slate-200'
                    }`}
                  >
                    Tümü
                  </button>
                  {epgDays.map(([dayLabel]) => (
                    <button
                      key={dayLabel}
                      onClick={() => setSelectedDay(dayLabel)}
                      className={`shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-semibold ${
                        selectedDay === dayLabel
                          ? 'bg-sky-500/25 text-sky-300'
                          : 'bg-slate-900 text-slate-400 hover:text-slate-200'
                      }`}
                    >
                      {dayLabel}
                    </button>
                  ))}
                </div>
              )}
            </div>

            {/* EPG Programs List */}
            <div className="flex-1 space-y-2 overflow-y-auto p-3">
              {loadingEpg ? (
                <div className="py-12 text-center text-xs text-slate-400">
                  Program rehberi yükleniyor...
                </div>
              ) : visibleEpg.length === 0 ? (
                <div className="rounded-xl border border-slate-800 bg-slate-900/50 p-5 text-center text-xs text-slate-400">
                  <CalendarClock className="mx-auto mb-2 h-6 w-6 text-slate-600" />
                  Bu kanal için EPG kaydı bulunamadı.
                  <br />
                  Üstteki <strong>EPG Güncelle</strong> butonunu kullanabilirsiniz.
                </div>
              ) : (
                visibleEpg.map((prog) => {
                  const now = Math.floor(Date.now() / 1000);
                  const isNow = prog.startTs <= now && prog.endTs > now;
                  const isPast = prog.endTs <= now;
                  const canCatchup = selectedHasCatchup && (isPast || isNow);

                  return (
                    <div
                      key={prog.id}
                      className={`rounded-xl border p-3 transition ${
                        isNow
                          ? 'border-sky-500/50 bg-sky-500/10'
                          : canCatchup
                            ? 'border-slate-800 bg-slate-900/60 hover:border-emerald-500/40'
                            : 'border-slate-800/60 bg-slate-900/30 opacity-75'
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-mono text-[11px] text-slate-400">
                          {formatDayLabel(prog.startTs)} • {formatClock(prog.startTs)} –{' '}
                          {formatClock(prog.endTs)}
                        </span>
                        {isNow ? (
                          <span className="rounded bg-rose-500/20 px-1.5 py-0.5 text-[10px] font-bold text-rose-400">
                            CANLI
                          </span>
                        ) : isPast && canCatchup ? (
                          <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-300">
                            ARŞİV
                          </span>
                        ) : null}
                      </div>
                      <p className="mt-1 text-xs font-semibold text-slate-100">{prog.title}</p>
                      {prog.description && (
                        <p className="mt-1 line-clamp-2 text-[11px] leading-relaxed text-slate-400">
                          {prog.description}
                        </p>
                      )}
                      {canCatchup && (
                        <button
                          onClick={() => void playCatchupProgram(selectedChannelForEpg, prog, 0)}
                          className="mt-2.5 flex w-full items-center justify-center gap-1.5 rounded-lg bg-emerald-500/15 py-1.5 text-[11px] font-semibold text-emerald-300 ring-1 ring-emerald-500/30 transition hover:bg-emerald-500/25"
                        >
                          <RotateCcw className="h-3 w-3" />
                          {isNow ? 'Programı Baştan Oynat' : 'Tekrar Oynat (Geri Sarılabilir)'}
                        </button>
                      )}
                    </div>
                  );
                })
              )}
            </div>
          </>
        ) : (
          <div className="flex flex-1 flex-col items-center justify-center p-6 text-center text-slate-500">
            <CalendarClock className="mb-3 h-10 w-10 text-slate-700" />
            <p className="text-sm font-semibold text-slate-300">Program Rehberi & Tekrar İzle</p>
            <p className="mt-1 text-xs">
              Geçmiş yayınları görmek ve tekrar oynatmak için soldan bir kanal seçin.
            </p>
          </div>
        )}
      </div>

      {/* Parental PIN Unlock Modal */}
      {pinPromptCat && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-md"
          onClick={() => setPinPromptCat(null)}
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              if (unlockParentalPin(pinInput)) {
                setSelectedLiveCategory(pinPromptCat.categoryId);
                setPinPromptCat(null);
              }
            }}
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-xs rounded-2xl border border-slate-700 bg-[#0d121f] p-6 shadow-2xl"
          >
            <div className="mb-3 flex items-center gap-2 text-sm font-bold text-amber-300">
              <Lock className="h-4 w-4" />
              Ebeveyn Kilidi
            </div>
            <p className="text-xs text-slate-400">
              <strong>{pinPromptCat.name}</strong> kategorisini açmak için 4 haneli PIN kodunuzu girin.
            </p>
            <input
              type="password"
              inputMode="numeric"
              maxLength={8}
              autoFocus
              value={pinInput}
              onChange={(e) => setPinInput(e.target.value)}
              placeholder="PIN kodu..."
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
                className="rounded-xl bg-slate-800 px-3 py-2 text-xs font-semibold text-slate-300 hover:bg-slate-700"
              >
                İptal
              </button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
};
