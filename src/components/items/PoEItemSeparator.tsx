import { useState } from "react";
import { resolveTooltipArt } from "@/lib/assets";
import { resolveItemFrame, type ItemFrameProps } from "./PoEItemNameplate";

export function PoEItemSeparator({ item }: { item: ItemFrameProps }) {
  const frame = resolveItemFrame(item);
  const url = resolveTooltipArt(frame.divider);
  const [failed, setFailed] = useState("");
  return (
    <div aria-hidden className="mx-auto my-px flex h-2 w-[240px] max-w-[76%] shrink-0 items-center">
      {url && url !== failed ? <img src={url} alt="" className="block w-full" onError={() => setFailed(url)} /> :
        <div className="h-px w-full" style={{ background: `linear-gradient(90deg, transparent, ${frame.palette.metalPrimary}, transparent)` }} />}
    </div>
  );
}
