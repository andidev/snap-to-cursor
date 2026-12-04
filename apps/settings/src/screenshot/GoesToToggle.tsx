import { useId, type ReactNode } from "react";
import { ClipboardIcon, FolderIcon } from "../ui";

export type GoesTo = "clipboard" | "folder";

/**
 * A screenshot's Goes to: Clipboard | the save folder. The editor and Settings share it: Settings
 * as a pill, the editor's bar (`variant="bar"`) in the shape of its tool buttons, with what each
 * choice does in its tooltip.
 */
export function GoesToToggle({
  goesTo,
  folderName,
  onChange,
  label = "Goes to",
  variant = "pill",
  hints,
}: {
  goesTo: GoesTo;
  folderName: string;
  onChange: (g: GoesTo) => void;
  /** The radio group's accessible name. */
  label?: string;
  variant?: "pill" | "bar";
  /** Each choice's tooltip. */
  hints?: Record<GoesTo, string>;
}) {
  const group = useId();
  const bar = variant === "bar";
  const option = (value: GoesTo, icon: ReactNode, text: string) => (
    <label
      title={hints?.[value]}
      className={`flex cursor-pointer items-center gap-1 px-2.5 text-[12px] text-muted transition-colors has-[:checked]:bg-white has-[:checked]:font-semibold has-[:checked]:text-ink has-[:checked]:shadow-[0_0_0_0.5px_var(--color-line)] has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-cursor ${
        bar ? "cursor-default rounded-[7px] py-1" : "rounded-full"
      }`}
    >
      <input
        type="radio"
        name={group}
        value={value}
        checked={goesTo === value}
        onChange={() => onChange(value)}
        className="sr-only"
      />
      <span className="shrink-0">{icon}</span>
      <span className="max-w-[160px] truncate">{text}</span>
    </label>
  );
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className={bar ? "flex gap-0.5 rounded-[9px] bg-[#eceef1] p-[3px]" : "flex h-7 rounded-full bg-[#eceef1] p-[3px]"}
    >
      {option("clipboard", <ClipboardIcon />, "Clipboard")}
      {option("folder", <FolderIcon />, folderName)}
    </div>
  );
}
