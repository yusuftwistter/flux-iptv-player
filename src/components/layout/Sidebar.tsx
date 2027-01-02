import React from 'react';
import { useShallow } from 'zustand/react/shallow';
import {
  CalendarClock,
  Clapperboard,
  Film,
  Grid2x2,
  Home,
  RefreshCw,
  Server,
  Settings,
  Sparkles,
  Tv2,
} from 'lucide-react';
import { useAppStore, type NavTab } from '@/store/useAppStore';
import { SidebarUpdate } from '@/components/layout/SidebarUpdate';
import logoImg from '@/assets/logo.png';

const CONTENT_TABS = new Set<NavTab>(['live', 'epg', 'multiview', 'vod', 'series']);

const NAV_ITEMS: { id: NavTab; label: string; icon: React.ReactNode }[] = [
  { id: 'home', label: 'Ana Sayfa', icon: <Home className="h-4 w-4" /> },
  { id: 'live', label: 'Canlı TV', icon: <Tv2 className="h-4 w-4" /> },
  { id: 'epg', label: 'TV Rehberi (EPG)', icon: <CalendarClock className="h-4 w-4" /> },
  { id: 'multiview', label: 'Çoklu Ekran', icon: <Grid2x2 className="h-4 w-4" /> },
  { id: 'vod', label: 'Filmler (VOD)', icon: <Film className="h-4 w-4" /> },
  { id: 'series', label: 'Diziler', icon: <Clapperboard className="h-4 w-4" /> },
  { id: 'profiles', label: 'Profiller', icon: <Server className="h-4 w-4" /> },
  { id: 'settings', label: 'Ayarlar', icon: <Settings className="h-4 w-4" /> },
];

export const Sidebar: React.FC = () => {
  const {
    activeTab,
    setActiveTab,
    setLiveOnlyCatchup,
    profiles,
    activeProfileId,
    setActiveProfile,
    syncProfile,
    syncingProfileId,
    playerEngineType,
    setAiPaletteOpen,
  } = useAppStore(
    useShallow((s) => ({
      activeTab: s.activeTab,
      setActiveTab: s.setActiveTab,
      setLiveOnlyCatchup: s.setLiveOnlyCatchup,
      profiles: s.profiles,
      activeProfileId: s.activeProfileId,
      setActiveProfile: s.setActiveProfile,
      syncProfile: s.syncProfile,
      syncingProfileId: s.syncingProfileId,
      playerEngineType: s.player.engine,
      setAiPaletteOpen: s.setAiPaletteOpen,
    })),
  );

  const activeProfile = profiles.find((p) => p.id === activeProfileId);

  return (
    <aside className="app-sidebar flex h-full w-64 shrink-0 flex-col border-r border-slate-800/80">
      {/* Brand Header */}
      <div className="flex items-center gap-3 px-5 py-5">
        <img
          src={logoImg}
          alt="Flux IPTV Player"
          className="h-10 w-10 shrink-0 rounded-xl object-cover shadow-lg shadow-sky-500/20"
        />
        <h1 className="truncate text-[16px] font-bold tracking-tight text-white">
          Flux IPTV Player
        </h1>
      </div>

      {/* AI Assistant Quick Launch */}
      <div className="mx-3 mb-3">
        <button
          onClick={() => setAiPaletteOpen(true)}
          className="ai-pill-btn flex w-full items-center justify-between rounded-xl px-3.5 py-2.5 text-xs font-semibold text-sky-100 transition"
        >
          <span className="flex items-center gap-2">
            <Sparkles className="h-3.5 w-3.5 text-sky-300" />
            AI Asistan
          </span>
          <kbd className="rounded bg-slate-950/70 px-1.5 py-0.5 font-mono text-[10px] text-sky-300 ring-1 ring-sky-400/25">
            Ctrl+K
          </kbd>
        </button>
      </div>

      {/* Active Profile Switcher */}
      <div className="mx-3 mb-4 rounded-xl border border-slate-800 bg-slate-900/70 p-2.5">
        <div className="mb-1.5 flex items-center justify-between text-[10px] font-semibold uppercase tracking-wider text-slate-400">
          <span>Aktif Kaynak</span>
          {activeProfile && (
            <button
              onClick={() => void syncProfile(activeProfile.id)}
              disabled={syncingProfileId !== null}
              className="flex items-center gap-1 text-sky-400 hover:text-sky-300 disabled:opacity-50"
              title="Listeyi Yenile"
            >
              <RefreshCw
                className={`h-3 w-3 ${
                  syncingProfileId === activeProfile.id ? 'animate-spin' : ''
                }`}
              />
              Yenile
            </button>
          )}
        </div>
        {profiles.length > 0 ? (
          <select
            value={activeProfileId ?? ''}
            onChange={(e) => void setActiveProfile(e.target.value)}
            className="w-full rounded-lg border border-slate-700/80 bg-slate-950 px-2.5 py-1.5 text-xs font-medium text-slate-100 outline-none focus:border-sky-500"
          >
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        ) : (
          <button
            onClick={() => setActiveTab('profiles')}
            className="w-full rounded-lg bg-sky-500/15 py-1.5 text-xs font-semibold text-sky-300 ring-1 ring-sky-500/30 hover:bg-sky-500/25"
          >
            + Profil Ekle
          </button>
        )}
      </div>

      {/* Main Navigation */}
      <nav className="min-h-0 flex-1 space-y-1 overflow-y-auto px-3">
        {NAV_ITEMS.map((item) => {
          const active = activeTab === item.id;
          const locked = profiles.length === 0 && CONTENT_TABS.has(item.id);
          return (
            <button
              key={item.id}
              disabled={locked}
              title={locked ? 'Önce bir profil ekleyin' : item.label}
              onClick={() => {
                if (locked) return;
                if (item.id === 'live') {
                  setLiveOnlyCatchup(false);
                }
                setActiveTab(item.id);
              }}
              className={`flex w-full items-center gap-3 rounded-xl px-3.5 py-2.5 text-sm font-medium transition disabled:cursor-not-allowed disabled:opacity-40 ${
                active
                  ? 'bg-gradient-to-r from-sky-500/20 to-indigo-500/10 text-sky-300 ring-1 ring-sky-500/30'
                  : 'text-slate-400 hover:bg-slate-800/60 hover:text-slate-100'
              }`}
            >
              <span className={active ? 'text-sky-400' : 'text-slate-500'}>{item.icon}</span>
              {item.label}
            </button>
          );
        })}
      </nav>

      <SidebarUpdate />

      {/* Footer Engine Status */}
      <div className="border-t border-slate-800/80 p-4">
        <div className="flex items-center justify-between rounded-xl bg-slate-900/80 px-3 py-2 text-[11px]">
          <span className="text-slate-400">Oynatıcı Motoru</span>
          <span
            className={`font-mono font-semibold ${
              playerEngineType === 'libmpv' ? 'text-emerald-400' : 'text-amber-300'
            }`}
          >
            {playerEngineType === 'libmpv' ? 'libmpv GPU' : 'Web Yedek'}
          </span>
        </div>
      </div>
    </aside>
  );
};
