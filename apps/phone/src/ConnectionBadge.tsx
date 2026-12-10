import type { ConnectionState } from "./api";
import { useT } from "./i18n";

const DOTS: Record<ConnectionState, string> = {
  connected: "bg-ok",
  reconnecting: "bg-amber",
  unpaired: "bg-danger",
};

export function ConnectionBadge({ state }: { state: ConnectionState }) {
  const t = useT();
  const dot = DOTS[state];
  const text = {
    connected: t("phone-connected"),
    reconnecting: t("phone-reconnecting"),
    unpaired: t("phone-not-paired"),
  }[state];
  return (
    <span role="status" className="inline-flex shrink-0 items-center whitespace-nowrap gap-1.5 text-[13px] text-muted">
      <span className={`h-[7px] w-[7px] rounded-full ${dot}`} aria-hidden="true" />
      {text}
    </span>
  );
}
