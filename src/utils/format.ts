export function formatDuration(totalSeconds: number): string {
  if (!Number.isFinite(totalSeconds) || totalSeconds < 0) return '00:00';
  const secs = Math.floor(totalSeconds);
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  if (h > 0) return `${h}:${pad(m)}:${pad(s)}`;
  return `${pad(m)}:${pad(s)}`;
}

export function formatClock(unixTs: number): string {
  if (!unixTs) return '--:--';
  const d = new Date(unixTs * 1000);
  return d.toLocaleTimeString('tr-TR', { hour: '2-digit', minute: '2-digit' });
}

export function formatClockWithSeconds(unixTs: number): string {
  if (!unixTs) return '--:--:--';
  const d = new Date(unixTs * 1000);
  return d.toLocaleTimeString('tr-TR', {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
}

export function formatDayLabel(unixTs: number): string {
  const d = new Date(unixTs * 1000);
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const target = new Date(d);
  target.setHours(0, 0, 0, 0);

  const diffDays = Math.round((target.getTime() - today.getTime()) / 86400000);
  if (diffDays === 0) return 'Bugün';
  if (diffDays === -1) return 'Dün';
  if (diffDays === 1) return 'Yarın';
  return d.toLocaleDateString('tr-TR', {
    weekday: 'short',
    day: '2-digit',
    month: 'short',
  });
}

export function formatExpiryDate(expDate?: string | null): string {
  if (!expDate) return 'Süresiz / Bilinmiyor';
  const num = Number(expDate);
  if (Number.isFinite(num) && num > 100000000) {
    return new Date(num * 1000).toLocaleDateString('tr-TR', {
      year: 'numeric',
      month: 'long',
      day: 'numeric',
    });
  }
  return expDate;
}

export function computeEpgProgress(startTs: number, endTs: number, nowTs = Date.now() / 1000): number {
  if (endTs <= startTs) return 0;
  const ratio = (nowTs - startTs) / (endTs - startTs);
  return Math.max(0, Math.min(100, Math.round(ratio * 100)));
}

/**
 * Extracts a 11-char YouTube video ID from either a bare ID ("dQw4w9WgXcQ")
 * or any YouTube URL (watch?v=, youtu.be/, embed/, shorts/).
 */
export function extractYouTubeId(raw?: string | null): string | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;

  // Bare 11-character YouTube ID
  if (/^[A-Za-z0-9_-]{11}$/.test(trimmed)) {
    return trimmed;
  }

  const patterns = [
    /[?&]v=([A-Za-z0-9_-]{11})/,
    /youtu\.be\/([A-Za-z0-9_-]{11})/,
    /youtube\.com\/embed\/([A-Za-z0-9_-]{11})/,
    /youtube\.com\/shorts\/([A-Za-z0-9_-]{11})/,
  ];
  for (const re of patterns) {
    const match = trimmed.match(re);
    if (match?.[1]) return match[1];
  }
  return null;
}
