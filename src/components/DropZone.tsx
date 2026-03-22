import { FileUp, X } from "lucide-react";

interface DropOverlayProps {
  visible: boolean;
}

export function DropOverlay({ visible }: DropOverlayProps) {
  if (!visible) return null;

  return (
    <div className="pointer-events-none absolute inset-0 z-50 flex items-center justify-center bg-white/80 backdrop-blur-md">
      <div className="flex flex-col items-center gap-4 rounded-2xl border-2 border-dashed border-teal-400 bg-teal-50/60 px-20 py-14">
        <div className="rounded-xl border border-teal-200 bg-teal-100 p-4">
          <FileUp className="h-8 w-8 text-teal-600" />
        </div>
        <div className="text-center">
          <p className="text-[14px] font-medium text-teal-800">
            Drop your statement
          </p>
          <p className="mt-1 font-mono text-[11px] text-stone-500">
            pdf · png · jpg
          </p>
        </div>
      </div>
    </div>
  );
}

interface AccountTypeSelectorProps {
  filePath: string;
  onSelect: (accountType: string) => void;
  onCancel: () => void;
}

const ACCOUNT_TYPES = [
  { value: "checking", label: "Checking" },
  { value: "savings", label: "Savings" },
  { value: "credit_card", label: "Credit Card" },
] as const;

export function AccountTypeSelector({
  filePath,
  onSelect,
  onCancel,
}: AccountTypeSelectorProps) {
  const displayName = filePath.split("/").pop() || filePath;

  return (
    <div className="mx-auto max-w-2xl px-5 pb-2">
      <div className="flex items-center gap-3 rounded-xl border border-stone-200 bg-white px-4 py-3 shadow-sm">
        <div className="min-w-0 flex-1">
          <p className="truncate text-[12px]">
            <span className="text-stone-400">file:</span>{" "}
            <span className="font-mono font-medium text-stone-800">
              {displayName}
            </span>
            <span className="ml-2 text-stone-400">
              — select account type
            </span>
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {ACCOUNT_TYPES.map((t) => (
            <button
              key={t.value}
              onClick={() => onSelect(t.value)}
              className="rounded-lg border border-stone-200 bg-stone-50 px-3 py-1.5 font-mono text-[11px] text-stone-600 transition-all duration-150 hover:border-teal-400 hover:bg-teal-50 hover:text-teal-700"
            >
              {t.label}
            </button>
          ))}
          <button
            onClick={onCancel}
            className="ml-0.5 rounded-lg p-1.5 text-stone-400 transition-colors hover:bg-stone-100 hover:text-stone-600"
          >
            <X className="h-3 w-3" />
          </button>
        </div>
      </div>
    </div>
  );
}
