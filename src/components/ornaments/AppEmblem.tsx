import appLogoUrl from "@/assets/poe2-ui/app-logo.webp";

/**
 * Official ExileVault II application emblem rendered in the 36px frameless top bar
 * and Update dialog header.
 */
export function AppEmblem({ size = 18 }: { size?: number }) {
  return (
    <img
      src={appLogoUrl}
      alt="ExileVault II"
      width={size}
      height={size}
      draggable={false}
      style={{ width: `${size}px`, height: `${size}px` }}
      className="shrink-0 object-contain"
    />
  );
}
