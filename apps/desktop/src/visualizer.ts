// Harmonia visualiser: 5 modes x 5 palettes rendered on Canvas2D.
// Frames arrive at ~30 fps; the loop interpolates toward them every display
// frame with attack/decay smoothing, caps DPR at 2 and pauses when hidden.

import type { SpectrumFrame, VisualizerMode, VisualizerPalette, VisualizerSettings } from "./types";

export const VISUALIZER_MODES: { id: VisualizerMode; label: string; hint: string }[] = [
  { id: "spectrum", label: "Spectrum", hint: "Sixty-four log bands with peak caps." },
  { id: "bloom", label: "Bloom", hint: "Radial petals that open with the low end." },
  { id: "ribbon", label: "Ribbon", hint: "A layered oscilloscope trace." },
  { id: "drift", label: "Drift", hint: "Particles lifted by energy and beat." },
  { id: "horizon", label: "Horizon", hint: "Spectral ridges under a lantern sun." },
];

export const VISUALIZER_PALETTES: { id: VisualizerPalette; label: string; colors: [string, string, string] }[] = [
  { id: "lantern", label: "Lantern", colors: ["#F3C969", "#FF9B6B", "#F4EDDF"] },
  { id: "tidal", label: "Tidal", colors: ["#62E0CF", "#4AA8C9", "#DCFFF8"] },
  { id: "orchid", label: "Orchid", colors: ["#B8A1FF", "#F09AE0", "#FFE8FA"] },
  { id: "coral", label: "Coral", colors: ["#FF7E6B", "#FFB56B", "#FFE7D6"] },
  { id: "mono", label: "Mono", colors: ["#F4EDDF", "#A9B9BE", "#6D7F85"] },
];

type RGB = [number, number, number];

function hexToRgb(hex: string): RGB {
  const v = hex.replace("#", "");
  return [parseInt(v.slice(0, 2), 16), parseInt(v.slice(2, 4), 16), parseInt(v.slice(4, 6), 16)];
}

function rgba(c: RGB, a: number): string {
  return `rgba(${c[0]},${c[1]},${c[2]},${Math.max(0, Math.min(1, a)).toFixed(3)})`;
}

function mix(a: RGB, b: RGB, t: number): RGB {
  return [Math.round(a[0] + (b[0] - a[0]) * t), Math.round(a[1] + (b[1] - a[1]) * t), Math.round(a[2] + (b[2] - a[2]) * t)];
}

const BAND_COUNT = 64;
const WAVE_COUNT = 128;

interface Particle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  seed: number;
  alpha: number;
}

interface Target {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
  w: number;
  h: number;
  dpr: number;
  bands: number[];
  peaks: number[];
  wave: number[];
  particles: Particle[];
}

interface PaletteRGB {
  a: RGB;
  b: RGB;
  c: RGB;
}

const DEFAULT_CONFIG: VisualizerSettings = {
  mode: "spectrum",
  palette: "lantern",
  sensitivity: 1.0,
  smoothing: 0.72,
  mirror: false,
};

function paletteRgb(id: VisualizerPalette): PaletteRGB {
  const p = VISUALIZER_PALETTES.find((x) => x.id === id) ?? VISUALIZER_PALETTES[0];
  return { a: hexToRgb(p.colors[0]), b: hexToRgb(p.colors[1]), c: hexToRgb(p.colors[2]) };
}

function makeParticles(count: number, w: number, h: number): Particle[] {
  const out: Particle[] = [];
  let seed = 1234567;
  const rnd = () => {
    seed = (seed * 1664525 + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  for (let i = 0; i < count; i++) {
    out.push({
      x: rnd() * w,
      y: rnd() * h,
      vx: (rnd() - 0.5) * 8,
      vy: -(6 + rnd() * 18),
      size: 0.8 + rnd() * 2.2,
      seed: rnd() * 100,
      alpha: 0.25 + rnd() * 0.6,
    });
  }
  return out;
}

export class VisualizerEngine {
  private targets = new Map<HTMLCanvasElement, Target>();
  private config: VisualizerSettings = { ...DEFAULT_CONFIG };
  private frame: SpectrumFrame | null = null;
  private frameAt = 0;
  private lastSignalAt = -Infinity;
  private live = false;
  private raf = 0;
  private last = 0;
  private started = 0;
  private rotation = 0;
  private beatPulse = 0;
  private energy = 0;
  private reduceMotion = false;
  onSourceChange: ((live: boolean) => void) | null = null;

  constructor() {
    this.started = performance.now();
    this.last = this.started;
    if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
      const mq = window.matchMedia("(prefers-reduced-motion: reduce)");
      this.reduceMotion = mq.matches;
      mq.addEventListener?.("change", (e) => {
        this.reduceMotion = e.matches;
      });
    }
  }

  setConfig(config: Partial<VisualizerSettings>): void {
    this.config = { ...this.config, ...config };
  }

  setSystemReduceMotion(reduce: boolean): void {
    this.reduceMotion = reduce;
  }

  getConfig(): VisualizerSettings {
    return { ...this.config };
  }

  setFrame(frame: SpectrumFrame): void {
    this.frame = frame;
    this.frameAt = performance.now();
    if (frame.beat) this.beatPulse = 1;
    this.energy += (frame.energy - this.energy) * 0.25;
    // Silence frames keep the decay moving, but they are not live audio: after
    // a short tail with no signal, return to the ambient state.
    const audible = frame.peak > 0.0005 || frame.energy > 0.0005 || frame.rms > 0.0005;
    if (audible) this.lastSignalAt = this.frameAt;
    this.setLive(this.frameAt - this.lastSignalAt < 1200);
  }

  isLive(): boolean {
    return this.live;
  }

  private setLive(live: boolean): void {
    if (this.live === live) return;
    this.live = live;
    this.onSourceChange?.(live);
  }

  attach(canvas: HTMLCanvasElement): void {
    if (this.targets.has(canvas)) return;
    const ctx = canvas.getContext("2d", { alpha: true });
    if (!ctx) return;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(1, rect.width);
    const h = Math.max(1, rect.height);
    this.targets.set(canvas, {
      canvas,
      ctx,
      w,
      h,
      dpr: 1,
      bands: new Array<number>(BAND_COUNT).fill(0),
      peaks: new Array<number>(BAND_COUNT).fill(0),
      wave: new Array<number>(WAVE_COUNT).fill(0),
      particles: makeParticles(72, w, h),
    });
    this.ensureLoop();
  }

  detach(canvas: HTMLCanvasElement): void {
    this.targets.delete(canvas);
    if (this.targets.size === 0) {
      cancelAnimationFrame(this.raf);
      this.raf = 0;
    }
  }

  destroy(): void {
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.targets.clear();
  }

  private ensureLoop(): void {
    if (!this.raf) {
      this.last = performance.now();
      this.raf = requestAnimationFrame(this.tick);
    }
  }

  private tick = (now: number): void => {
    this.raf = 0;
    if (this.targets.size === 0) return;
    const hidden = typeof document !== "undefined" && document.hidden;
    const dt = Math.min(0.05, Math.max(0, (now - this.last) / 1000));
    this.last = now;
    if (!hidden) {
      this.drawAll(dt, now);
    }
    this.raf = requestAnimationFrame(this.tick);
  };

  private ambientBands(t: number, out: number[]): void {
    for (let i = 0; i < BAND_COUNT; i++) {
      const u = i / (BAND_COUNT - 1);
      const base = (1 - u) * 0.11 + 0.025;
      const swell = 0.07 * Math.sin(t * 0.55 + u * 5.2) + 0.035 * Math.sin(t * 0.31 - i * 0.42);
      out[i] = Math.max(0, Math.min(1, base + swell + 0.018 * Math.sin(t * 1.2 + i)));
    }
  }

  private drawAll(dt: number, now: number): void {
    if (this.frame && now - this.frameAt > 900) {
      this.lastSignalAt = -Infinity;
      this.setLive(false);
    }
    const live = this.live && this.frame !== null;
    const t = (now - this.started) / 1000;
    const motion = this.reduceMotion ? 0.25 : 1;
    this.beatPulse *= Math.exp(-dt * (this.reduceMotion ? 3 : 5.6));
    this.rotation += dt * 0.055 * motion;
    if (!live) {
      this.energy += (0.06 - this.energy) * Math.min(1, dt * 1.5);
    }
    const targetBands = new Array<number>(BAND_COUNT).fill(0);
    const sensitivity = (Number.isFinite(this.config.sensitivity) ? this.config.sensitivity : 1) * 3;
    if (live && this.frame) {
      for (let i = 0; i < BAND_COUNT; i++) {
        const v = (this.frame.bands[i] ?? 0) * sensitivity;
        targetBands[i] = Math.max(0, Math.min(1, v));
      }
    } else {
      this.ambientBands(t, targetBands);
    }

    const smoothing = Math.max(0, Math.min(0.95, this.config.smoothing));
    const tau = 0.035 + smoothing * 0.34;
    const k = 1 - Math.exp(-dt / tau);
    const palette = paletteRgb(this.config.palette);

    for (const target of this.targets.values()) {
      const rect = target.canvas.getBoundingClientRect();
      if (rect.width < 2 || rect.height < 2) continue;
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      const cw = Math.round(rect.width * dpr);
      const ch = Math.round(rect.height * dpr);
      if (target.canvas.width !== cw || target.canvas.height !== ch) {
        target.canvas.width = cw;
        target.canvas.height = ch;
        if (target.particles.length === 0) target.particles = makeParticles(72, rect.width, rect.height);
      }
      target.dpr = dpr;
      target.w = rect.width;
      target.h = rect.height;

      // Interpolate bands, waveform and peaks.
      const reset = target.bands.every((b) => b === 0) && target.wave.every((w) => w === 0);
      const kk = reset ? 1 : k;
      for (let i = 0; i < BAND_COUNT; i++) {
        const goal = targetBands[i];
        target.bands[i] += (goal - target.bands[i]) * kk;
        const decay = dt * (this.reduceMotion ? 0.12 : 0.28);
        target.peaks[i] = Math.max(target.bands[i], target.peaks[i] - decay);
      }
      for (let i = 0; i < WAVE_COUNT; i++) {
        let goal = 0;
        if (live && this.frame) {
          goal = (this.frame.waveform[i] ?? 0) * sensitivity;
        } else {
          const x = i / (WAVE_COUNT - 1);
          goal = 0.12 * Math.sin(x * 9 + t * 0.7) + 0.06 * Math.sin(x * 21 - t * 0.45);
        }
        goal = Math.max(-1, Math.min(1, goal));
        target.wave[i] += (goal - target.wave[i]) * kk;
      }

      const ctx = target.ctx;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, target.w, target.h);
      ctx.save();
      ctx.globalCompositeOperation = "source-over";
      const params = {
        t,
        dt,
        live,
        motion,
        beat: Math.min(1, this.beatPulse * (0.55 + 0.45 * motion)),
        energy: Math.min(1, this.energy * (0.4 + 0.6 * motion)),
        palette,
        mirror: this.config.mirror,
        reduce: this.reduceMotion,
      };
      switch (this.config.mode) {
        case "bloom":
          this.drawBloom(ctx, target, params);
          break;
        case "ribbon":
          this.drawRibbon(ctx, target, params);
          break;
        case "drift":
          this.drawDrift(ctx, target, params);
          break;
        case "horizon":
          this.drawHorizon(ctx, target, params);
          break;
        case "spectrum":
        default:
          this.drawSpectrum(ctx, target, params);
          break;
      }
      ctx.restore();
    }
  }

  private drawSpectrum(
    ctx: CanvasRenderingContext2D,
    target: Target,
    p: { t: number; live: boolean; beat: number; palette: PaletteRGB; mirror: boolean },
  ): void {
    const { w, h, bands, peaks } = target;
    const { a, b, c } = p.palette;
    const padX = Math.max(20, w * 0.075);
    const n = BAND_COUNT;
    const step = (w - padX * 2) / n;
    const barW = Math.max(2, step * 0.64);
    const baseY = h * 0.84;
    const maxH = h * 0.5;
    const x0 = padX + (step - barW) / 2;

    // Low glow pooling at the baseline.
    const glow = ctx.createRadialGradient(w / 2, baseY, 0, w / 2, baseY, w * 0.55);
    glow.addColorStop(0, rgba(a, 0.16 + p.beat * 0.06));
    glow.addColorStop(0.55, rgba(b, 0.05));
    glow.addColorStop(1, rgba(b, 0));
    ctx.fillStyle = glow;
    ctx.fillRect(0, baseY - maxH * 0.75, w, maxH + 60);

    const grad = ctx.createLinearGradient(0, baseY, 0, baseY - maxH);
    grad.addColorStop(0, rgba(a, 0.92));
    grad.addColorStop(0.55, rgba(b, 0.95));
    grad.addColorStop(1, rgba(c, 0.98));
    ctx.fillStyle = grad;

    for (let i = 0; i < n; i++) {
      const v = bands[i];
      const hgt = Math.max(3, v * maxH);
      const x = x0 + i * step;
      // Main bar.
      ctx.beginPath();
      ctx.roundRect(x, baseY - hgt, barW, hgt, [Math.min(barW / 2, 5), Math.min(barW / 2, 5), 1.5, 1.5]);
      ctx.fill();
      // Peak cap.
      const pk = Math.max(v, peaks[i]);
      const py = baseY - 6 - pk * maxH;
      ctx.fillStyle = rgba(c, 0.72);
      ctx.fillRect(x, Math.max(baseY - maxH - 4, py), barW, 1.6);
      ctx.fillStyle = grad;
    }

    // Reflected bars below the baseline (subtle, always helps the stage feel dimensional).
    ctx.save();
    ctx.globalAlpha = p.mirror ? 0.28 : 0.14;
    ctx.translate(0, baseY * 2);
    ctx.scale(1, -1);
    const reflGrad = ctx.createLinearGradient(0, baseY, 0, baseY - maxH * 0.6);
    reflGrad.addColorStop(0, rgba(a, 0.85));
    reflGrad.addColorStop(1, rgba(b, 0));
    ctx.fillStyle = reflGrad;
    for (let i = 0; i < n; i++) {
      const hgt = Math.max(2, bands[i] * maxH * 0.55);
      ctx.fillRect(x0 + i * step, baseY - hgt, barW, hgt);
    }
    ctx.restore();

    // Hairline baseline.
    ctx.fillStyle = rgba(c, 0.14);
    ctx.fillRect(padX, baseY + 1, w - padX * 2, 1);

    if (p.mirror) {
      // Mirror across the vertical axis: draw a soft opposite reflection of the whole field.
      ctx.save();
      ctx.globalAlpha = 0.22;
      ctx.translate(w, 0);
      ctx.scale(-1, 1);
      ctx.fillStyle = grad;
      for (let i = 0; i < n; i += 2) {
        const hgt = Math.max(2, bands[i] * maxH * 0.85);
        const x = x0 + i * step;
        ctx.beginPath();
        ctx.roundRect(x, baseY - hgt, barW, hgt, [barW / 2, barW / 2, 1.5, 1.5]);
        ctx.fill();
      }
      ctx.restore();
    }
  }

  private drawBloom(
    ctx: CanvasRenderingContext2D,
    target: Target,
    p: { t: number; beat: number; energy: number; palette: PaletteRGB; mirror: boolean; motion: number },
  ): void {
    const { w, h, bands } = target;
    const { a, b, c } = p.palette;
    const cx = w / 2;
    const cy = h * 0.43;
    const minDim = Math.min(w, h);
    const inner = minDim * (0.118 + p.beat * 0.012);
    const maxLen = minDim * 0.33;
    const spokes = p.mirror ? 96 : 72;

    const halo = ctx.createRadialGradient(cx, cy, inner * 0.2, cx, cy, inner * 3.4);
    halo.addColorStop(0, rgba(a, 0.18 + p.beat * 0.08));
    halo.addColorStop(0.5, rgba(b, 0.07 + p.energy * 0.06));
    halo.addColorStop(1, rgba(b, 0));
    ctx.fillStyle = halo;
    ctx.beginPath();
    ctx.arc(cx, cy, inner * 3.4, 0, Math.PI * 2);
    ctx.fill();

    ctx.lineCap = "round";
    for (let k = 0; k < spokes; k++) {
      const half = k < spokes / 2 ? k : spokes - 1 - k;
      const bi = Math.min(BAND_COUNT - 1, Math.round((half / (spokes / 2 - 1)) * 54) + (p.mirror ? 2 : 0));
      const v = bands[bi];
      const angle = (k / spokes) * Math.PI * 2 + this.rotation * (p.mirror ? -1 : 1) * 1.8;
      const len = 5 + v * maxLen * (0.8 + 0.55 * v) + p.beat * 5;
      const r0 = inner + 3;
      const r1 = inner + len;
      const cos = Math.cos(angle);
      const sin = Math.sin(angle);
      const colour = mix(mix(a, b, Math.min(1, v * 1.35)), c, Math.max(0, v - 0.55) * 1.4);
      ctx.strokeStyle = rgba(colour, 0.45 + v * 0.5);
      ctx.lineWidth = 1.6 + v * 3.4;
      ctx.beginPath();
      ctx.moveTo(cx + cos * r0, cy + sin * r0);
      ctx.lineTo(cx + cos * r1, cy + sin * r1);
      ctx.stroke();
      // Soft outer tip dot on strong bands.
      if (v > 0.5) {
        ctx.fillStyle = rgba(c, (v - 0.5) * 1.3);
        ctx.beginPath();
        ctx.arc(cx + cos * (r1 + 3), cy + sin * (r1 + 3), 1.2 + v * 1.4, 0, Math.PI * 2);
        ctx.fill();
      }
    }

    // Inner tuner ring and centre dial.
    ctx.strokeStyle = rgba(c, 0.34);
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    ctx.arc(cx, cy, inner, 0, Math.PI * 2);
    ctx.stroke();
    ctx.strokeStyle = rgba(a, 0.3);
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.arc(cx, cy, inner * 0.72, 0, Math.PI * 2);
    ctx.stroke();
    ctx.fillStyle = rgba(a, 0.85);
    ctx.beginPath();
    ctx.arc(cx, cy, 2.2 + p.beat * 1.8, 0, Math.PI * 2);
    ctx.fill();

    // Orbiting lantern bead.
    const orbA = this.rotation * 3.4 * p.motion;
    const orbR = inner * 1.22;
    ctx.fillStyle = rgba(c, 0.9);
    ctx.beginPath();
    ctx.arc(cx + Math.cos(orbA) * orbR, cy + Math.sin(orbA) * orbR, 2.4, 0, Math.PI * 2);
    ctx.fill();
    if (p.mirror) {
      ctx.fillStyle = rgba(a, 0.65);
      ctx.beginPath();
      ctx.arc(cx - Math.cos(orbA) * orbR, cy - Math.sin(orbA) * orbR, 1.8, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  private drawRibbon(
    ctx: CanvasRenderingContext2D,
    target: Target,
    p: { t: number; beat: number; palette: PaletteRGB; mirror: boolean; live: boolean },
  ): void {
    const { w, h, wave } = target;
    const { a, b, c } = p.palette;
    const cy = h * 0.47;
    const maxAmp = h * (p.live ? 0.2 : 0.12) * (1 + p.beat * 0.16);
    const xStart = 14;
    const xEnd = w - 14;

    const bgGlow = ctx.createRadialGradient(w / 2, cy, 0, w / 2, cy, w * 0.48);
    bgGlow.addColorStop(0, rgba(b, 0.1 + p.beat * 0.04));
    bgGlow.addColorStop(1, rgba(b, 0));
    ctx.fillStyle = bgGlow;
    ctx.fillRect(0, 0, w, h);

    const strokeWave = (amp: number, phase: number, mirrorScale: number, width: number, alpha: number, colorShift: number) => {
      ctx.beginPath();
      const count = 80;
      for (let i = 0; i <= count; i++) {
        const u = i / count;
        const src = (u + phase) % 1;
        const idx = Math.max(0, Math.min(WAVE_COUNT - 1, Math.round(src * (WAVE_COUNT - 1))));
        const env = 0.55 + 0.45 * Math.sin(u * Math.PI);
        const y = cy + wave[idx] * amp * env * mirrorScale;
        const x = xStart + u * (xEnd - xStart);
        if (i === 0) ctx.moveTo(x, y);
        else {
          const prevU = (i - 0.5) / count;
          const srcMid = (prevU + phase) % 1;
          const midIdx = Math.max(0, Math.min(WAVE_COUNT - 1, Math.round(srcMid * (WAVE_COUNT - 1))));
          const midY = cy + wave[midIdx] * amp * (0.55 + 0.45 * Math.sin(prevU * Math.PI)) * mirrorScale;
          const midX = xStart + prevU * (xEnd - xStart);
          ctx.quadraticCurveTo(midX, midY, x, y);
        }
      }
      let stroke = rgba(b, alpha);
      if (colorShift === 1) stroke = rgba(c, alpha);
      if (colorShift === -1) stroke = rgba(a, alpha);
      ctx.strokeStyle = stroke;
      ctx.lineWidth = width;
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      ctx.stroke();
    };

    // Glow passes (no shadowBlur: wide low-alpha strokes are much cheaper).
    ctx.globalCompositeOperation = "lighter";
    strokeWave(maxAmp, 0, 1, 9, 0.06, 0);
    strokeWave(maxAmp * 0.82, 0.08, -1, 6, 0.05, 1);
    ctx.globalCompositeOperation = "source-over";
    strokeWave(maxAmp * 0.72, 0.16, 1, 1.3, 0.45, -1);
    strokeWave(maxAmp * 0.88, 0.07, p.mirror ? -1 : 1, 1.6, 0.55, 1);
    strokeWave(maxAmp, 0, 1, 2.6, 0.96, 0);

    // Fine axis ticks.
    ctx.fillStyle = rgba(c, 0.11);
    for (let x = xStart; x < xEnd; x += 28) ctx.fillRect(x, cy - 0.5, 1, 1);
    ctx.fillStyle = rgba(c, 0.14);
    ctx.fillRect(xStart, cy, xEnd - xStart, 1);
  }

  private drawDrift(
    ctx: CanvasRenderingContext2D,
    target: Target,
    p: { t: number; dt: number; live: boolean; beat: number; energy: number; palette: PaletteRGB; mirror: boolean; motion: number; reduce: boolean },
  ): void {
    const { w, h, bands, particles } = target;
    const { a, b, c } = p.palette;
    const maxParticles = Math.round(Math.min(84, Math.max(34, (w * h) / 7200)));

    // Baseline spectrum as a low "waterline" glow (helps read the data).
    const baseY = h * 0.88;
    ctx.fillStyle = rgba(b, 0.06);
    for (let i = 0; i < BAND_COUNT; i++) {
      const bw = w / BAND_COUNT;
      const bh = bands[i] * h * 0.16;
      ctx.fillStyle = rgba(mix(b, c, bands[i]), 0.07 + bands[i] * 0.08);
      ctx.fillRect(i * bw, baseY - bh, bw + 1, bh);
    }
    const glow = ctx.createLinearGradient(0, baseY - 40, 0, baseY + 20);
    glow.addColorStop(0, rgba(a, 0));
    glow.addColorStop(0.7, rgba(a, 0.1 + p.beat * 0.05));
    glow.addColorStop(1, rgba(a, 0));
    ctx.fillStyle = glow;
    ctx.fillRect(0, baseY - 40, w, 70);

    // Beat ring rising from the lower centre.
    if (p.beat > 0.02) {
      const ringR = Math.min(w, h) * (0.16 + (1 - p.beat) * 0.24);
      ctx.strokeStyle = rgba(c, p.beat * 0.25);
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.ellipse(w / 2, baseY - 4, ringR, ringR * 0.28, 0, 0, Math.PI * 2);
      ctx.stroke();
    }

    // Update particles.
    while (particles.length < maxParticles) {
      const idx = particles.length;
      particles.push({
        x: (Math.sin(idx * 99.7) * 0.5 + 0.5) * w,
        y: baseY - ((idx * 37) % Math.max(1, Math.floor(baseY))),
        vx: Math.sin(idx * 4.2) * 8,
        vy: -(8 + (idx % 9) * 2),
        size: 1 + (idx % 5) * 0.5,
        seed: idx * 13.37,
        alpha: 0.3 + (idx % 4) * 0.14,
      });
    }
    const activeCount = Math.min(maxParticles, particles.length);
    const speedScale = (p.motion * (0.55 + p.energy * 1.7) + 0.1);
    for (let i = 0; i < activeCount; i++) {
      const pt = particles[i];
      const band = bands[Math.min(BAND_COUNT - 1, Math.floor((Math.max(0, Math.min(1, pt.x / w)) * (BAND_COUNT - 1))))];
      if (!p.reduce) {
        pt.x += (pt.vx * 0.35 + Math.sin(p.t * 0.7 + pt.seed) * 9 + (band - 0.2) * 16) * p.dt * p.motion;
        pt.y += (pt.vy * speedScale) * p.dt;
      }
      if (pt.y < h * 0.08) {
        pt.y = baseY - 4;
        pt.x = (pt.x + w * 0.37 + pt.seed) % w;
      }
      if (pt.x < -8) pt.x = w + 6;
      if (pt.x > w + 8) pt.x = -6;
    }

    // Constellation lines (only nearby, capped work).
    ctx.lineWidth = 0.8;
    for (let i = 0; i < activeCount; i++) {
      const a1 = particles[i];
      for (let j = i + 1; j < activeCount; j++) {
        const b1 = particles[j];
        const dx = a1.x - b1.x;
        const dy = a1.y - b1.y;
        const d2 = dx * dx + dy * dy;
        if (d2 < 5600) {
          const alpha = (1 - d2 / 5600) * 0.16;
          ctx.strokeStyle = rgba(b, alpha);
          ctx.beginPath();
          ctx.moveTo(a1.x, a1.y);
          ctx.lineTo(b1.x, b1.y);
          ctx.stroke();
        }
      }
    }

    // Particle dots tinted by the local band.
    for (let i = 0; i < activeCount; i++) {
      const pt = particles[i];
      const u = Math.max(0, Math.min(1, pt.x / w));
      const band = bands[Math.min(BAND_COUNT - 1, Math.floor(u * (BAND_COUNT - 1)))];
      const col = mix(a, c, Math.min(1, band * 1.2 + (i % 3) * 0.08));
      const r = pt.size * (0.75 + band * 1.7);
      ctx.fillStyle = rgba(col, pt.alpha * (0.55 + band * 0.7));
      ctx.beginPath();
      ctx.arc(pt.x, pt.y, r, 0, Math.PI * 2);
      ctx.fill();
    }

    if (p.mirror) {
      // Reflection haze across the centre line.
      const ref = ctx.createLinearGradient(w, 0, 0, 0);
      ref.addColorStop(0, rgba(a, 0));
      ref.addColorStop(0.5, rgba(c, 0.06));
      ref.addColorStop(1, rgba(a, 0));
      ctx.fillStyle = ref;
      ctx.fillRect(0, h * 0.2, w, h * 0.6);
    }
  }

  private drawHorizon(
    ctx: CanvasRenderingContext2D,
    target: Target,
    p: { t: number; live: boolean; beat: number; palette: PaletteRGB; mirror: boolean; motion: number },
  ): void {
    const { w, h, bands } = target;
    const { a, b, c } = p.palette;
    const horizon = h * 0.56;
    const sunX = w * 0.5;
    const sunY = h * 0.33;
    const sunR = Math.min(w, h) * (0.105 + p.beat * 0.012);

    // Sun halo.
    const halo = ctx.createRadialGradient(sunX, sunY, sunR * 0.2, sunX, sunY, sunR * 3.2);
    halo.addColorStop(0, rgba(a, 0.34 + p.beat * 0.1));
    halo.addColorStop(0.45, rgba(b, 0.12));
    halo.addColorStop(1, rgba(b, 0));
    ctx.fillStyle = halo;
    ctx.beginPath();
    ctx.arc(sunX, sunY, sunR * 3.2, 0, Math.PI * 2);
    ctx.fill();

    // Sun disc with horizontal bands cut through its lower part.
    const sunGrad = ctx.createLinearGradient(0, sunY - sunR, 0, sunY + sunR);
    sunGrad.addColorStop(0, rgba(c, 0.95));
    sunGrad.addColorStop(0.5, rgba(a, 0.95));
    sunGrad.addColorStop(1, rgba(b, 0.9));
    ctx.fillStyle = sunGrad;
    ctx.beginPath();
    ctx.arc(sunX, sunY, sunR, 0, Math.PI * 2);
    ctx.fill();
    // Horizon cut lines across the lower sun.
    ctx.save();
    ctx.globalCompositeOperation = "destination-out";
    for (let i = 0; i < 4; i++) {
      const gy = sunY + sunR * 0.25 + i * sunR * 0.2 + Math.sin(p.t * 0.6 + i) * 1.5;
      ctx.fillStyle = "rgba(0,0,0,1)";
      ctx.fillRect(sunX - sunR * 1.2, gy, sunR * 2.4, Math.max(1.2, sunR * 0.045 + i * 0.5));
    }
    ctx.restore();

    // Four spectral ridges from far to near.
    const layers = 4;
    const step = Math.max(3, Math.floor(w / 110));
    const ink: RGB = [6, 20, 27];
    for (let layer = 0; layer < layers; layer++) {
      const baseY = horizon + layer * h * 0.075;
      const amp = h * (0.055 + layer * 0.032);
      ctx.beginPath();
      ctx.moveTo(0, h);
      for (let x = 0; x <= w; x += step) {
        const u = x / w;
        const bi = Math.min(BAND_COUNT - 1, Math.floor(u * (BAND_COUNT - 1)));
        const v = bands[bi];
        const mirrored = bands[Math.min(BAND_COUNT - 1, Math.floor((1 - u) * (BAND_COUNT - 1)))];
        const shaped = (v * 0.7 + mirrored * 0.3) * (1 + layer * 0.1);
        const slow = 0.1 * Math.sin(u * 8 + p.t * 0.35 + layer * 1.7) + 0.05 * Math.sin(u * 21 - p.t * 0.25 + layer);
        const y = baseY - amp * (shaped * 0.85 + slow) - (p.live ? 0 : amp * 0.15);
        ctx.lineTo(x, y);
      }
      ctx.lineTo(w, h);
      ctx.closePath();
      const grad = ctx.createLinearGradient(0, baseY - amp, 0, h);
      if (layer === 0) {
        grad.addColorStop(0, rgba(c, 0.62));
        grad.addColorStop(0.5, rgba(b, 0.3));
        grad.addColorStop(1, rgba(b, 0.02));
      } else if (layer === 1) {
        grad.addColorStop(0, rgba(b, 0.58));
        grad.addColorStop(0.6, rgba(b, 0.24));
        grad.addColorStop(1, rgba(ink, 0));
      } else {
        grad.addColorStop(0, rgba(mix(b, a, layer * 0.12), 0.52 - layer * 0.08));
        grad.addColorStop(1, rgba(a, 0.02));
      }
      ctx.fillStyle = grad;
      ctx.fill();
      // Ridge highlight.
      ctx.beginPath();
      let first = true;
      for (let x = 0; x <= w; x += step) {
        const u = x / w;
        const bi = Math.min(BAND_COUNT - 1, Math.floor(u * (BAND_COUNT - 1)));
        const v = bands[bi];
        const mirrored = bands[Math.min(BAND_COUNT - 1, Math.floor((1 - u) * (BAND_COUNT - 1)))];
        const shaped = (v * 0.7 + mirrored * 0.3) * (1 + layer * 0.1);
        const slow = 0.1 * Math.sin(u * 8 + p.t * 0.35 + layer * 1.7) + 0.05 * Math.sin(u * 21 - p.t * 0.25 + layer);
        const y = baseY - amp * (shaped * 0.85 + slow) - (p.live ? 0 : amp * 0.15);
        if (first) {
          ctx.moveTo(x, y);
          first = false;
        } else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = rgba(c, layer === 0 ? 0.42 : 0.18);
      ctx.lineWidth = layer === 0 ? 1.3 : 0.9;
      ctx.stroke();
    }

    // Water reflection shimmer below the horizon.
    ctx.fillStyle = rgba(c, 0.06 + p.beat * 0.03);
    for (let i = 0; i < 7; i++) {
      const y = horizon + 18 + i * (h * 0.045);
      const width = w * (0.12 + 0.05 * Math.sin(p.t * 0.8 + i * 1.9)) * (1 + i * 0.16);
      ctx.fillRect(sunX - width / 2, y, width, 1.2);
    }

    if (p.mirror) {
      // Reflection of the sun as a soft arc in the lower half.
      ctx.strokeStyle = rgba(a, 0.24);
      ctx.lineWidth = 1.4;
      ctx.beginPath();
      ctx.arc(sunX, h * 0.86, Math.min(w, h) * 0.18, Math.PI * 1.12, Math.PI * 1.88);
      ctx.stroke();
    }
  }
}
