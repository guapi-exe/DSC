// Encoded audio and the output PCM are deliberately measured separately.
// Only inspect chunk headers: an album cover can dwarf a short track.
export async function encodedBytes(file: File): Promise<number> {
  const header = async (at: number, size: number) => new Uint8Array(await file.slice(at, at + size).arrayBuffer());
  const tag = (buf: Uint8Array, n = 4) => String.fromCharCode(...buf.subarray(0, n));
  const head = await header(0, 12);
  if (head.length < 12) return 0;
  let at = 0, end = file.size;
  if (tag(head) === 'RIFF' && tag(head.subarray(8)) === 'WAVE') {
    at = 12;
    for (let i = 0; i < 64 && at + 8 <= end; i++) {
      const h = await header(at, 8);
      const n = new DataView(h.buffer).getUint32(4, true);
      if (at + 8 + n > end) return 0;
      if (tag(h) === 'data') return n;
      at += 8 + n + (n & 1);
    }
    return 0;
  }
  if (tag(head, 3) === 'ID3') {
    if (head.slice(6, 10).some(n => n > 127)) return 0;
    at = 10 + head.slice(6, 10).reduce((n, b) => n * 128 + b, 0);
    if (head[3] === 4 && (head[5] & 16)) at += 10;
  }
  const magic = at ? await header(at, 4) : head;
  if (tag(magic) === 'fLaC') {
    at += 4;
    for (let i = 0; i < 64 && at + 4 <= end; i++) {
      const h = await header(at, 4);
      at += 4 + (h[1] << 16) + (h[2] << 8) + h[3];
      if (h[0] & 128) return Math.max(0, end - at);
    }
    return 0;
  }
  if (magic[0] !== 255 || (magic[1] & 224) !== 224) return 0;
  if (end >= 128 && tag(await header(end - 128, 3)) === 'TAG') end -= 128;
  return Math.max(0, end - at);
}

export function audioKbps(bytes: number, ms: number) {
  const n = Math.round(bytes * 8 / ms);
  return n > 0 && n <= 100000 ? n : 0;
}

// Local fallback for browsers or computers without system output capture.
// Match the 24 independent bands of the native 48 kHz / 2048 FFT.
const edges = [2,3,4,5,6,8,10,13,17,22,29,38,49,63,81,105,136,176,228,295,382,494,638,824,960];
export class MusicMeter {
  private ctx?: AudioContext;
  private channels?: AnalyserNode[];
  private readonly samples = new Float32Array(1024);
  private limits: number[] = [];
  private readonly bands = [new Uint8Array(24), new Uint8Array(24)];
  private last = 0;
  private freshAfter = 0;
  private unavailable = false;
  constructor(readonly element: HTMLAudioElement) {}

  get available() { return !!this.channels && this.ctx?.state === 'running'; }
  async enable() {
    if (this.unavailable || typeof AudioContext === 'undefined') return;
    try {
      const ctx = this.ctx ??= new AudioContext({ latencyHint: 'interactive' });
      if (ctx.state !== 'running') await ctx.resume();
      if (ctx.state !== 'running' || this.channels) return;
      // A mono source should drive both meters, as on the speakers. Keep the
      // monitoring branch disconnected from the audible output.
      const stereo = ctx.createGain();
      stereo.channelCountMode = 'explicit'; stereo.channelCount = 2;
      const split = ctx.createChannelSplitter(2);
      stereo.connect(split);
      const pair = [0, 1].map(side => {
        const analyser = ctx.createAnalyser();
        analyser.fftSize = this.samples.length * 2;
        analyser.smoothingTimeConstant = 0;
        split.connect(analyser, side); return analyser;
      });
      const source = ctx.createMediaElementSource(this.element);
      source.connect(ctx.destination);
      source.connect(stereo);
      this.limits = edges.map(n => Math.min(this.samples.length, Math.round(n * 48000 / ctx.sampleRate)));
      this.channels = pair;
    } catch { this.unavailable = true; }
  }
  reset() {
    this.last = 0;
    // AnalyserNode retains one FFT window even after a seek or a track change.
    this.freshAfter = performance.now() + (this.ctx ? 1000 * (this.samples.length * 2 + 256) / this.ctx.sampleRate : 0);
    for (const row of this.bands) row.fill(0);
  }
  read() {
    const now = performance.now();
    if (!this.available || this.element.paused || this.element.ended || this.element.seeking ||
        this.element.muted || !this.element.volume || this.element.readyState < 2) {
      this.reset(); return this.bands;
    }
    if (now < this.freshAfter) return this.bands;
    if (this.last && now - this.last < 30) return this.bands;
    this.last = now;
    this.channels?.forEach((node, ch) => {
      node.getFloatFrequencyData(this.samples);
      for (let i = 0; i < 24; i++) {
        let peak = -Infinity;
        for (let k = this.limits[i]; k < this.limits[i + 1]; k++) peak = Math.max(peak, this.samples[k]);
        this.bands[ch][i] = Math.min(255, Math.max(0, Math.round((peak + 68) * 255 / 68)));
      }
    });
    return this.bands;
  }
}
