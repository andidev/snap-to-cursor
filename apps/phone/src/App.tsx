import { useEffect, useRef, useState } from "react";
import { connectEvents, type ConnectionState, type PendingRequest } from "./api";
import { ConnectionBadge } from "./ConnectionBadge";
import { RequestCard } from "./RequestCard";
import { describeFailure } from "./errors";

/** How long an answered card stays visible after the Mac drops it from the pending list. */
const FINISHED_LINGER_MS = 4000;

export default function App() {
  const [pending, setPending] = useState<PendingRequest[]>([]);
  const [finished, setFinished] = useState<PendingRequest[]>([]);
  const [conn, setConn] = useState<ConnectionState>("reconnecting");
  const known = useRef<Map<string, PendingRequest>>(new Map());

  useEffect(
    () =>
      connectEvents((list) => {
        known.current = new Map(list.map((r) => [r.id, r]));
        setPending(list);
      }, setConn),
    [],
  );

  const markFinished = (id: string) => {
    const req = known.current.get(id);
    if (!req) return;
    setFinished((f) => (f.some((r) => r.id === id) ? f : [...f, req]));
    setTimeout(() => setFinished((f) => f.filter((r) => r.id !== id)), FINISHED_LINGER_MS);
  };

  const lingering = finished.filter((f) => !pending.some((p) => p.id === f.id));
  const cards = [...pending, ...lingering];

  return (
    <main className="mx-auto flex min-h-screen max-w-md flex-col gap-4 p-6">
      <header className="flex items-center justify-between">
        <h1 className="text-xl font-semibold">SnapToCursor</h1>
        <ConnectionBadge state={conn} />
      </header>
      {conn === "unpaired" && (
        <p role="alert" className="text-red-600">
          {describeFailure({ status: 401 })}
        </p>
      )}
      {cards.length === 0 && conn !== "unpaired" && (
        <p className="mt-8 text-center text-gray-500">
          No requests right now. When an agent asks for a photo or video, it shows up here.
        </p>
      )}
      {cards.map((r) => (
        <RequestCard key={r.id} request={r} onFinished={() => markFinished(r.id)} />
      ))}
    </main>
  );
}
