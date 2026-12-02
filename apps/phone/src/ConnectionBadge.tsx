import type { ConnectionState } from "./api";

const LABELS: Record<ConnectionState, { text: string; dot: string }> = {
  connected: { text: "Connected", dot: "bg-ok" },
  reconnecting: { text: "Reconnecting…", dot: "bg-amber" },
  unpaired: { text: "Not paired", dot: "bg-danger" },
};

export function ConnectionBadge({ state }: { state: ConnectionState }) {
  const { text, dot } = LABELS[state];
  return (
    <span role="status" className="inline-flex shrink-0 items-center whitespace-nowrap gap-1.5 text-[13px] text-muted">
      <span className={`h-[7px] w-[7px] rounded-full ${dot}`} aria-hidden="true" />
      {text}
    </span>
  );
}
