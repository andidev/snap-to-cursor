import { useId, type ReactNode } from "react";
import { ClipboardIcon, FolderIcon } from "../ui";
import { useT } from "../i18n";

export type GoesTo = "clipboard" | "folder";

/**
 * A screenshot's Goes to: Clipboard | the save folder. The editor and Settings share it: Settings
 * as a pill, the editors' dark bar (`variant="bar"`) in the shape of its tool buttons, with what
 * each choice does in its tooltip.
 */
export function GoesToToggle({
  goesTo,
  folderName,
  onChange,
  label,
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
  const t = useT();
  const group = useId();
  const bar = variant === "bar";
  const option = (value: GoesTo, icon: ReactNode, text: string) => (
    <label
      title={hints?.[value]}
      className={`flex cursor-pointer items-center gap-1 text-[12px] transition-colors has-[:checked]:font-semibold has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-cursor ${
        bar
          ? "h-[26px] cursor-default rounded-md px-[7px] text-hud-fg hover:bg-hud-hover has-[:checked]:bg-hud-on has-[:checked]:text-hud-on-fg has-[:checked]:hover:bg-hud-on"
          : "rounded-full px-2.5 text-muted has-[:checked]:bg-card has-[:checked]:text-ink has-[:checked]:shadow-[0_0_0_0.5px_var(--color-line)]"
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
      aria-label={label ?? t("editor-goes-to")}
      className={bar ? "flex items-center gap-0.5" : "flex h-7 rounded-full bg-[#eceef1] p-[3px]"}
    >
      {option("clipboard", <ClipboardIcon />, t("editor-clipboard"))}
      {option("folder", <FolderIcon />, folderName)}
    </div>
  );
}
