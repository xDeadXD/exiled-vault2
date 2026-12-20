import { SelectField } from "@/components/ui/SelectField";
import { PoeButton, PoeCloseButton, PoePanel, PoePlate, PoeInputWell } from "@/components/poe2";
import { useEffect, useRef, useState } from "react";
import { ClipboardPaste, Coins, Sparkles } from "lucide-react";
import { CurrencyGlyph } from "@/components/ui/CurrencyPill";
import { sanitizeUserError } from "@/lib/errors";
import { rarityTextClass } from "@/components/items/PoEItemTooltip";
import { parsePoe2ClipboardText } from "@/lib/clipboardParser";
import { parseClipboardItemText } from "@/lib/merchant";
import type {
  MerchantTradeRecord,
  PurchasePrefillDraft,
  RichItemMetadata,
} from "@/types/app";

interface PurchaseCaptureModalProps {
  league: string;
  compactHud?: boolean;
  prefillItem?: RichItemMetadata | null;
  prefillDraft?: PurchasePrefillDraft | null;
  initialError?: string | null;
  editingTrade?: MerchantTradeRecord | null;
  onSavePurchase: (payload: {
    league: string;
    itemName: string;
    itemBaseType: string;
    itemCategory: string;
    rarity: string;
    stackSize: number;
    priceAmount: number;
    priceCurrency: string;
    counterparty?: string;
    itemJson: string;
    source: string;
    notes: string;
  }) => Promise<void>;
  onUpdateTrade?: (payload: {
    id: number;
    itemName: string;
    itemBaseType: string;
    itemCategory: string;
    rarity: string;
    stackSize: number;
    priceAmount: number;
    priceCurrency: string;
    notes: string;
  }) => Promise<void>;
  onClose: () => void;
}

const CURRENCY_CHOICES = [
  { id: "exalt", label: "Exalt", glyph: "exalt" as const },
  { id: "divine", label: "Divine", glyph: "divine" as const },
  { id: "chaos", label: "Chaos", glyph: "chaos" as const },
  { id: "annul", label: "Annul", glyph: "annul" as const },
];

const RARITIES = ["Rare", "Unique", "Currency", "Magic", "Normal", "Gem"];

export function PurchaseCaptureModal({
  league,
  compactHud = false,
  prefillItem = null,
  prefillDraft = null,
  initialError = null,
  editingTrade = null,
  onSavePurchase,
  onUpdateTrade,
  onClose,
}: PurchaseCaptureModalProps) {
  const isEditing = Boolean(editingTrade);

  const [itemName, setItemName] = useState(
    editingTrade?.itemName ?? prefillItem?.name ?? prefillDraft?.itemName ?? "",
  );
  const [itemBaseType, setItemBaseType] = useState(
    editingTrade?.itemBaseType ??
      prefillItem?.baseType ??
      prefillDraft?.itemBaseType ??
      prefillDraft?.itemName ??
      "",
  );
  const [itemCategory, setItemCategory] = useState(
    editingTrade?.itemCategory ?? prefillItem?.category ?? prefillDraft?.itemCategory ?? "Other",
  );
  const [rarity, setRarity] = useState(
    editingTrade?.rarity ?? prefillItem?.rarity ?? prefillDraft?.rarity ?? "Rare",
  );
  const [stackSize, setStackSize] = useState(
    String(editingTrade?.stackSize ?? prefillItem?.stackSize ?? 1),
  );
  const [priceAmount, setPriceAmount] = useState(
    editingTrade
      ? String(editingTrade.priceAmount)
      : prefillDraft?.priceAmount !== undefined && prefillDraft?.priceAmount !== null
        ? String(prefillDraft.priceAmount)
        : "",
  );
  const [priceCurrency, setPriceCurrency] = useState(
    editingTrade?.priceCurrency ??
      (prefillDraft?.priceCurrency &&
      ["exalt", "divine", "chaos", "annul"].includes(prefillDraft.priceCurrency)
        ? prefillDraft.priceCurrency
        : "exalt"),
  );
  const [counterparty, setCounterparty] = useState(
    editingTrade?.counterparty ?? prefillDraft?.counterparty ?? "",
  );
  const [notes, setNotes] = useState(editingTrade?.notes ?? prefillDraft?.notes ?? "");
  const [richMeta, setRichMeta] = useState<RichItemMetadata | null>(prefillItem);
  const [showPasteBox, setShowPasteBox] = useState(false);
  const [pasteDraft, setPasteDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(initialError);

  const priceInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (prefillItem) {
      setItemName(prefillItem.name);
      setItemBaseType(prefillItem.baseType);
      setItemCategory(prefillItem.category || "Other");
      setRarity(prefillItem.rarity || "Rare");
      setStackSize(String(prefillItem.stackSize || 1));
      setRichMeta(prefillItem);
      setTimeout(() => priceInputRef.current?.focus(), 30);
    }
  }, [prefillItem]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const applyParsed = (parsed: RichItemMetadata) => {
    setItemName(parsed.name);
    setItemBaseType(parsed.baseType);
    setItemCategory(parsed.category || "Other");
    setRarity(parsed.rarity || "Rare");
    setStackSize(String(parsed.stackSize || 1));
    setRichMeta(parsed);
    setError(null);
    setShowPasteBox(false);
    setPasteDraft("");
    setTimeout(() => priceInputRef.current?.focus(), 30);
  };

  const handleReadClipboard = async () => {
    try {
      setError(null);
      const parsed = await parseClipboardItemText();
      applyParsed(parsed);
    } catch (err) {
      setError(
        sanitizeUserError(err, "Paste a PoE 2 Ctrl+C item text block below."),
      );
      setShowPasteBox(true);
    }
  };

  const handleParsePasteDraft = () => {
    const parsed = parsePoe2ClipboardText(pasteDraft);
    if (!parsed) {
      setError("Could not detect a valid PoE 2 item block (needs Item Class / Rarity).");
      return;
    }
    applyParsed(parsed);
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmedName = itemName.trim();
    if (!trimmedName) {
      setError("Enter an item name or parse from clipboard.");
      return;
    }

    // Support fast shorthand in price input like `1.5d` or `45ex` or `12c`
    let parsedPrice = Number.parseFloat(priceAmount.replace(/[^\d.]/g, ""));
    let effectiveCurrency = priceCurrency;
    const rawLower = priceAmount.trim().toLowerCase();
    if (rawLower.endsWith("d") || rawLower.endsWith("div")) effectiveCurrency = "divine";
    else if (rawLower.endsWith("ex") || rawLower.endsWith("e")) effectiveCurrency = "exalt";
    else if (rawLower.endsWith("c") || rawLower.endsWith("ch")) effectiveCurrency = "chaos";
    else if (rawLower.endsWith("an")) effectiveCurrency = "annul";

    if (!Number.isFinite(parsedPrice) || parsedPrice < 0) {
      setError("Enter a valid price paid (e.g. 45 or 1.5d).");
      return;
    }

    setSaving(true);
    setError(null);
    try {
      if (isEditing && editingTrade && onUpdateTrade) {
        await onUpdateTrade({
          id: editingTrade.id,
          itemName: trimmedName,
          itemBaseType: itemBaseType.trim() || trimmedName,
          itemCategory: itemCategory.trim() || "Other",
          rarity,
          stackSize: Math.max(1, Number.parseInt(stackSize, 10) || 1),
          priceAmount: parsedPrice,
          priceCurrency: effectiveCurrency,
          notes: notes.trim(),
        });
      } else {
        const finalMeta: RichItemMetadata = richMeta ?? {
          itemClass: "",
          rarity,
          name: trimmedName,
          baseType: itemBaseType.trim() || trimmedName,
          category: itemCategory.trim() || "Other",
          stackSize: Math.max(1, Number.parseInt(stackSize, 10) || 1),
          maxStackSize: null,
          itemLevel: null,
          quality: null,
          corrupted: false,
          properties: [],
          requirements: [],
          enchantMods: [],
          runeMods: [],
          implicitMods: [],
          fracturedMods: [],
          explicitMods: [],
          craftedMods: [],
          desecratedMods: [],
          flavourText: [],
          note: null,
        };
        await onSavePurchase({
          league,
          itemName: trimmedName,
          itemBaseType: itemBaseType.trim() || trimmedName,
          itemCategory: itemCategory.trim() || "Other",
          rarity,
          stackSize: Math.max(1, Number.parseInt(stackSize, 10) || 1),
          priceAmount: parsedPrice,
          priceCurrency: effectiveCurrency,
          counterparty: counterparty.trim() || undefined,
          itemJson: JSON.stringify(finalMeta),
          source: richMeta ? "clipboard" : prefillDraft ? "whisper" : "manual",
          notes: notes.trim(),
        });
      }
      onClose();
    } catch (err) {
      setError(sanitizeUserError(err, "Failed to save trade."));
      setSaving(false);
    }
  };

  // Compact 1-second in-game HUD capture bar (click outside backdrop dismisses cleanly to game)
  if (compactHud) {
    return (
      <div
        onMouseDown={(e) => {
          if (e.target === e.currentTarget) onClose();
        }}
        className="pointer-events-auto fixed inset-0 z-50 bg-transparent"
      >
        <div className="poe-frame poe-scroll fixed top-[64px] left-1/2 w-[560px] max-w-[92vw] -translate-x-1/2 border border-[#6E5D42] bg-[#161412]/97 p-3.5 shadow-[0_18px_42px_rgba(0,0,0,0.88)] backdrop-blur-[4px]">
        <div className="poe-strip flex items-center justify-between pb-2">
          <div className="flex items-center gap-2">
            <Coins className="h-4 w-4 text-[#D99B38]" />
            <span className="font-display text-[14px] font-semibold text-[#EDE5D5]">
              Quick Purchase Capture
            </span>
            <PoePlate>
              {league}
            </PoePlate>
          </div>
          <PoeCloseButton onClick={onClose} aria-label="Close purchase capture" />
        </div>

        <form onSubmit={(e) => void handleSubmit(e)} className="mt-2.5 flex flex-col gap-2.5">
          <div className="poe-inset flex items-center justify-between gap-2 border border-[#2A251F] bg-[#110F0D] px-3 py-2">
            <div className="min-w-0">
              <div className={`truncate text-[13px] font-semibold ${rarityTextClass(rarity)}`}>
                {itemName || "No item parsed — type item name or copy with Ctrl+C"}
              </div>
              {itemBaseType && itemBaseType !== itemName && (
                <div className="truncate text-[11px] text-[#857C6E]">{itemBaseType}</div>
              )}
            </div>
            <span className="shrink-0 text-[11px] text-[#857C6E] tabular-nums">
              ×{stackSize}
            </span>
          </div>

          <div className="flex items-center gap-2">
            <PoeInputWell
              ref={priceInputRef}
              type="text"
              value={priceAmount}
              onChange={(e) => setPriceAmount(e.target.value)}
              placeholder="Price paid (e.g. 45 or 1.5d)"
              className="poe-field h-[34px] flex-1 tabular-nums"
              autoFocus
            />

            <div className="poe-inset flex overflow-hidden border border-[#2A251F] bg-[#110F0D]">
              {CURRENCY_CHOICES.map((c) => (
                <PoeButton
                  variant={priceCurrency === c.id ? "gold" : "iron"}
                  key={c.id}
                  onClick={() => setPriceCurrency(c.id)}
                  className="h-[34px]"
                >
                  <CurrencyGlyph kind={c.glyph} size={14} />
                  <span>{c.label}</span>
                </PoeButton>
              ))}
            </div>

            <PoeButton
              variant="bronze"
              type="submit"
              disabled={saving}
              className="h-[34px]"
            >
              {saving ? "Saving..." : "Log (Enter)"}
            </PoeButton>
          </div>

          {error && <p className="text-[11.5px] text-[#E05A5A]">{error}</p>}
        </form>
        </div>
      </div>
    );
  }

  // Full modal inside main application
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/72 p-4 backdrop-blur-[2px]">
      <PoePanel
        heading={isEditing ? "Edit Trade Entry" : "Purchase Capture"}
        onClose={onClose}
        closeLabel="Close modal"
        className="poe-modal max-h-[92vh] overflow-y-auto w-full max-w-[560px]"
      >
        <div className="poe-strip flex items-center justify-between gap-2 px-5 py-2 text-[11.5px]">
          <p>Record purchases into your Merchant Ledger ({league}).</p>
          {!isEditing && <kbd>Ctrl+Shift+B</kbd>}
        </div>

        <form onSubmit={(e) => void handleSubmit(e)} className="flex flex-col gap-3.5 p-5">
          {!isEditing && (
            <div className="poe-inset flex flex-wrap items-center justify-between gap-2 border border-[#2A251F] bg-[#110F0D] px-3 py-2">
              <div className="flex items-center gap-2 text-[12px] text-[#C5BCB0]">
                <Sparkles className="h-3.5 w-3.5 text-[#D99B38]" />
                <span>
                  {richMeta
                    ? `Parsed ${richMeta.rarity} item (${richMeta.explicitMods.length + richMeta.craftedMods.length + richMeta.fracturedMods.length + richMeta.desecratedMods.length} mods captured)`
                    : "Copy an item in PoE 2 (Ctrl+C) to auto-fill name, mods & tooltip."}
                </span>
              </div>
              <div className="flex items-center gap-1.5">
                <PoeButton
                  size="xs"
                  onClick={() => void handleReadClipboard()}
                >
                  <ClipboardPaste className="h-3.5 w-3.5 text-[#C2A677]" />
                  <span>Read Clipboard</span>
                </PoeButton>
                <PoeButton
                  size="xs"
                  onClick={() => setShowPasteBox((v) => !v)}
                >
                  {showPasteBox ? "Hide Paste" : "Paste Raw Text"}
                </PoeButton>
              </div>
            </div>
          )}

          {showPasteBox && !isEditing && (
            <div className="poe-inset flex flex-col gap-2 border border-[#4A4033] bg-[#110F0D] p-2.5">
              <textarea
                rows={5}
                value={pasteDraft}
                onChange={(e) => setPasteDraft(e.target.value)}
                placeholder="Paste PoE 2 Ctrl+C item text here (Item Class / Rarity / Mods)..."
                className="poe-input-well poe-field w-full resize-none font-mono"
              />
              <div className="flex justify-end">
                <PoeButton
                  variant="bronze"
                  onClick={handleParsePasteDraft}
                >
                  Parse Item Text
                </PoeButton>
              </div>
            </div>
          )}

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
                Item Name
              </label>
              <PoeInputWell
                type="text"
                value={itemName}
                onChange={(e) => setItemName(e.target.value)}
                placeholder="e.g. Astramentis or Bramble Band"
                className="poe-field h-[34px] w-full"
              />
            </div>

            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
                Base Type
              </label>
              <PoeInputWell
                type="text"
                value={itemBaseType}
                onChange={(e) => setItemBaseType(e.target.value)}
                placeholder="e.g. Stellar Amulet / Breach Ring"
                className="poe-field h-[34px] w-full"
              />
            </div>
          </div>

          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
                Rarity
              </label>
              <SelectField
                ariaLabel="Rarity"
                wrapperClassName="w-full"
                value={rarity}
                onChange={setRarity}
                options={RARITIES.map((r) => ({ value: r, label: r }))}
              />
            </div>

            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
                Category
              </label>
              <PoeInputWell
                type="text"
                value={itemCategory}
                onChange={(e) => setItemCategory(e.target.value)}
                placeholder="Uniques, Accessories..."
                className="poe-field h-[34px] w-full"
              />
            </div>

            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
                Quantity
              </label>
              <PoeInputWell
                type="number"
                min={1}
                value={stackSize}
                onChange={(e) => setStackSize(e.target.value)}
                className="poe-field h-[34px] w-full tabular-nums text-right"
              />
            </div>
          </div>

          {/* Price Paid + Currency Selector */}
          <div>
            <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
              Price Paid
            </label>
            <div className="flex flex-wrap items-center gap-2">
              <PoeInputWell
                ref={priceInputRef}
                type="text"
                value={priceAmount}
                onChange={(e) => setPriceAmount(e.target.value)}
                placeholder="Amount (e.g. 45 or 2.5d)"
                className="poe-field h-[36px] flex-1 min-w-[140px] tabular-nums"
              />
              <div className="poe-inset flex overflow-hidden border border-[#2A251F] bg-[#110F0D]">
                {CURRENCY_CHOICES.map((c) => (
                  <PoeButton
                    variant={priceCurrency === c.id ? "gold" : "iron"}
                    key={c.id}
                    onClick={() => setPriceCurrency(c.id)}
                    className="h-[36px]"
                  >
                    <CurrencyGlyph kind={c.glyph} size={15} />
                    <span>{c.label}</span>
                  </PoeButton>
                ))}
              </div>
            </div>
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
                Seller / Counterparty (Optional)
              </label>
              <PoeInputWell
                type="text"
                value={counterparty}
                onChange={(e) => setCounterparty(e.target.value)}
                placeholder="Seller character or account..."
                className="poe-field h-[34px] w-full"
              />
            </div>

            <div>
              <label className="mb-1 block text-[11.5px] font-medium text-[#C5BCB0]">
                Notes (Optional)
              </label>
              <PoeInputWell
                type="text"
                value={notes}
                onChange={(e) => setNotes(e.target.value)}
                placeholder="Crafting base, flip target, build upgrade..."
                className="poe-field h-[34px] w-full"
              />
            </div>
          </div>

          {error && (
            <div className="poe-inset border border-[#5C2B2B] bg-[#281414] px-3 py-2 text-[12px] text-[#E08A8A]">
              {error}
            </div>
          )}

          <div className="flex items-center justify-end gap-2 border-t border-[#2A251F] pt-3">
            <PoeButton
              onClick={onClose}
            >
              Cancel
            </PoeButton>
            <PoeButton
              variant="bronze"
              type="submit"
              disabled={saving}
            >
              {saving ? "Saving..." : isEditing ? "Save Changes" : "Save Purchase"}
            </PoeButton>
          </div>
        </form>
      </PoePanel>
    </div>
  );
}
