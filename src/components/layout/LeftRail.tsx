import type { ComponentType } from "react";
import {
  Briefcase,
  ClipboardList,
  Gavel,
  Home,
  Map,
  Scale,
  Settings,
  User,
} from "lucide-react";
import { RailActiveFiligree } from "@/components/ornaments/RailActiveFiligree";
import { useAppStore } from "@/store/useAppStore";
import type { RouteId } from "@/types/app";

interface RailItem {
  id: RouteId;
  label: string;
  icon: ComponentType<{ className?: string }>;
}

const TOP_ROUTES: RailItem[] = [
  { id: "home", label: "Home", icon: Home },
  { id: "economy", label: "Economy", icon: Scale },
  { id: "stash", label: "Stash Tracker", icon: Briefcase },
  { id: "character", label: "Character & Mapping", icon: User },
  { id: "campaign", label: "Campaign Guide", icon: Map },
  { id: "query", label: "Complex Query Builder", icon: ClipboardList },
];

const BOTTOM_ROUTES: RailItem[] = [
  { id: "trade", label: "Trade & Price Check Hub", icon: Gavel },
  { id: "settings", label: "Settings", icon: Settings },
];

export function LeftRail() {
  const activeRoute = useAppStore((s) => s.activeRoute);
  const setActiveRoute = useAppStore((s) => s.setActiveRoute);

  const renderItem = (item: RailItem) => {
    const Icon = item.icon;
    const isActive = activeRoute === item.id;

    return (
      <button
        key={item.id}
        type="button"
        title={item.label}
        aria-label={item.label}
        aria-current={isActive ? "page" : undefined}
        onClick={() => setActiveRoute(item.id)}
        className={`group relative flex h-[44px] w-[48px] items-center justify-center transition-colors ${
          isActive
            ? "bg-gradient-to-r from-[#453B2D] via-[#3E362A] to-[#332C22] text-[#EDE5D5]"
            : "text-[#857C6E] hover:bg-[#1C1915] hover:text-[#C5BCB0]"
        }`}
      >
        {isActive && <RailActiveFiligree />}
        <Icon className="relative z-10 h-[18px] w-[18px]" />
      </button>
    );
  };

  return (
    <nav
      aria-label="Primary navigation"
      className="relative z-20 flex h-full w-[48px] shrink-0 flex-col justify-between border-r border-[#2A251F] bg-[#141210] py-2"
    >
      <div className="flex flex-col gap-0.5">{TOP_ROUTES.map(renderItem)}</div>
      <div className="flex flex-col gap-0.5 border-t border-[#2A251F]/70 pt-2">
        {BOTTOM_ROUTES.map(renderItem)}
      </div>
    </nav>
  );
}
