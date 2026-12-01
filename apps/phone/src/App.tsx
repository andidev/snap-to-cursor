import { useEffect, useState } from "react";
import { connectEvents, tokenWasPresented, type ConnectionState, type PendingRequest } from "./api";
import { ConnectionBadge } from "./ConnectionBadge";
import { RequestCard } from "./RequestCard";
import { SendSection } from "./SendSection";
import { describeFailure, OLD_PAIRING_MESSAGE, type DeliverySettings } from "./errors";

/** How long an answered card stays visible after success. */
const FINISHED_LINGER_MS = 4000;

export default function App() {
  const [pending, setPending] = useState<PendingRequest[]>([]);
  // Cards the user has worked on stay mounted whatever the pending list says, so a
  // confirmation or "gone" message is never lost to an early SSE update.
  const [touched, setTouched] = useState<PendingRequest[]>([]);
  const [conn, setConn] = useState<ConnectionState>("reconnecting");

  const [delivery, setDelivery] = useState<DeliverySettings | null>(null);

  useEffect(() => connectEvents(setPending, setConn, setDelivery), []);

  const touch = (req: PendingRequest) =>
    setTouched((t) => (t.some((r) => r.id === req.id) ? t : [...t, req]));
  const drop = (id: string) => setTouched((t) => t.filter((r) => r.id !== id));
  const finish = (id: string) => setTimeout(() => drop(id), FINISHED_LINGER_MS);

  const pendingIds = new Set(pending.map((p) => p.id));
  const extra = touched.filter((t) => !pendingIds.has(t.id));
  const cards = [...pending, ...extra];

  return (
    <main className="mx-auto flex min-h-screen max-w-md flex-col gap-4 p-6">
      <header className="flex items-center justify-between">
        <h1 className="text-xl font-semibold">SnapToCursor</h1>
        <ConnectionBadge state={conn} />
      </header>
      {conn === "unpaired" && (
        <p role="alert" className="text-red-600">
          {tokenWasPresented() ? OLD_PAIRING_MESSAGE : describeFailure({ status: 401 })}
        </p>
      )}
      {cards.length === 0 && conn !== "unpaired" && (
        <p className="mt-8 text-center text-gray-500">
          No requests right now. When an agent asks for a photo or video, it shows up here.
        </p>
      )}
      {cards.map((r) => (
        <RequestCard
          key={r.id}
          request={r}
          gone={!pendingIds.has(r.id)}
          onTouched={() => touch(r)}
          onFinished={() => finish(r.id)}
          onDismiss={() => drop(r.id)}
        />
      ))}
      <SendSection conn={conn} delivery={delivery} onDelivery={setDelivery} />
    </main>
  );
}
