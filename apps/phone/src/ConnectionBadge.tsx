import type { ConnectionState } from "./api";

const LABELS: Record<ConnectionState, { text: string; dot: string }> = {
  connected: { text: "Connected", dot: "bg-green-500" },
  reconnecting: { text: "Reconnecting…", dot: "bg-amber-500" },
  unpaired: { text: "Not paired", dot: "bg-red-500" },
};

export function ConnectionBadge({ state }: { state: ConnectionState }) {
  const { text, dot } = LABELS[state];
  return (
    <span role="status" className="inline-flex items-center gap-2 text-sm text-gray-600">
      <span className={`h-2.5 w-2.5 rounded-full ${dot}`} />
      {text}
    </span>
  );
}
