/** The screenshot shortcut, as the app stores it (`CmdOrCtrl+Shift+2`) and as the Mac writes it (`⌘⇧2`). */

const MODIFIER_SYMBOLS: Record<string, string> = {
  CMDORCTRL: "⌘",
  CMDORCONTROL: "⌘",
  COMMANDORCONTROL: "⌘",
  COMMANDORCTRL: "⌘",
  CMD: "⌘",
  COMMAND: "⌘",
  SUPER: "⌘",
  META: "⌘",
  CTRL: "⌃",
  CONTROL: "⌃",
  ALT: "⌥",
  OPTION: "⌥",
  SHIFT: "⇧",
};

const KEY_SYMBOLS: Record<string, string> = {
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Backquote: "`",
};

/** `CmdOrCtrl+Shift+2` → `⌘⇧2`, in the accelerator's own order (the app's menu line matches). */
export function shortcutSymbols(accelerator: string): string {
  return accelerator
    .split("+")
    .map((part) => {
      const p = part.trim();
      const mod = MODIFIER_SYMBOLS[p.toUpperCase()];
      if (mod) return mod;
      const key = p.replace(/^(Key|Digit)(?=.)/, "");
      return KEY_SYMBOLS[key] ?? key;
    })
    .join("");
}

const MODIFIER_KEYS = new Set(["Meta", "Control", "Alt", "Shift", "CapsLock", "Fn", "OS"]);

/**
 * The accelerator a key press records, or null while it isn't one yet: a modifier alone, or a
 * key without ⌘, ⌃ or ⌥ (that would take the key from every app). The key is the physical one
 * (`code`), so ⇧2 records `2`, not `@`.
 */
export function shortcutFromKey(e: {
  key: string;
  code: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}): string | null {
  if (MODIFIER_KEYS.has(e.key) || !e.code) return null;
  if (!e.metaKey && !e.ctrlKey && !e.altKey) return null;
  const key = e.code.replace(/^(Key|Digit)(?=.)/, "");
  const parts: string[] = [];
  if (e.metaKey) parts.push("CmdOrCtrl");
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  parts.push(key);
  return parts.join("+");
}
