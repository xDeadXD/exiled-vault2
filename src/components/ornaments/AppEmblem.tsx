const APP_ICON_URL = new URL("../../../src-tauri/icons/128x128.png", import.meta.url).href;

/**
 * Official ExileVault II application icon rendered in the 36px frameless top bar.
 */
export function AppEmblem({ size = 18 }: { size?: number }) {
  return (
    <img
      src={APP_ICON_URL}
      alt="ExileVault II"
      width={size}
      height={size}
      draggable={false}
      style={{ width: `${size}px`, height: `${size}px` }}
      className="shrink-0 rounded-[3px] object-contain"
    />
  );
}
