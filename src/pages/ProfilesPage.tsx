import React, { useRef, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import {
  CalendarClock,
  CheckCircle2,
  Eye,
  EyeOff,
  FileUp,
  Globe,
  Pencil,
  Plus,
  RefreshCw,
  Save,
  Server,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react';
import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
import { DEFAULT_FLUX_USER_AGENT, useAppStore } from '@/store/useAppStore';
import { isTauriRuntime } from '@/services/api';
import { formatExpiryDate } from '@/utils/format';
import type { Profile } from '@/types/iptv';

type SourceFormMode = 'xtream' | 'm3u_url' | 'm3u_file';

const DEFAULT_UA = DEFAULT_FLUX_USER_AGENT;

const UA_PRESETS = [
  { label: `Otomatik — ${DEFAULT_UA} (Önerilen)`, value: DEFAULT_UA },
  {
    label: 'Chrome Desktop (Yedek Uyumluluk)',
    value:
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
  },
  { label: 'IPTV Smarters Pro', value: 'IPTVSmartersPro' },
  { label: 'VLC Media Player', value: 'VLC/3.0.20 LibVLC/3.0.20' },
  { label: 'TiviMate', value: 'TiviMate/4.7.0 (Linux; Android 11)' },
];

export const ProfilesPage: React.FC = () => {
  const {
    profiles,
    activeProfileId,
    setActiveProfile,
    createProfile,
    updateProfile,
    createDemoProfile,
    deleteProfile,
    syncProfile,
    syncEpg,
    updateProfileOffset,
    syncingProfileId,
    syncingEpg,
    showToast,
  } = useAppStore(
    useShallow((s) => ({
      profiles: s.profiles,
      activeProfileId: s.activeProfileId,
      setActiveProfile: s.setActiveProfile,
      createProfile: s.createProfile,
      updateProfile: s.updateProfile,
      createDemoProfile: s.createDemoProfile,
      deleteProfile: s.deleteProfile,
      syncProfile: s.syncProfile,
      syncEpg: s.syncEpg,
      updateProfileOffset: s.updateProfileOffset,
      syncingProfileId: s.syncingProfileId,
      syncingEpg: s.syncingEpg,
      showToast: s.showToast,
    })),
  );

  const formRef = useRef<HTMLDivElement | null>(null);

  const [editingId, setEditingId] = useState<string | null>(null);
  const [mode, setMode] = useState<SourceFormMode>('xtream');
  const [name, setName] = useState('');
  const [serverUrl, setServerUrl] = useState('');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [streamFormat, setStreamFormat] = useState<'ts' | 'm3u8'>('ts');
  const [m3uUrl, setM3uUrl] = useState('');
  const [epgUrl, setEpgUrl] = useState('');
  const [userAgent, setUserAgent] = useState(DEFAULT_UA);
  const [offsetMin, setOffsetMin] = useState(0);
  const [submitting, setSubmitting] = useState(false);

  const resetForm = () => {
    setEditingId(null);
    setMode('xtream');
    setName('');
    setServerUrl('');
    setUsername('');
    setPassword('');
    setShowPassword(false);
    setStreamFormat('ts');
    setM3uUrl('');
    setEpgUrl('');
    setUserAgent(DEFAULT_UA);
    setOffsetMin(0);
  };

  const startEditing = (p: Profile) => {
    setEditingId(p.id);
    const srcMode: SourceFormMode =
      p.sourceType === 'm3u_url' || p.sourceType === 'm3u_file' ? p.sourceType : 'xtream';
    setMode(srcMode);
    setName(p.name);
    setServerUrl(p.serverUrl ?? '');
    setUsername(p.username ?? '');
    setPassword(p.password ?? '');
    setShowPassword(false);
    setStreamFormat(p.streamFormat === 'm3u8' ? 'm3u8' : 'ts');
    setM3uUrl(p.m3uUrl ?? '');
    setEpgUrl(p.epgUrl ?? '');
    setUserAgent(p.userAgent?.trim() ? p.userAgent : DEFAULT_UA);
    setOffsetMin(p.epgOffsetMinutes ?? 0);
    formRef.current?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  };

  const pickM3uFile = async () => {
    if (!isTauriRuntime()) {
      showToast('Yerel dosya seçimi masaüstü uygulamasında aktiftir.', 'info');
      return;
    }
    const selected = await openFileDialog({
      multiple: false,
      filters: [{ name: 'IPTV Oynatma Listesi', extensions: ['m3u', 'm3u8'] }],
    });
    if (typeof selected === 'string') {
      setM3uUrl(selected);
      if (!name) {
        const base =
          selected.split(/[\\/]/).pop()?.replace(/\.(m3u8?|txt)$/i, '') ?? 'M3U Listem';
        setName(base);
      }
    }
  };

  const saveForm = async (autoSync: boolean) => {
    if (!name.trim()) {
      showToast('Lütfen bir profil adı girin.', 'error');
      return;
    }
    setSubmitting(true);
    try {
      const payload = {
        name: name.trim(),
        sourceType: mode,
        serverUrl: mode === 'xtream' ? serverUrl.trim() : undefined,
        username: mode === 'xtream' ? username.trim() : undefined,
        password: mode === 'xtream' ? password.trim() : undefined,
        streamFormat: mode === 'xtream' ? streamFormat : ('m3u8' as const),
        m3uUrl: mode !== 'xtream' ? m3uUrl.trim() : undefined,
        epgUrl: epgUrl.trim() || undefined,
        userAgent: userAgent.trim() || DEFAULT_UA,
        epgOffsetMinutes: offsetMin,
      };

      if (editingId) {
        await updateProfile({ id: editingId, ...payload }, autoSync);
      } else {
        await createProfile(payload, autoSync);
      }
      resetForm();
    } catch (err) {
      showToast(`Profil kaydedilemedi: ${String(err)}`, 'error');
    } finally {
      setSubmitting(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    await saveForm(true);
  };

  return (
    <div className="h-full overflow-y-auto p-6 lg:p-8">
      <div className="mx-auto max-w-5xl">
        <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
          <div>
            <h2 className="text-2xl font-bold text-white">IPTV Profilleri & Kaynaklar</h2>
            <p className="mt-1 text-xs text-slate-400">
              Xtream Codes API veya M3U / M3U8 listelerinizi yönetin. Catch-up ve EPG bilgileri
              otomatik olarak çözümlenir.
            </p>
          </div>
          <button
            onClick={() => void createDemoProfile()}
            className="flex items-center gap-2 rounded-xl bg-gradient-to-r from-emerald-500/20 to-sky-500/20 px-4 py-2.5 text-xs font-semibold text-emerald-300 ring-1 ring-emerald-500/40 transition hover:from-emerald-500/30 hover:to-sky-500/30"
          >
            <Sparkles className="h-4 w-4" />
            Demo Test Profili Oluştur (Catch-up & VOD)
          </button>
        </div>

        {/* Add / Edit Source Card */}
        <div
          ref={formRef}
          className={`mb-8 rounded-2xl border p-6 transition ${
            editingId
              ? 'border-amber-500/50 bg-amber-500/5'
              : 'border-slate-800 bg-slate-900/60'
          }`}
        >
          {editingId && (
            <div className="mb-4 flex items-center justify-between rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-2.5">
              <span className="flex items-center gap-2 text-xs font-semibold text-amber-300">
                <Pencil className="h-3.5 w-3.5" />
                Profil Düzenleniyor: {name}
              </span>
              <button
                type="button"
                onClick={resetForm}
                className="flex items-center gap-1 rounded-lg bg-slate-900/80 px-2.5 py-1 text-xs font-medium text-slate-300 hover:text-white"
              >
                <X className="h-3.5 w-3.5" />
                Vazgeç
              </button>
            </div>
          )}

          <div className="mb-5 flex flex-wrap gap-2">
            {(
              [
                { id: 'xtream', label: 'Xtream Codes API', icon: <Server className="h-3.5 w-3.5" /> },
                { id: 'm3u_url', label: 'M3U / M3U8 URL', icon: <Globe className="h-3.5 w-3.5" /> },
                {
                  id: 'm3u_file',
                  label: 'Yerel M3U Dosyası',
                  icon: <FileUp className="h-3.5 w-3.5" />,
                },
              ] as const
            ).map((tab) => (
              <button
                key={tab.id}
                type="button"
                onClick={() => setMode(tab.id)}
                className={`flex items-center gap-2 rounded-xl px-4 py-2 text-xs font-semibold transition ${
                  mode === tab.id
                    ? 'bg-sky-500 text-slate-950 shadow'
                    : 'bg-slate-950 text-slate-400 ring-1 ring-slate-800 hover:text-slate-200'
                }`}
              >
                {tab.icon}
                {tab.label}
              </button>
            ))}
          </div>

          <form
            onSubmit={(e) => void handleSubmit(e)}
            className="grid grid-cols-1 gap-4 md:grid-cols-2"
          >
            <div>
              <label className="mb-1.5 block text-xs font-medium text-slate-300">Profil Adı</label>
              <input
                type="text"
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="Örn: Ana IPTV Hesabım"
                className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white placeholder-slate-500 outline-none focus:border-sky-500"
              />
            </div>

            {mode === 'xtream' ? (
              <>
                <div>
                  <label className="mb-1.5 block text-xs font-medium text-slate-300">
                    Sunucu URL (http://domain:port)
                  </label>
                  <input
                    type="text"
                    required
                    value={serverUrl}
                    onChange={(e) => setServerUrl(e.target.value)}
                    placeholder="http://tv.saglayici.com:8080"
                    className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white placeholder-slate-500 outline-none focus:border-sky-500"
                  />
                </div>
                <div>
                  <label className="mb-1.5 block text-xs font-medium text-slate-300">
                    Kullanıcı Adı
                  </label>
                  <input
                    type="text"
                    required
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
                  />
                </div>
                <div>
                  <label className="mb-1.5 block text-xs font-medium text-slate-300">Şifre</label>
                  <div className="relative">
                    <input
                      type={showPassword ? 'text' : 'password'}
                      required
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      className="w-full rounded-xl border border-slate-800 bg-slate-950 py-2.5 pl-3.5 pr-10 text-xs text-white outline-none focus:border-sky-500"
                    />
                    <button
                      type="button"
                      onClick={() => setShowPassword((v) => !v)}
                      className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-lg p-1 text-slate-400 transition hover:bg-slate-800 hover:text-white"
                      title={showPassword ? 'Şifreyi Gizle' : 'Şifreyi Göster'}
                    >
                      {showPassword ? (
                        <EyeOff className="h-4 w-4" />
                      ) : (
                        <Eye className="h-4 w-4" />
                      )}
                    </button>
                  </div>
                </div>
                <div>
                  <label className="mb-1.5 block text-xs font-medium text-slate-300">
                    Canlı Yayın Formatı
                  </label>
                  <select
                    value={streamFormat}
                    onChange={(e) => setStreamFormat(e.target.value as 'ts' | 'm3u8')}
                    className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
                  >
                    <option value="ts">MPEG-TS (.ts) — Önerilen (libmpv ile en hızlı)</option>
                    <option value="m3u8">HLS (.m3u8) — Adaptif Akış</option>
                  </select>
                </div>
              </>
            ) : mode === 'm3u_url' ? (
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  M3U / M3U8 Linki
                </label>
                <input
                  type="text"
                  required
                  value={m3uUrl}
                  onChange={(e) => setM3uUrl(e.target.value)}
                  placeholder="https://example.com/playlist.m3u8"
                  className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white placeholder-slate-500 outline-none focus:border-sky-500"
                />
              </div>
            ) : (
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  Yerel M3U Dosyası
                </label>
                <div className="flex gap-2">
                  <input
                    type="text"
                    required
                    value={m3uUrl}
                    onChange={(e) => setM3uUrl(e.target.value)}
                    placeholder="C:\Users\...\liste.m3u8"
                    className="flex-1 rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
                  />
                  <button
                    type="button"
                    onClick={() => void pickM3uFile()}
                    className="rounded-xl bg-slate-800 px-3.5 text-xs font-semibold text-slate-200 hover:bg-slate-700"
                  >
                    Gözat
                  </button>
                </div>
              </div>
            )}

            <div>
              <label className="mb-1.5 block text-xs font-medium text-slate-300">
                Özel XMLTV EPG URL (Opsiyonel — .xml veya .xml.gz)
              </label>
              <input
                type="text"
                value={epgUrl}
                onChange={(e) => setEpgUrl(e.target.value)}
                placeholder="Boş bırakılırsa otomatik algılanır"
                className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white placeholder-slate-500 outline-none focus:border-sky-500"
              />
            </div>

            <div>
              <label className="mb-1.5 block text-xs font-medium text-slate-300">
                User-Agent (Sunucu Uyumluluğu)
              </label>
              <select
                value={
                  UA_PRESETS.some((p) => p.value === userAgent) ? userAgent : DEFAULT_UA
                }
                onChange={(e) => setUserAgent(e.target.value)}
                className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
              >
                {UA_PRESETS.map((preset) => (
                  <option key={preset.label} value={preset.value}>
                    {preset.label}
                  </option>
                ))}
              </select>
            </div>

            <div>
              <label className="mb-1.5 block text-xs font-medium text-slate-300">
                EPG / Catch-up Saat Ofseti (Dakika)
              </label>
              <input
                type="number"
                value={offsetMin}
                onChange={(e) => setOffsetMin(Number(e.target.value))}
                step={30}
                className="w-full rounded-xl border border-slate-800 bg-slate-950 px-3.5 py-2.5 text-xs text-white outline-none focus:border-sky-500"
              />
            </div>

            <div className="flex flex-wrap items-center gap-3 md:col-span-2">
              <button
                type="submit"
                disabled={submitting}
                className="flex items-center gap-2 rounded-xl bg-sky-500 px-6 py-2.5 text-xs font-bold text-slate-950 shadow-lg shadow-sky-500/20 transition hover:bg-sky-400 disabled:opacity-50"
              >
                {editingId ? <Save className="h-4 w-4" /> : <Plus className="h-4 w-4" />}
                {submitting
                  ? 'Bağlanıyor & Senkronize Ediliyor...'
                  : editingId
                    ? 'Değişiklikleri Kaydet & Listeyi Çek'
                    : 'Kaydet ve Listeyi Çek'}
              </button>

              {editingId && (
                <>
                  <button
                    type="button"
                    disabled={submitting}
                    onClick={() => void saveForm(false)}
                    className="flex items-center gap-2 rounded-xl bg-slate-800 px-4 py-2.5 text-xs font-semibold text-slate-200 transition hover:bg-slate-700 disabled:opacity-50"
                  >
                    <Save className="h-3.5 w-3.5" />
                    Sadece Kaydet
                  </button>
                  <button
                    type="button"
                    onClick={resetForm}
                    className="rounded-xl px-4 py-2.5 text-xs font-medium text-slate-400 hover:text-white"
                  >
                    İptal
                  </button>
                </>
              )}
            </div>
          </form>
        </div>

        {/* Saved Profiles List */}
        <h3 className="mb-3 text-sm font-bold uppercase tracking-wider text-slate-400">
          Kayıtlı Profiller ({profiles.length})
        </h3>
        <div className="space-y-3">
          {profiles.map((p) => {
            const isActive = p.id === activeProfileId;
            const isSyncing = syncingProfileId === p.id;
            const isEditing = editingId === p.id;

            return (
              <div
                key={p.id}
                className={`rounded-2xl border p-5 transition ${
                  isEditing
                    ? 'border-amber-500/60 bg-amber-500/10'
                    : isActive
                      ? 'border-sky-500/50 bg-sky-500/5'
                      : 'border-slate-800 bg-slate-900/50'
                }`}
              >
                <div className="flex flex-wrap items-start justify-between gap-4">
                  <div>
                    <div className="flex items-center gap-2.5">
                      <h4 className="text-base font-bold text-white">{p.name}</h4>
                      <span className="rounded-md bg-slate-800 px-2 py-0.5 font-mono text-[10px] uppercase text-sky-300">
                        {p.sourceType}
                      </span>
                      {isActive && (
                        <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2 py-0.5 text-[10px] font-bold text-emerald-300">
                          <CheckCircle2 className="h-3 w-3" /> Aktif
                        </span>
                      )}
                    </div>
                    <p className="mt-1 font-mono text-xs text-slate-400">
                      {p.sourceType === 'xtream'
                        ? `${p.serverUrl} (${p.username})`
                        : p.m3uUrl}
                    </p>
                    {p.accountInfo && (
                      <div className="mt-2 flex flex-wrap gap-3 text-[11px] text-slate-400">
                        <span>
                          Durum:{' '}
                          <strong className="text-emerald-400">
                            {p.accountInfo.status === 'Active'
                              ? 'Aktif'
                              : p.accountInfo.status === 'Expired'
                                ? 'Süresi Dolmuş'
                                : p.accountInfo.status === 'Disabled' ||
                                    p.accountInfo.status === 'Banned'
                                  ? 'Devre Dışı'
                                  : p.accountInfo.status}
                          </strong>
                        </span>
                        <span>
                          Bitiş:{' '}
                          <strong className="text-slate-200">
                            {formatExpiryDate(p.accountInfo.expDate)}
                          </strong>
                        </span>
                        {p.accountInfo.maxConnections && (
                          <span>
                            Bağlantı:{' '}
                            <strong className="text-slate-200">
                              {p.accountInfo.activeCons ?? '0'} / {p.accountInfo.maxConnections}
                            </strong>
                          </span>
                        )}
                      </div>
                    )}
                  </div>

                  <div className="flex flex-wrap items-center gap-2">
                    {!isActive && (
                      <button
                        onClick={() => void setActiveProfile(p.id)}
                        className="rounded-xl bg-sky-500/15 px-3 py-2 text-xs font-semibold text-sky-300 ring-1 ring-sky-500/30 hover:bg-sky-500/25"
                      >
                        Seç
                      </button>
                    )}
                    <button
                      onClick={() => startEditing(p)}
                      className="flex items-center gap-1.5 rounded-xl bg-amber-500/15 px-3 py-2 text-xs font-semibold text-amber-300 ring-1 ring-amber-500/30 transition hover:bg-amber-500/25"
                      title="Profili Düzenle"
                    >
                      <Pencil className="h-3.5 w-3.5" />
                      Düzenle
                    </button>
                    <button
                      onClick={() => void syncProfile(p.id)}
                      disabled={isSyncing}
                      className="flex items-center gap-1.5 rounded-xl bg-slate-800 px-3 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50"
                    >
                      <RefreshCw className={`h-3.5 w-3.5 ${isSyncing ? 'animate-spin' : ''}`} />
                      Listeyi Güncelle
                    </button>
                    <button
                      onClick={() => void syncEpg(p.id)}
                      disabled={syncingEpg}
                      className="flex items-center gap-1.5 rounded-xl bg-slate-800 px-3 py-2 text-xs font-semibold text-emerald-300 hover:bg-slate-700 disabled:opacity-50"
                    >
                      <CalendarClock className="h-3.5 w-3.5" />
                      EPG Çek
                    </button>
                    <select
                      value={p.epgOffsetMinutes}
                      onChange={(e) => void updateProfileOffset(p.id, Number(e.target.value))}
                      className="rounded-xl border border-slate-700 bg-slate-950 px-2.5 py-2 text-xs text-slate-300"
                      title="EPG & Catch-up Saat Farkı"
                    >
                      {[-180, -120, -60, 0, 60, 120, 180].map((m) => (
                        <option key={m} value={m}>
                          EPG {m >= 0 ? `+${m}` : m} dk
                        </option>
                      ))}
                    </select>
                    <button
                      onClick={() => void deleteProfile(p.id)}
                      className="rounded-xl bg-rose-500/10 p-2 text-rose-400 hover:bg-rose-500/20"
                      title="Profili Sil"
                    >
                      <Trash2 className="h-4 w-4" />
                    </button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
};
