import { useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import { resolveAssetUrl } from "@/lib/assets";

const FAILED_URL_TTL_MS = 60_000;
const recentFailedUrls = new Map<string, number>();

function isRecentlyFailed(url: string): boolean {
  const ts = recentFailedUrls.get(url);
  if (ts === undefined) return false;
  if (Date.now() - ts > FAILED_URL_TTL_MS) {
    recentFailedUrls.delete(url);
    return false;
  }
  return true;
}

export function clearFailedAssetUrlMemory(urls?: string[]): void {
  if (!urls || urls.length === 0) {
    recentFailedUrls.clear();
    return;
  }
  for (const raw of urls) {
    const resolved = resolveAssetUrl(raw);
    if (resolved) recentFailedUrls.delete(resolved);
  }
}

interface AssetImageProps {
  src: string | null | undefined;
  /** Optional ordered fallback URLs tried sequentially if `src` fails to load. */
  fallbackUrls?: readonly (string | null | undefined)[];
  alt: string;
  width?: number;
  height?: number;
  className?: string;
  fallback?: ReactNode;
  draggable?: boolean;
  loading?: "eager" | "lazy";
  /** Increment to retry previously failed candidate URLs explicitly. */
  retryNonce?: number;
  onLoaded?: () => void;
  onExhausted?: () => void;
}

/**
 * Unified cached PoE 2 artwork component.
 * Routes allowed URLs through the hardened Rust `evasset` disk cache in Tauri runtime
 * (or the Vite dev proxy in browser preview), advances sequentially through validated
 * `fallbackUrls` on load error with brief failure memory and zero infinite retry, and
 * gracefully renders `fallback` once all sources are exhausted.
 */
export function AssetImage({
  src,
  fallbackUrls,
  alt,
  width,
  height,
  className = "",
  fallback = null,
  draggable = false,
  loading = "lazy",
  retryNonce = 0,
  onLoaded,
  onExhausted,
}: AssetImageProps) {
  const fallbackKey = fallbackUrls ? fallbackUrls.filter(Boolean).join("|") : "";
  const candidates = useMemo(() => {
    const list: string[] = [];
    const seen = new Set<string>();
    const rawList = [src, ...(fallbackUrls ?? [])];
    for (const raw of rawList) {
      const resolved = resolveAssetUrl(raw);
      if (resolved && !seen.has(resolved)) {
        seen.add(resolved);
        list.push(resolved);
      }
    }
    return list;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [src, fallbackKey]);

  const identityKey = `${candidates.join("|")}::${retryNonce}`;

  const computeInitialIndex = () => {
    if (retryNonce > 0) return 0;
    const firstFresh = candidates.findIndex((u) => !isRecentlyFailed(u));
    return firstFresh >= 0 ? firstFresh : candidates.length;
  };

  const [activeIndex, setActiveIndex] = useState<number>(computeInitialIndex);

  useEffect(() => {
    if (retryNonce > 0) {
      for (const u of candidates) recentFailedUrls.delete(u);
      setActiveIndex(0);
    } else {
      const firstFresh = candidates.findIndex((u) => !isRecentlyFailed(u));
      setActiveIndex(firstFresh >= 0 ? firstFresh : candidates.length);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [identityKey]);

  const activeUrl = activeIndex >= 0 && activeIndex < candidates.length ? candidates[activeIndex] : "";

  useEffect(() => {
    if (!activeUrl && onExhausted) {
      onExhausted();
    }
  }, [activeUrl, onExhausted]);

  if (!activeUrl) {
    return <>{fallback}</>;
  }

  const handleError = () => {
    recentFailedUrls.set(activeUrl, Date.now());
    let next = activeIndex + 1;
    while (next < candidates.length && retryNonce === 0 && isRecentlyFailed(candidates[next])) {
      next += 1;
    }
    setActiveIndex(next);
  };

  const handleLoad = (e: React.SyntheticEvent<HTMLImageElement>) => {
    const img = e.currentTarget;
    if (img.naturalWidth === 0 || img.naturalHeight === 0) {
      handleError();
      return;
    }
    if (typeof img.decode === "function") {
      void img.decode().then(
        () => onLoaded?.(),
        () => handleError(),
      );
    } else {
      onLoaded?.();
    }
  };

  return (
    <img
      src={activeUrl}
      alt={alt}
      width={width}
      height={height}
      loading={loading}
      decoding="async"
      draggable={draggable}
      onLoad={handleLoad}
      onError={handleError}
      className={className}
    />
  );
}
