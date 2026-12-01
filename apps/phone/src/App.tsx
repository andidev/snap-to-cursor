import { useState } from "react";
import { authHeader, NOT_PAIRED_MESSAGE } from "./api";

type Status =
  | { kind: "idle" }
  | { kind: "uploading"; percent: number }
  | { kind: "saved"; name: string }
  | { kind: "error"; message: string };

const MAX_UPLOAD_BYTES = 1_073_741_824;

function upload(file: File, onProgress: (percent: number) => void): Promise<string> {
  return new Promise((resolve, reject) => {
    const auth = authHeader();
    if (!auth) {
      reject(new Error(NOT_PAIRED_MESSAGE));
      return;
    }
    const xhr = new XMLHttpRequest();
    xhr.open("POST", "/api/upload");
    xhr.setRequestHeader("Authorization", auth);
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) onProgress(Math.round((e.loaded / e.total) * 100));
    };
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) resolve(file.name);
      else if (xhr.status === 401) reject(new Error(NOT_PAIRED_MESSAGE));
      else reject(new Error(`Upload failed: HTTP ${xhr.status} ${xhr.responseText}`.trim()));
    };
    xhr.onerror = () => reject(new Error("Upload failed: network error (is the Mac reachable?)"));
    xhr.ontimeout = () => reject(new Error("Upload failed: timed out"));
    xhr.onabort = () => reject(new Error("Upload failed: aborted"));
    const body = new FormData();
    body.append("file", file, file.name);
    xhr.send(body);
  });
}

function CaptureButton({
  label,
  accept,
  onFile,
}: {
  label: string;
  accept: string;
  onFile: (file: File) => void;
}) {
  return (
    <label className="block w-full cursor-pointer rounded-2xl bg-blue-600 px-6 py-8 text-center text-2xl font-semibold text-white active:bg-blue-700">
      {label}
      <input
        type="file"
        accept={accept}
        capture="environment"
        className="sr-only"
        onChange={(e) => {
          const file = e.target.files?.[0];
          e.target.value = "";
          if (file) onFile(file);
        }}
      />
    </label>
  );
}

export default function App() {
  const [status, setStatus] = useState<Status>({ kind: "idle" });

  const send = (file: File) => {
    if (file.size > MAX_UPLOAD_BYTES) {
      setStatus({ kind: "error", message: "File is larger than the 1 GB limit; nothing was sent." });
      return;
    }
    setStatus({ kind: "uploading", percent: 0 });
    upload(file, (percent) => setStatus({ kind: "uploading", percent }))
      .then((name) => setStatus({ kind: "saved", name }))
      .catch((err: unknown) =>
        setStatus({ kind: "error", message: err instanceof Error ? err.message : String(err) }),
      );
  };

  return (
    <main className="mx-auto flex min-h-screen max-w-md flex-col justify-center gap-6 p-6">
      <h1 className="text-center text-xl font-semibold">SnapToCursor</h1>
      <CaptureButton label="Take photo" accept="image/*" onFile={send} />
      <CaptureButton label="Record video" accept="video/*" onFile={send} />
      <p role="status" className="min-h-8 text-center text-lg">
        {status.kind === "uploading" && `Uploading… ${status.percent}%`}
        {status.kind === "saved" && `Saved (${status.name})`}
        {status.kind === "error" && <span className="text-red-600">{status.message}</span>}
      </p>
    </main>
  );
}
