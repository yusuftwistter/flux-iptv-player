import React, { useEffect, useRef } from 'react';
import { Sidebar } from '@/components/layout/Sidebar';
import { VideoPlayerOverlay } from '@/components/player/VideoPlayerOverlay';
import { AiCommandPalette } from '@/components/ai/AiCommandPalette';
import { HomePage } from '@/pages/HomePage';
import { LiveTvPage } from '@/pages/LiveTvPage';
import { EpgGridPage } from '@/pages/EpgGridPage';
import { MultiViewPage } from '@/pages/MultiViewPage';
import { VodPage } from '@/pages/VodPage';
import { SeriesPage } from '@/pages/SeriesPage';
import { ProfilesPage } from '@/pages/ProfilesPage';
import { SettingsPage } from '@/pages/SettingsPage';
import { useWindowHidden } from '@/hooks/useWindowHidden';
import { playerEngine } from '@/player/engine';
import { useAppStore } from '@/store/useAppStore';

export const App: React.FC = () => {
  const {
    activeTab,
    profiles,
    isPlayerOpen,
    settings,
    isAiPaletteOpen,
    setAiPaletteOpen,
    bootstrap,
    toast,
    clearToast,
  } = useAppStore();
  const windowHidden = useWindowHidden();
  const resumeAfterHideRef = useRef(false);

  useEffect(() => {
    void bootstrap();
  }, [bootstrap]);

  // Taskbar minimize/hide must stop playback. The window can disappear while the app still thinks it is open.
  useEffect(() => {
    const state = useAppStore.getState();
    if (windowHidden) {
      if (state.isPlayerOpen && !state.player.paused) {
        resumeAfterHideRef.current = true;
        void playerEngine.setPaused(true);
      }
      return;
    }
    if (!resumeAfterHideRef.current) return;
    resumeAfterHideRef.current = false;
    if (useAppStore.getState().isPlayerOpen) {
      void playerEngine.setPaused(false);
    }
  }, [windowHidden]);

  // Apply selected theme attribute to document root
  useEffect(() => {
    const theme = settings.theme || 'aurora';
    document.documentElement.setAttribute('data-theme', theme);
  }, [settings.theme]);

  // Global Ctrl+K shortcut for AI Command & Discovery Palette
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        if (!isPlayerOpen) {
          setAiPaletteOpen(!isAiPaletteOpen);
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [isAiPaletteOpen, isPlayerOpen, setAiPaletteOpen]);

  return (
    <div className="relative h-screen w-screen overflow-hidden bg-transparent">
      {/* Main Application Chrome — hidden completely when fullscreen/active transparent libmpv stage is open */}
      {!isPlayerOpen && (
        <div className="app-shell flex h-full w-full min-h-0 min-w-0 overflow-hidden text-slate-100">
          <Sidebar />
          <main className="app-main min-h-0 min-w-0 flex-1 overflow-hidden">
            {(activeTab === 'home' ||
              (profiles.length === 0 &&
                activeTab !== 'profiles' &&
                activeTab !== 'settings')) && <HomePage />}
            {profiles.length > 0 && activeTab === 'live' && <LiveTvPage />}
            {profiles.length > 0 && activeTab === 'epg' && <EpgGridPage />}
            {profiles.length > 0 && activeTab === 'multiview' && <MultiViewPage />}
            {profiles.length > 0 && activeTab === 'vod' && <VodPage />}
            {profiles.length > 0 && activeTab === 'series' && <SeriesPage />}
            {activeTab === 'profiles' && <ProfilesPage />}
            {activeTab === 'settings' && <SettingsPage />}
          </main>
        </div>
      )}

      {/* AI Command & Discovery Palette (Ctrl+K) */}
      {!isPlayerOpen && <AiCommandPalette />}

      {/* Video Player Overlay (Transparent stage over native libmpv GPU surface or Web HLS fallback) */}
      <VideoPlayerOverlay />

      {/* Global Toast Notification */}
      {toast && (
        <div
          onClick={clearToast}
          className={`fixed bottom-6 right-6 z-[80] max-w-md cursor-pointer rounded-2xl border px-4 py-3 text-xs font-medium shadow-2xl backdrop-blur-xl transition ${
            toast.type === 'error'
              ? 'border-rose-500/50 bg-rose-950/90 text-rose-200'
              : toast.type === 'success'
                ? 'border-emerald-500/50 bg-emerald-950/90 text-emerald-200'
                : 'border-sky-500/50 bg-slate-900/95 text-sky-200'
          }`}
        >
          {toast.message}
        </div>
      )}
    </div>
  );
};

export default App;
