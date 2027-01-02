import React, { useEffect, useMemo, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import {
  CalendarClock,
  ChevronLeft,
  ChevronRight,
  Clock,
  Play,
  RefreshCw,
  RotateCcw,
  Tv2,
} from 'lucide-react';
import { api } from '@/services/api';
import { useAppStore } from '@/store/useAppStore';
import { formatClock, formatDayLabel } from '@/utils/format';
import type { EpgGridRow } from '@/types/iptv';

const WINDOW_HOURS = 6;
const WINDOW_SEC = WINDOW_HOURS * 3600;
const PX_PER_HOUR = 260;

export const EpgGridPage: React.FC = () => {
  const {
    activeProfileId,
    liveCategories,
    playLiveChannel,
    playCatchupProgram,
    syncEpg,
    syncingEpg,
  } = useAppStore(
    useShallow((s) => ({
      activeProfileId: s.activeProfileId,
      liveCategories: s.liveCategories,
      playLiveChannel: s.playLiveChannel,
      playCatchupProgram: s.playCatchupProgram,
      syncEpg: s.syncEpg,
      syncingEpg: s.syncingEpg,
    })),
  );

  const [selectedCat, setSelectedCat] = useState<string>('ALL');
  const [windowStart, setWindowStart] = useState<number>(() => {
    const now = Math.floor(Date.now() / 1000);
    return Math.floor(now / 3600) * 3600 - 3600; // 1 hour in the past -> 5 hours ahead
  });
  const [rows, setRows] = useState<EpgGridRow[]>([]);
  const [loading, setLoading] = useState(false);
  const [nowTs, setNowTs] = useState(() => Math.floor(Date.now() / 1000));

  useEffect(() => {
    const t = setInterval(() => setNowTs(Math.floor(Date.now() / 1000)), 30000);
    return () => clearInterval(t);
  }, []);

  const loadGrid = async () => {
    if (!activeProfileId) return;
    setLoading(true);
    try {
      const data = await api.getEpgGrid({
        profileId: activeProfileId,
        categoryId: selectedCat === 'ALL' ? null : selectedCat,
        fromTs: windowStart,
        toTs: windowStart + WINDOW_SEC,
        limit: 80,
      });
      setRows(data);
    } catch {
      setRows([]);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadGrid();
  }, [activeProfileId, selectedCat, windowStart]);

  const dedupedRows = useMemo(
    () =>
      rows.map(({ channel, programs }) => {
        const seen = new Set<string>();
        const unique = [];
        for (const prog of programs) {
          const key = `${prog.startTs}|${prog.endTs}|${prog.title}`;
          if (seen.has(key)) continue;
          seen.add(key);
          unique.push(prog);
        }
        return { channel, programs: unique };
      }),
    [rows],
  );

  const hourMarks = useMemo(() => {
    return Array.from({ length: WINDOW_HOURS }, (_, idx) => windowStart + idx * 3600);
  }, [windowStart]);

  const totalWidth = WINDOW_HOURS * PX_PER_HOUR;
  const nowOffsetPx =
    nowTs >= windowStart && nowTs <= windowStart + WINDOW_SEC
      ? ((nowTs - windowStart) / WINDOW_SEC) * totalWidth
      : null;

  const jumpNow = () => {
    const now = Math.floor(Date.now() / 1000);
    setWindowStart(Math.floor(now / 3600) * 3600 - 3600);
  };

  return (
    <div className="flex h-full flex-col overflow-hidden bg-[#060911]">
      {/* Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800/80 bg-[#0b101b] px-5 py-3.5">
        <div className="flex items-center gap-3">
          <CalendarClock className="h-5 w-5 text-sky-400" />
          <div>
            <h2 className="text-sm font-bold text-white">TV Rehberi (Yatay EPG Çizelgesi)</h2>
            <p className="text-[11px] text-slate-400">
              {formatDayLabel(windowStart)} • {formatClock(windowStart)} –{' '}
              {formatClock(windowStart + WINDOW_SEC)}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <select
            value={selectedCat}
            onChange={(e) => setSelectedCat(e.target.value)}
            className="rounded-xl border border-slate-800 bg-slate-950 px-3 py-2 text-xs text-slate-100 outline-none focus:border-sky-500"
          >
            <option value="ALL">Tüm Kategoriler (İlk 80 Kanal)</option>
            {liveCategories.map((c) => (
              <option key={c.id} value={c.categoryId}>
                {c.name} ({c.itemCount})
              </option>
            ))}
          </select>

          <div className="flex items-center overflow-hidden rounded-xl border border-slate-800 bg-slate-950">
            <button
              onClick={() => setWindowStart((s) => s - 3 * 3600)}
              className="flex items-center gap-1 px-3 py-2 text-xs text-slate-300 hover:bg-slate-800"
              title="3 Saat Geri"
            >
              <ChevronLeft className="h-3.5 w-3.5" />
              -3 sa
            </button>
            <button
              onClick={jumpNow}
              className="flex items-center gap-1 border-x border-slate-800 px-3 py-2 text-xs font-semibold text-sky-300 hover:bg-slate-800"
            >
              <Clock className="h-3.5 w-3.5" />
              Şimdi
            </button>
            <button
              onClick={() => setWindowStart((s) => s + 3 * 3600)}
              className="flex items-center gap-1 px-3 py-2 text-xs text-slate-300 hover:bg-slate-800"
              title="3 Saat İleri"
            >
              +3 sa
              <ChevronRight className="h-3.5 w-3.5" />
            </button>
          </div>

          {activeProfileId && (
            <button
              onClick={() => void syncEpg(activeProfileId).then(() => loadGrid())}
              disabled={syncingEpg}
              className="flex items-center gap-1.5 rounded-xl bg-sky-500/15 px-3 py-2 text-xs font-semibold text-sky-300 ring-1 ring-sky-500/30 hover:bg-sky-500/25 disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${syncingEpg ? 'animate-spin' : ''}`} />
              EPG Güncelle
            </button>
          )}
        </div>
      </div>

      {/* Scrollable EPG Timeline Grid */}
      <div className="relative flex-1 overflow-auto">
        {loading ? (
          <div className="flex h-64 items-center justify-center text-sm text-slate-400">
            TV Rehberi yükleniyor...
          </div>
        ) : rows.length === 0 ? (
          <div className="flex h-64 flex-col items-center justify-center text-center text-sm text-slate-500">
            <p>Görüntülenecek kanal bulunamadı.</p>
          </div>
        ) : (
          <div style={{ minWidth: `${220 + totalWidth}px` }}>
            {/* Sticky Hour Ruler Header */}
            <div className="sticky top-0 z-20 flex border-b border-slate-800 bg-[#0a0f1c]">
              <div className="sticky left-0 z-30 flex w-[220px] shrink-0 items-center border-r border-slate-800 bg-[#0a0f1c] px-4 py-2.5 text-[11px] font-bold uppercase tracking-wider text-slate-400">
                Kanallar ({rows.length})
              </div>
              <div className="relative flex" style={{ width: `${totalWidth}px` }}>
                {hourMarks.map((ts) => (
                  <div
                    key={ts}
                    style={{ width: `${PX_PER_HOUR}px` }}
                    className="shrink-0 border-r border-slate-800/70 px-3 py-2.5 font-mono text-xs font-semibold text-slate-300"
                  >
                    {formatClock(ts)}
                  </div>
                ))}
                {nowOffsetPx !== null && (
                  <div
                    className="pointer-events-none absolute bottom-0 top-0 z-10 w-0.5 bg-rose-500"
                    style={{ left: `${nowOffsetPx}px` }}
                  />
                )}
              </div>
            </div>

            {/* Channel Rows */}
            <div className="relative">
              {nowOffsetPx !== null && (
                <div
                  className="pointer-events-none absolute bottom-0 top-0 z-10 w-0.5 bg-rose-500/80 shadow-[0_0_8px_rgba(244,63,94,0.8)]"
                  style={{ left: `${220 + nowOffsetPx}px` }}
                />
              )}

              {dedupedRows.map(({ channel, programs }) => {
                const hasArchive = Boolean(
                  channel.tvArchive || channel.catchupDays > 0 || channel.catchupType,
                );
                return (
                  <div
                    key={channel.id}
                    className="perf-epg-row flex border-b border-slate-800/60 hover:bg-slate-900/40"
                  >
                    {/* Sticky Left Channel Header */}
                    <button
                      onClick={() => void playLiveChannel(channel)}
                      className="sticky left-0 z-10 flex h-16 w-[220px] shrink-0 items-center gap-2.5 border-r border-slate-800 bg-[#080c15] px-3 text-left transition hover:bg-slate-900"
                    >
                      <div className="flex h-9 w-9 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-slate-950">
                        {channel.logo ? (
                          <img
                            src={channel.logo}
                            alt={channel.name}
                            loading="lazy"
                            decoding="async"
                            className="h-full w-full object-contain p-1"
                          />
                        ) : (
                          <Tv2 className="h-4 w-4 text-slate-600" />
                        )}
                      </div>
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-xs font-semibold text-slate-100">
                          {channel.name}
                        </p>
                        <div className="mt-0.5 flex items-center gap-1.5">
                          <span className="inline-flex items-center gap-1 text-[10px] text-sky-400">
                            <Play className="h-2.5 w-2.5 fill-current" /> Canlı
                          </span>
                          {hasArchive && (
                            <span className="rounded bg-emerald-500/15 px-1 text-[9px] font-bold text-emerald-300">
                              ↺ {channel.catchupDays || 7}G
                            </span>
                          )}
                        </div>
                      </div>
                    </button>

                    {/* Timeline Programs */}
                    <div
                      className="relative h-16 shrink-0"
                      style={{ width: `${totalWidth}px` }}
                    >
                      {hourMarks.map((ts) => (
                        <div
                          key={`${channel.id}-${ts}`}
                          className="pointer-events-none absolute bottom-0 top-0 border-l border-slate-800/40"
                          style={{
                            left: `${((ts - windowStart) / WINDOW_SEC) * totalWidth}px`,
                          }}
                        />
                      ))}
                      {programs.length === 0 ? (
                        <div className="flex h-full items-center px-4 text-[11px] text-slate-600">
                          Program rehberi bilgisi yok
                        </div>
                      ) : (
                        programs.map((prog) => {
                          const clampedStart = Math.max(prog.startTs, windowStart);
                          const clampedEnd = Math.min(prog.endTs, windowStart + WINDOW_SEC);
                          if (clampedEnd <= clampedStart) return null;

                          const leftPx = ((clampedStart - windowStart) / WINDOW_SEC) * totalWidth;
                          const slotPx = ((clampedEnd - clampedStart) / WINDOW_SEC) * totalWidth;
                          const widthPx = Math.max(3, slotPx - 2);
                          const compact = widthPx < 78;
                          const isNow = prog.startTs <= nowTs && prog.endTs > nowTs;
                          const isPast = prog.endTs <= nowTs;
                          const canReplay = hasArchive && (isPast || isNow);

                          return (
                            <button
                              key={prog.id}
                              disabled={!canReplay && !isNow}
                              onClick={() => {
                                if (canReplay) {
                                  void playCatchupProgram(channel, prog, 0);
                                } else if (isNow) {
                                  void playLiveChannel(channel);
                                }
                              }}
                              style={{ left: `${leftPx}px`, width: `${widthPx}px` }}
                              className={`absolute bottom-1.5 top-1.5 overflow-hidden rounded-lg border text-left transition ${
                                compact ? 'px-0.5 py-1' : 'px-2.5 py-1.5'
                              } ${
                                isNow
                                  ? 'border-sky-500/60 bg-sky-500/15 hover:bg-sky-500/25'
                                  : canReplay
                                    ? 'border-emerald-500/35 bg-emerald-500/10 hover:bg-emerald-500/20'
                                    : 'border-slate-800 bg-slate-900/60 opacity-70 cursor-default'
                              }`}
                              title={`${prog.title} (${formatClock(prog.startTs)} – ${formatClock(
                                prog.endTs,
                              )})`}
                            >
                              {!compact && (
                                <>
                                  <div className="flex items-center justify-between gap-1 text-[10px]">
                                    <span className="font-mono text-slate-400">
                                      {formatClock(prog.startTs)}
                                    </span>
                                    {canReplay && (
                                      <RotateCcw className="h-2.5 w-2.5 shrink-0 text-emerald-300" />
                                    )}
                                  </div>
                                  <p className="truncate text-xs font-semibold text-slate-100">
                                    {prog.title}
                                  </p>
                                </>
                              )}
                            </button>
                          );
                        })
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
