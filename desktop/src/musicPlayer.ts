import { MusicMeter, audioKbps, encodedBytes } from './musicMeter';
import { makeCover, type Cover } from './musicSource';
import { listen } from '@tauri-apps/api/event';
import { command, desktopRuntime } from './bridge';

type Line = { ms: number; text: string };
export type Track = {
  file: File; title: string; artist: string;
  companion?: File; lrc?: string; picture?: File;
};
export function parseLrc(text: string): Line[] {
  const shift = Number(text.match(/\[offset:\s*([+-]?\d+)\]/i)?.[1] ?? 0);
  const offset = Math.abs(shift) <= 600000 ? shift : 0;
  const rows = new Map<number, string>();
  for (const raw of text.split(/[\r\n]+/)) {
    const line = raw.trimStart();
    const stamps = line.match(/^(?:\[\d{1,4}:\d{1,2}(?:[.:]\d+)?\])+/)?.[0];
    if (!stamps) continue;
    const words = line.slice(stamps.length).trim();
    for (const [,min,sec,frac=''] of stamps.matchAll(/\[(\d+):(\d+)(?:[.:](\d+))?\]/g)) {
      if (+sec >= 60) continue;
      const ms = (+min * 60 + +sec) * 1000 + +frac.slice(0,3).padEnd(3,'0') - offset;
      if (ms > 86400000) continue;
      const prev = rows.get(ms);
      rows.set(ms, prev && words && words !== prev ? prev + '\n' + words : prev || words);
    }
  }
  return [...rows].sort(([a],[b]) => a-b).map(([ms,text]) => ({ms,text}));
}
const stem = (file: File) => file.name.replace(/\.[^.]*$/, '').trim();
const identity = (file: File) => stem(file).toLowerCase();
const modes = ['顺序播放','列表循环','单曲循环'];
const meter = new MusicMeter(new Audio());
const audio = meter.element;
let payloadBytes = 0;
const changes = new EventTarget();
let revision = 0, libraryVersion=0;
function tick() { revision++; changes.dispatchEvent(new Event('update')); }
function notify() { libraryVersion++; tick(); }
let url = '', key = '', lyricRevision = 0;
let sending = Promise.resolve();
let artRevision = 0;
let sentCover: Cover | undefined;
let sentLyrics = '';
let attempt=0;
const playbackError = '当前系统无法解码此文件。';
async function changeArt(track:Track) {
  const request=++artRevision;
  const cover=await makeCover(track.picture,track.file).catch(()=>undefined);
  if (request!==artRevision || track!==player.current) return;
  if (!cover && track.picture) {player.error='封面读取失败，请选择 8 MB 以内的 JPG 或 PNG。';notify();return;}
  player.cover=cover;
  if (cover) publish();
}

// Lifetime is the webview, not the route. Only the selected track owns a blob URL.
export const player = {
  get audio() { return audio; },
  get meter() { return meter.available ? meter : undefined; },
  get kbps() { return audioKbps(payloadBytes, this.duration); },
  queue: [] as Track[], index: -1, lines: [] as Line[], mode: 0,
  error: '', lyricStatus: '', lyricState: '', loading: false, buffering: false, cover: undefined as Cover | undefined,
  get current(): Track | undefined { return this.queue[this.index]; },
  get modeName() { return modes[this.mode]; },
  get duration() { return Number.isFinite(audio.duration) ? Math.round(audio.duration * 1000) : 0; },
  get position() { return Number.isFinite(audio.currentTime) ? Math.min(86400000, Math.round(audio.currentTime * 1000)) : 0; },
  get source() { return '本地音乐'; },
  get key() { return key; },
  remove(index:number) {
    if(!this.queue[index])return;
    if(this.queue.length===1){this.clear();return;}
    const playing=!audio.paused;
    this.queue.splice(index,1);
    if(index===this.index){this.choose(index%this.queue.length,playing);return;}
    if(index<this.index)this.index--;
    publish();
  },
  picture(file:File) {
    if(this.current){this.current.picture=file; this.error=''; void changeArt(this.current);}
  },
  subscribe(fn: () => void) { changes.addEventListener('update', fn); return () => changes.removeEventListener('update', fn); },
  snapshot() { return revision; },
  dismiss(){this.error=this.lyricStatus='';notify();},
  librarySnapshot(){return libraryVersion;},
  cycle() { this.mode = (this.mode+1) % modes.length; notify(); },
  add(files: File[]) {
    this.error = '';
    const companions = files.filter(f => /\.lrc$/i.test(f.name));
    const pictures = files.filter(f=>/\.(jpe?g|png)$/i.test(f.name));
    const first = this.queue.length;
    for (const file of files.filter(f => /\.(mp3|flac|wav)$/i.test(f.name))) {
      const [artist, ...rest] = (stem(file) || file.name).split(' - ');
      this.queue.push({file, artist: rest.length ? artist.trim() : '', title: rest.length ? rest.join(' - ').trim() : artist});
    }
    let attached = false;
    for (const track of this.queue) {
      const base=identity(track.file);
      const art=pictures.find(f=>identity(f)===base);
      if(art){attached=true; track.picture=art; if(track===this.current)void changeArt(track);}
      const match = companions.find(f => identity(f) === base);
      if (match) { attached = true; track.companion = match; track.lrc = undefined; if (track === this.current) void this.attach(match); }
    }
    if (first === this.queue.length && !attached) {
      if (this.current && pictures.length === 1) this.picture(pictures[0]);
      else if (this.current && companions.length === 1) void this.attach(companions[0]);
      else this.error = '选择音频文件，或同时选择与歌曲同名的 LRC 歌词。';
    }
    if (!this.current && this.queue.length) this.choose(0);
    else publish();
  },
  choose(index: number, autoplay = true) {
    if (!this.queue[index]) return;
    audio.pause(); release();
    this.index = index; this.lines = []; this.lyricState = ''; this.error = ''; this.lyricStatus = ''; this.loading = false;
    const track = this.queue[index];
    key = `dsc-${Date.now()}-${++lyricRevision}`;
    const token = key;
    void encodedBytes(track.file).then(bytes => {
      if (token === key && bytes) { payloadBytes = bytes; publish(); }
    }).catch(() => { /* metadata is optional */ });
    audio.preload = 'metadata';
    url=URL.createObjectURL(track.file); audio.src=url;
    void changeArt(track);
    if (track.lrc) this.lines = parseLrc(track.lrc);
    else if (track.companion) void this.attach(track.companion);
    publish(); if (autoplay) this.play();
  },
  play() {
    if (!this.current) return;
    const id = key, seq = ++attempt;
    this.error = '';
    if (audio.error) audio.load();
    void meter.enable().then(() => { if (id === key && meter.available) publish(); });
    void audio.play().catch(e => {
      if (seq !== attempt || id !== key || e.name === 'AbortError') return;
      this.buffering = false;
      this.error = e.name === 'NotAllowedError' ? '请点播放继续。' : playbackError;
      publish();
    });
  },
  toggle() { if (audio.paused) this.play(); else audio.pause(); },
  step(direction: number) { const n = this.queue.length; if (n) this.choose((this.index + n + direction) % n); },
  seek(ms: number) { if (this.duration && Number.isFinite(ms)) { audio.currentTime = Math.max(0, Math.min(ms, this.duration))/1000; publish(); } },
  clear() {
    audio.pause(); key = ''; ++lyricRevision; this.queue = []; this.index = -1;
    this.lines = []; this.lyricStatus = ''; this.lyricState = ''; this.error = ''; this.loading = false;
    audio.removeAttribute('src'); audio.load(); release(); publish();
  },
  async attach(file?: File) {
    const track = this.current;
    if (!track) return;
    const request = ++lyricRevision;
    this.loading = true; this.lyricStatus = ''; notify();
    try {
      if (file && file.size > 65536) throw new Error('歌词文件不能超过 64 KB。');
      const text = file ? await file.text() : await command<string>('music_lyrics', {title: track.title, artist: track.artist, ms: this.duration});
      if (request === lyricRevision) applyLyrics(text);
    } catch (e) {
      if (request === lyricRevision) this.lyricStatus = e instanceof Error ? e.message : '未能载入歌词';
    } finally { if (request === lyricRevision) { this.loading = false; notify(); } }
  }
};
function applyLyrics(text: string) {
  const lines = parseLrc(text);
  if (!lines.length || /[\0\uFFFD]/.test(text)) { player.lyricStatus = '请使用带时间标记的 UTF-8 歌词。'; notify(); return; }
  if (player.current) { player.current.lrc = text; player.lines = lines; player.lyricStatus = ''; publish(); }
}
function release() {
  if (url) URL.revokeObjectURL(url);
  payloadBytes = 0; meter.reset();
  url = ''; player.cover=undefined; player.buffering=false;
  ++attempt;
  ++artRevision; sentCover=undefined; sentLyrics='';
}
// A single pending read per track. Switching or importing a file invalidates
// both the timer and any unfinished reply; IPC never queues behind a web request.
let lookupTimer = 0, lookupEpoch = 0;
function followLyrics(track: Track | undefined, token: string, playing: boolean) {
  const epoch = ++lookupEpoch;
  clearTimeout(lookupTimer);
  if (!track || !playing || !track.artist || track.lrc || track.companion || !player.duration || player.loading) return;
  const current = () => token === key && epoch === lookupEpoch && !track.lrc && !player.loading && !audio.paused;
  let ipcFailures = 0;
  const update = async () => {
    if (!current()) return;
    try {
      const reply = await command<{ state: string; text?: string; retryInMs?: number | null }>('music_queue_lyrics', { key: token });
      if (!current()) return;
      if (reply.text) { applyLyrics(reply.text); return; }
      if (player.lyricState !== reply.state) { player.lyricState = reply.state; notify(); }
      ipcFailures = 0;
      if (reply.retryInMs != null && Number.isFinite(reply.retryInMs)) {
        lookupTimer = window.setTimeout(update, Math.min(90_100, Math.max(350, reply.retryInMs)));
      } else if (['checking', 'searching', 'retrying'].includes(reply.state)) {
        lookupTimer = window.setTimeout(update, reply.state === 'retrying' ? 1500 : 350);
      }
    } catch {
      if (!current()) return;
      // A failed IPC poll is not evidence that a lyric service is down.
      ipcFailures++;
      player.lyricState = ipcFailures < 3 ? 'searching' : 'interrupted';
      notify();
      lookupTimer = window.setTimeout(update, ipcFailures < 3 ? 1500 : 15000);
    }
  };
  void update();
}
function publish() {
  notify();
  if (!desktopRuntime) return;
  const t = player.current, more = player.queue.length > 1;
  const art=player.cover;
  const sample = t ? {key, title: t.title, artist: t.artist, playing: !player.buffering && !audio.paused && !audio.ended && audio.readyState >= 2,
    kbps: player.kbps, meter: !!player.meter,
    buffering: player.buffering && !audio.paused, source:player.source,
    ...(art?.jpeg && art!==sentCover ? {cover:art.jpeg, coverRev:artRevision} : {}),
    positionMs: player.position, durationMs: player.duration, previous: more, next: more, toggle: true, seek: !!player.duration, ...(t.lrc && sentLyrics!==t.lrc ? {lrc: t.lrc} : {})} : null;
  sentCover=art; sentLyrics=t?.lrc || '';
  const token = key;
  sending = sending.then(() => command<void>('music_local', {sample})).then(() => {
    if (token === key) followLyrics(t, token, !!sample?.playing);
  }).catch(() => { if (sample?.key === key) { sentCover=undefined;sentLyrics='';player.error = '播放状态未同步，请检查桌面应用版本。'; notify(); } });
}
for (const event of ['playing','pause','waiting','seeked','loadedmetadata','durationchange']) {
  audio.addEventListener(event, () => {
    if (event === 'pause' || event === 'waiting' || event === 'seeked') meter.reset();
    if (event === 'waiting' && !audio.paused) player.buffering = true;
    if ((event === 'playing' && !audio.paused) || (event === 'pause' && audio.paused)) player.buffering = false;
    publish();
  });
}
audio.addEventListener('timeupdate', tick);
audio.addEventListener('seeking', () => meter.reset());
audio.addEventListener('volumechange', () => { if (audio.muted || !audio.volume) meter.reset(); tick(); });
audio.addEventListener('ended', () => {
  if (player.mode === 2) { player.seek(0); player.play(); }
  else if (player.mode === 1 || player.index < player.queue.length - 1) player.step(1);
  else publish();
});
audio.addEventListener('error', () => {
  if (key && audio.error) { player.buffering = false; player.error = playbackError; publish(); }
});
if (desktopRuntime) {
  // The screen renews this short subscription only while the card is visible.
  // At most one meter update in flight, independent of the transport queue.
  let until = 0, interval = 0, pending = false, requestedKey = '';
  void listen<string>('music-meter', ({ payload }) => {
    if (key !== payload || !player.meter) return;
    requestedKey = payload;
    until = performance.now() + 1550;
    if (interval) return;
    interval = window.setInterval(() => {
      if (key !== requestedKey || performance.now() > until || !player.meter || audio.paused || player.buffering) {
        clearInterval(interval); interval = 0; return;
      }
      if (pending) return;
      pending = true;
      const levels = meter.read().map(row => Array.from(row));
      void command<void>('music_levels', {key, levels}).catch(() => { until = 0; }).finally(() => { pending = false; });
    }, 80);
  });
  void listen<{key:string; action:string; ms:number}>('music-control', ({payload:p}) => {
    if (!key || p.key !== key) return;
    if (p.action === 'seek') player.seek(p.ms);
    else if (p.action === 'toggle') player.toggle();
    else if (p.action === 'previous' || p.action === 'next') player.step(p.action === 'next' ? 1 : -1);
  });
  void listen<{key:string; text:string}>('music-lyrics', ({payload:p}) => {
    if (key && p.key === key && !player.current?.lrc && !player.loading) applyLyrics(p.text);
  });
}
