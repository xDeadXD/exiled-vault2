import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import { resolveAssetUrl } from "@/lib/assets";

interface AssetImageProps {
  src: string | null | undefined;
  alt: string;
  width?: number;
  height?: number;
  className?: string;
  fallback?: ReactNode;
  draggable?: boolean;
  loading?: "eager" | "lazy";
}

/**
 * Unified cached PoE 2 artwork component.
 * Routes allowed URLs through the hardened Rust `evasset` disk cache in Tauri runtime
 * (or the Vite dev proxy in browser preview) and gracefully renders `fallback` on load error
 * so broken browser image icons never appear.
 */
export function AssetImage({
  src,
  alt,
  width,
  height,
  className = "",
  fallback = null,
  draggable = false,
  loading = "lazy",
}: AssetImageProps) {
  const resolved = resolveAssetUrl(src);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [resolved]);

  if (!resolved || failed) {
    return <>{fallback}</>;
  }

  return (
    <img
      src={resolved}
      alt={alt}
      width={width}
      height={height}
      loading={loading}
      decoding="async"
      draggable={draggable}
      onError={() => setFailed(true)}
      className={className}
    />
  );
}
