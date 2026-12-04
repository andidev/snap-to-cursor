import { useId, type ReactNode } from "react";
import { ClipboardIcon, FolderIcon } from "../ui";

export type GoesTo = "clipboard" | "folder";

/** A screenshot's Goes to: Clipboard | the save folder. The editor and Settings share it. */
export function GoesToToggle({
  goesTo,
  folderName,
  onChange,
  label = "Goes to",
}: {
  goesTo: GoesTo;
  folderName: string;
  onChange: (g: GoesTo) => void;
  /** The radio group's accessible name. */
  label?: string;
}) {
  const group = useId();
  const option = (value: GoesTo, icon: ReactNode, text: string) => (
    <label className="flex cursor-pointer items-center gap-1 rounded-full px-2.5 text-[12px] text-muted transition-colors has-[:checked]:bg-white has-[:checked]:font-semibold has-[:checked]:text-ink has-[:checked]:shadow-[0_0_0_0.5px_var(--color-line)] has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-cursor">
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
    <div role="radiogroup" aria-label={label} className="flex h-7 rounded-full bg-[#eceef1] p-[3px]">
      {option("clipboard", <ClipboardIcon />, "Clipboard")}
      {option("folder", <FolderIcon />, folderName)}
    </div>
  );
}
