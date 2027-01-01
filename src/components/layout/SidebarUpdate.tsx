import React, { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { Download, Loader2, RefreshCw } from 'lucide-react';
import { api, isTauriRuntime } from '@/services/api';
import type { UpdateCheckResult, UpdateProgress } from '@/types/iptv';

export const SidebarUpdate: React.FC = () => {
  const [info, setInfo] = useState<UpdateCheckResult | null>(null);
  const [checking, setChecking] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);

  const refresh = async () => {
    if (!isTauriRuntime()) return;
    setChecking(true);
    try {
      setInfo(await api.checkForUpdate());
    } catch {
      setInfo({
        currentVersion: '1.0.0',
        updateAvailable: false,
        sourceReady: false,
        message: 'Güncelleme denetlenemedi.',
      });
    } finally {
      setChecking(false);
    }
  };

  useEffect(() => {
    void refresh();
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let unlisten: (() => void) | undefined;
    void listen<UpdateProgress>('update-progress', (event) => {
      setProgress(event.payload);
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, []);

  const handleInstall = async () => {
    if (!isTauriRuntime() || !info?.updateAvailable) return;
    setInstalling(true);
    try {
      await api.installUpdate();
    } catch {
      setInstalling(false);
    }
  };

  const version = info?.currentVersion ?? '1.0.0';
  const available = Boolean(info?.updateAvailable);

  return (
    <div className="mx-3 mb-2 rounded-xl border border-slate-800/80 bg-slate-900/70 px-2.5 py-2">
      <div className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <p className="truncate text-[11px] font-semibold text-slate-200">
            {available ? `Yeni sürüm ${info?.latestVersion}` : `Sürüm ${version}`}
          </p>
          <p className="truncate text-[10px] text-slate-500">
            {installing && progress
              ? `${progress.stage}${typeof progress.percent === 'number' ? ` %${progress.percent}` : ''}`
              : checking
                ? 'Denetleniyor…'
                : available
                  ? 'Kurulum için Güncelle'
                  : info?.sourceReady
                    ? 'Güncel'
                    : 'GitHub bekleniyor'}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <button
            type="button"
            onClick={() => void refresh()}
            disabled={checking || installing}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-sky-300 disabled:opacity-50"
            title="Güncellemeyi denetle"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${checking ? 'animate-spin' : ''}`} />
          </button>
          {available && (
            <button
              type="button"
              onClick={() => void handleInstall()}
              disabled={installing}
              className="flex items-center gap-1 rounded-lg bg-sky-500 px-2 py-1 text-[10px] font-bold text-slate-950 hover:bg-sky-400 disabled:opacity-60"
            >
              {installing ? <Loader2 className="h-3 w-3 animate-spin" /> : <Download className="h-3 w-3" />}
              Güncelle
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
