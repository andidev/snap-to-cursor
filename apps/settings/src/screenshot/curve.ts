// The shape of an arrow with bends: a smooth curve through its points (from, the bends, to).
// Pure geometry in image pixels, shared by drawing, hit-testing and the editor's handles.
import type { Pt } from "./marks";

/** One stretch of the curve as a cubic Bézier: from `a` to `b`, pulled by `c1` and `c2`. */
export type Segment = { a: Pt; c1: Pt; c2: Pt; b: Pt };

/**
 * The curve through `points` (at least two), as one Bézier per stretch (a Catmull-Rom spline:
 * it passes through every point, and with two points it is the straight line between them).
 */
export function curveSegments(points: Pt[]): Segment[] {
  const out: Segment[] = [];
  for (let i = 0; i < points.length - 1; i++) {
    const p0 = points[Math.max(0, i - 1)];
    const p1 = points[i];
    const p2 = points[i + 1];
    const p3 = points[Math.min(points.length - 1, i + 2)];
    out.push({
      a: p1,
      c1: { x: p1.x + (p2.x - p0.x) / 6, y: p1.y + (p2.y - p0.y) / 6 },
      c2: { x: p2.x - (p3.x - p1.x) / 6, y: p2.y - (p3.y - p1.y) / 6 },
      b: p2,
    });
  }
  return out;
}

/** The point at `t` (0…1) along a segment. */
export function pointAt(s: Segment, t: number): Pt {
  const u = 1 - t;
  const k0 = u * u * u;
  const k1 = 3 * u * u * t;
  const k2 = 3 * u * t * t;
  const k3 = t * t * t;
  return {
    x: k0 * s.a.x + k1 * s.c1.x + k2 * s.c2.x + k3 * s.b.x,
    y: k0 * s.a.y + k1 * s.c1.y + k2 * s.c2.y + k3 * s.b.y,
  };
}

/** The curve as a polyline, `perSegment` steps per stretch, for hit-testing and bounds. */
export function sampleCurve(points: Pt[], perSegment = 16): Pt[] {
  const segs = curveSegments(points);
  const out: Pt[] = [points[0]];
  for (const s of segs) for (let i = 1; i <= perSegment; i++) out.push(pointAt(s, i / perSegment));
  return out;
}

/** The middle of each stretch, on the curve: where dragging adds a bend. */
export function bendSpots(points: Pt[]): Pt[] {
  return curveSegments(points).map((s) => pointAt(s, 0.5));
}

/**
 * The direction the curve arrives at its end (`atEnd`) or leaves its start, as the point a head
 * points away from: the nearest control point that isn't on top of the end itself.
 */
export function headFrom(points: Pt[], atEnd: boolean): Pt {
  const segs = curveSegments(points);
  const s = atEnd ? segs[segs.length - 1] : segs[0];
  const tip = atEnd ? s.b : s.a;
  const candidates = atEnd ? [s.c2, s.c1, s.a] : [s.c1, s.c2, s.b];
  return candidates.find((c) => Math.hypot(c.x - tip.x, c.y - tip.y) > 0.5) ?? candidates[candidates.length - 1];
}
