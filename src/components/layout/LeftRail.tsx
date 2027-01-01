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
import "@/components/poe2/navigation.css";
import { WaystoneTier15Icon } from "@/components/ui/WaystoneTier15Icon";
import { useAppStore } from "@/store/useAppStore";
import type { RouteId } from "@/types/app";

interface RailItem {
  id: RouteId;
  label: string;
  caption?: string;
  icon: ComponentType<{ size: number }>;
  iconSize?: number;
}

const TOP_ROUTES: RailItem[] = [
  { id: "home", label: "Home", icon: Home },
  { id: "economy", label: "Economy", icon: Scale },
  { id: "stash", label: "Stash Tracker", caption: "Stash", icon: Briefcase },
  { id: "character", label: "Character & Mapping", caption: "Character", icon: User },
  { id: "campaign", label: "Campaign Guide", caption: "Campaign", icon: Map },
  { id: "query", label: "Complex Query Builder", caption: "Query", icon: ClipboardList },
];

const BOTTOM_ROUTES: RailItem[] = [
  { id: "waystone", label: "Waystone Regex", caption: "Regex", icon: WaystoneTier15Icon, iconSize: 20 },
  { id: "trade", label: "Trade & Price Check Hub", caption: "Trade", icon: Gavel },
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
        className="poe-rail-tab font-poe"
      >
        <Icon aria-hidden="true" size={item.iconSize ?? 18} />
        <span>{item.caption ?? item.label}</span>
      </button>
    );
  };

  return (
    <nav
      aria-label="Primary navigation"
      className="poe-rail poe-scroll"
    >
      <div>{TOP_ROUTES.map(renderItem)}</div>
      <div>
        {BOTTOM_ROUTES.map(renderItem)}
      </div>
    </nav>
  );
}
