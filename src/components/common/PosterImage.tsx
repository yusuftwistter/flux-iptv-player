import React, { useEffect, useRef, useState } from 'react';
import { Clapperboard, Film } from 'lucide-react';

// Remember already-decoded poster URLs across tab switches so returning to Movies/Series
// renders cached posters immediately without any flash or fade-in delay.
const loadedPosterCache = new Set<string>();
const failedPosterCache = new Set<string>();

// Single shared IntersectionObserver across all poster cards (avoids creating 180-500+
// separate observers on WebKitGTK/WebView2 when scrolling large Movies/Series grids).
const observerCallbacks = new WeakMap<Element, () => void>();
let sharedObserver: IntersectionObserver | null = null;

function getSharedPosterObserver(): IntersectionObserver | null {
  if (typeof IntersectionObserver === 'undefined') return null;
  if (!sharedObserver) {
    sharedObserver = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const cb = observerCallbacks.get(entry.target);
          if (cb) {
            observerCallbacks.delete(entry.target);
            sharedObserver?.unobserve(entry.target);
            cb();
          }
        }
      },
      { rootMargin: '900px 0px' },
    );
  }
  return sharedObserver;
}

interface PosterImageProps {
  src?: string | null;
  alt: string;
  kind?: 'vod' | 'series';
  eager?: boolean;
  className?: string;
}

export const PosterImage: React.FC<PosterImageProps> = React.memo(({
  src,
  alt,
  kind = 'vod',
  eager = false,
  className = 'h-full w-full object-cover transition duration-300 group-hover:scale-105',
}) => {
  const cleanSrc = src?.trim() || '';
  const containerRef = useRef<HTMLDivElement | null>(null);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const [shouldLoad, setShouldLoad] = useState(
    () => eager || (cleanSrc.length > 0 && loadedPosterCache.has(cleanSrc)),
  );
  const [loaded, setLoaded] = useState(
    () => cleanSrc.length > 0 && loadedPosterCache.has(cleanSrc),
  );
  const [failed, setFailed] = useState(
    () => cleanSrc.length === 0 || failedPosterCache.has(cleanSrc),
  );

  useEffect(() => {
    if (!cleanSrc || failedPosterCache.has(cleanSrc)) {
      setFailed(true);
      setLoaded(false);
      return;
    }
    setFailed(false);
    if (loadedPosterCache.has(cleanSrc)) {
      setShouldLoad(true);
      setLoaded(true);
      return;
    }
    setLoaded(false);
    if (eager) {
      setShouldLoad(true);
      return;
    }

    const node = containerRef.current;
    const observer = getSharedPosterObserver();
    if (!node || !observer) {
      setShouldLoad(true);
      return;
    }

    observerCallbacks.set(node, () => setShouldLoad(true));
    observer.observe(node);
    return () => {
      observerCallbacks.delete(node);
      observer.unobserve(node);
    };
  }, [cleanSrc, eager]);

  useEffect(() => {
    const el = imgRef.current;
    if (shouldLoad && el && el.complete && el.naturalWidth > 0) {
      loadedPosterCache.add(cleanSrc);
      setLoaded(true);
    }
  }, [shouldLoad, cleanSrc]);

  const FallbackIcon = kind === 'series' ? Clapperboard : Film;

  return (
    <div ref={containerRef} className="relative h-full w-full overflow-hidden bg-slate-900/90">
      {!loaded && !failed && (
        <div className="poster-skeleton absolute inset-0 flex items-center justify-center">
          <FallbackIcon className="h-8 w-8 text-slate-700/70" />
        </div>
      )}
      {failed ? (
        <div className="flex h-full w-full items-center justify-center bg-gradient-to-b from-slate-900 to-slate-950 text-slate-700">
          <FallbackIcon className="h-10 w-10" />
        </div>
      ) : (
        shouldLoad && (
          <img
            ref={imgRef}
            src={cleanSrc}
            alt={alt}
            decoding="async"
            onLoad={() => {
              loadedPosterCache.add(cleanSrc);
              setLoaded(true);
            }}
            onError={() => {
              failedPosterCache.add(cleanSrc);
              setFailed(true);
            }}
            className={`${className} ${
              loaded ? 'opacity-100' : 'opacity-0'
            } transition-opacity duration-150`}
          />
        )
      )}
    </div>
  );
});
