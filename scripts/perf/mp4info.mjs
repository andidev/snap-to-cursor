// Video track of an MP4: size, frames (stsz), duration (mdhd), fps, distinct frame durations (stts).
import { readFileSync } from "node:fs";
const CONT = new Set(["moov", "trak", "mdia", "minf", "stbl"]);
function walk(b, s, e, out, inVideo) {
  while (s + 8 <= e) {
    let size = b.readUInt32BE(s); const type = b.toString("latin1", s + 4, s + 8); let h = 8;
    if (size === 1) { size = Number(b.readBigUInt64BE(s + 8)); h = 16; } else if (size === 0) size = e - s;
    if (type === "trak") { const t = {}; walk(b, s + h, s + size, t, false); if (t.vide) Object.assign(out, t); }
    else if (CONT.has(type)) walk(b, s + h, s + size, out, inVideo);
    else if (type === "hdlr") out[b.toString("latin1", s + h + 8, s + h + 12)] = true;
    else if (type === "mdhd") { const v = b[s + h]; const o = s + h + 4 + (v ? 16 : 8); out.timescale = b.readUInt32BE(o); out.duration = v ? Number(b.readBigUInt64BE(o + 4)) : b.readUInt32BE(o + 4); }
    else if (type === "stsz") out.frames = b.readUInt32BE(s + h + 8);
    else if (type === "tkhd") { out.w = b.readUInt32BE(s + size - 8) >>> 16; out.h = b.readUInt32BE(s + size - 4) >>> 16; }
    else if (type === "stts") { const n = b.readUInt32BE(s + h + 4); out.stts = []; for (let i = 0; i < n; i++) out.stts.push([b.readUInt32BE(s + h + 8 + i * 8), b.readUInt32BE(s + h + 12 + i * 8)]); }
    s += size;
  }
}
for (const f of process.argv.slice(2)) {
  const b = readFileSync(f); const o = {}; walk(b, 0, b.length, o, false);
  const secs = o.duration / o.timescale;
  const durs = {}; for (const [n, d] of o.stts) durs[Math.round(d / o.timescale * 1000)] = (durs[Math.round(d / o.timescale * 1000)] ?? 0) + n;
  const top = Object.entries(durs).sort((a, c) => c[1] - a[1]).slice(0, 4).map(([d, n]) => `${d}ms×${n}`).join(" ");
  console.log(`${f.split(/[\/]/).slice(-2, -1)[0]} ${o.w}x${o.h} ${o.frames} frames ${secs.toFixed(1)} s ${(o.frames / secs).toFixed(1)} fps; ${top}; ${(b.length / secs * 8 / 1e6).toFixed(2)} Mbit/s`);
}
