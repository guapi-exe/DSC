import { memo, useCallback, useEffect, useRef, useState } from 'react';
import { AudioLines, Disc3, FileMusic, Search, LoaderCircle, MonitorSpeaker, Pause, Play, SkipBack, SkipForward, Speaker } from 'lucide-react';
import { command, desktopRuntime, hostPlatform } from '../bridge';
import { useDesk } from '../context';
import { useWindowVisible } from '../visibility';
import { player } from '../musicPlayer';
import { errorText, Toggle } from '../ui';

export function clock(ms: number) {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0');
}

type Action = 'previous' | 'toggle' | 'next';
type Output = {
  capture: boolean; captureBlocked?: boolean; sound: boolean; connected: boolean; linked: boolean; id: string;
  speakerAllowed: boolean; speaker: boolean; speakerActive: boolean; requested: boolean;
  album?: string; coverRev?: number; cover?: string; autoLyrics?: boolean;
  lyricsState?: string; lyricsSource?: string; lyric?: string; translation?: string; nextLyric?: string;
  title?: string; artist?: string; source?: string; key?: string; playing?: boolean;
  durationMs?: number; positionMs?: number; kbps?: number; cueMs?: number; nextCueMs?: number;
} & Partial<Record<Action, boolean>>;

type Signal = 'system' | 'local' | 'idle';
type Levels = ArrayLike<ArrayLike<number>>;
const slots = Array.from({ length: 24 }, (_, i) => i);

// The controls and queue never subscribe to these samples. At most one IPC
// request is in flight; a hidden view cannot paint or renew the capture lease.
const Spectrum = memo(function Spectrum({ signal }: { signal: Signal }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = ref.current!;
    const bars = box.querySelectorAll<HTMLElement>('.mix-bands i');
    const last = new Uint8Array(48);
    const paint = (levels?: Levels) => {
      for (let i = 0; i < bars.length; i++) {
        const value = levels?.[i < 24 ? 0 : 1]?.[i % 24] || 0;
        if (last[i] === value) continue;
        bars[i].style.transform = 'scaleY(' + value / 255 + ')';
        last[i] = value;
      }
    };
    if (signal === 'idle') return;
    const reduce = matchMedia('(prefers-reduced-motion: reduce)');
    let frame = 0, next = 0, busy = false, disposed = false;
    const draw = (now: number) => {
      frame = requestAnimationFrame(draw);
      if (busy || now + .5 < next || document.hidden) return;
      const interval = reduce.matches ? 200 : 1000 / 30;
      next = Math.max(next + interval, now + interval / 2);
      if (signal === 'local') { paint(player.meter?.read()); return; }
      busy = true;
      void command<number[][]>('music_bands').then(data => {
        if (!disposed && !document.hidden) paint(data);
      }).catch(() => {
        if (!disposed) { paint(); next = performance.now() + 700; }
      }).finally(() => { busy = false; });
    };
    frame = requestAnimationFrame(draw);
    return () => { disposed = true; cancelAnimationFrame(frame); paint(); };
  }, [signal]);
  return <div ref={ref} className="mix-spectrum" data-signal={signal}>
    {['左声道', '右声道'].map((side, channel) => <div key={side} className="mix-channel" role="img" aria-label={side + '频谱'}>
      <span><b>{channel ? 'R' : 'L'}</b>{side}</span>
      <div className="mix-bands" aria-hidden="true">{slots.map(i => <i key={i}/>)}</div>
      <div className="mix-scale" aria-hidden="true"><span>50 Hz</span><span>250</span><span>1k</span><span>4k</span><span>16k</span></div>
    </div>)}
  </div>;
});

function useOutput(visible: boolean) {
  const [output, setOutput] = useState<Output>();
  const [failure, setFailure] = useState('');
  const active = useWindowVisible() && visible;
  const [unavailable, setUnavailable] = useState(false);
  useEffect(() => {
    if (!active || output?.capture !== false) { setUnavailable(false); return; }
    const timer = setTimeout(() => setUnavailable(true), 4000);
    return () => clearTimeout(timer);
  }, [active, output?.capture]);
  const artwork = useRef<{ rev: number; data: string } | undefined>(undefined);
  const version = useRef(0);
  const pollDelay = useRef(400);
  const refresh = useCallback(async () => {
    if (!desktopRuntime || document.hidden) return;
    const request = ++version.current;
    try {
      const state = await command<Output>('music_output', { coverRev: artwork.current?.rev ?? null });
      if (request === version.current) {
        if (state.cover && state.coverRev) artwork.current = { rev: state.coverRev, data: state.cover };
        if (state.coverRev && artwork.current?.rev === state.coverRev) state.cover = artwork.current.data;
        if (!state.coverRev) artwork.current = undefined;
        const untilCue = state.playing && state.nextCueMs != null && state.positionMs != null
          ? state.nextCueMs - state.positionMs : 400;
        pollDelay.current = untilCue < 0 ? 400 : Math.max(45, Math.min(400, untilCue + 8));
        setOutput(state); setFailure('');
      }
    } catch (e) {
      if (request === version.current) { pollDelay.current = 400; setFailure(errorText(e)); }
    }
  }, []);
  useEffect(() => {
    if (!active || !desktopRuntime) return;
    let timer: number | undefined;
    let stopped = false;
    async function poll() {
      await refresh();
      if (!stopped) timer = window.setTimeout(poll, pollDelay.current);
    }
    void poll();
    return () => { stopped = true; clearTimeout(timer); ++version.current; };
  }, [active, refresh]);
  return { output, failure, active, unavailable, refresh };
}

function ScreenSpeaker({ state, failure, refresh }: { state?: Output; failure: string; refresh: () => Promise<void> }) {
  const { app, connect } = useDesk();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const id = state?.connected ? state.id : '';
  const allowed = !!id && !!state?.speakerAllowed;
  const enabled = allowed && !!state?.speaker;
  const playing = enabled && !!state?.speakerActive;
  const name = id && (id === app.device.id && app.device.name || id);
  const status = !desktopRuntime ? '仅桌面应用可用' : failure ? '暂时无法读取状态' : !state ? '正在检查连接…'
    : !id ? '请在已配对的屏幕上打开音乐卡片' : busy ? '正在更新…'
    : !state.capture ? '电脑输出尚未就绪' : playing ? '正在出声' : enabled ? '已开启，等待声音'
    : allowed ? '已授权，等待屏幕开启' : state.requested ? '屏幕请求使用音箱，请在此授权'
    : state.linked ? '仅同步播放信息和频谱' : '正在连接音乐卡片…';
  useEffect(() => setError(''), [id]);
  async function toggle(value: boolean) {
    setBusy(true); setError('');
    try { await command('music_speaker', { id, enabled: value }); }
    catch (e) { setError(errorText(e)); }
    finally { await refresh(); setBusy(false); }
  }
  return <section className="mix-speaker" aria-label="屏幕音箱">
    <Speaker size={22} strokeWidth={1.7}/>
    <div className="mix-speaker-copy">
      <div><h3>屏幕音箱</h3>{name && <b title={id}>{name}</b>}
        <span role="status" data-active={playing && !failure} data-request={state?.requested && !allowed}>{status}</span></div>
      <p>开启后，电脑播放的所有声音（包括通知）都会转发到这台屏幕。断开后需重新授权。</p>
      {error && <p role="alert">{error}</p>}
    </div>
    {desktopRuntime && !id && !app.device.connected && <button className="button" onClick={connect}>连接设备</button>}
    <Toggle label="允许屏幕音箱播放电脑的所有声音" checked={allowed}
      disabled={busy || !id || (!allowed && (!!failure || !state?.capture))} onChange={toggle}/>
  </section>;
}

function Transport({ song, refresh }: { song: Output; refresh: () => Promise<void> }) {
  const [busy, setBusy] = useState<Action>();
  const [error, setError] = useState('');
  async function run(action: Action) {
    setBusy(action); setError('');
    try { await command('music_transport', { action, key: song.key }); }
    catch (e) { setError(errorText(e)); }
    finally { await refresh(); setBusy(undefined); }
  }
  const button = (action: Action, label: string, Icon: typeof Play) => <button type="button" aria-label={label}
    className={action === 'toggle' ? 'mu-play' : ''} disabled={!!busy || !song[action]}
    title={song[action] ? label : '当前播放器不支持' + label} onClick={() => void run(action)}>
    {busy === action ? <LoaderCircle className="spin" size={18}/> : <Icon size={18} fill="currentColor"/>}
  </button>;
  return <>
    <div className="mu-transport" aria-label="控制电脑播放器" role="group">
      {button('previous', '上一首', SkipBack)}
      {button('toggle', song.playing ? '暂停' : '播放', song.playing ? Pause : Play)}
      {button('next', '下一首', SkipForward)}
    </div>
    {error && <div role="alert">{error}</div>}
  </>;
}

function OutputAccess({ blocked, refresh }: { blocked: boolean; refresh: () => Promise<void> }) {
  const [pending, setPending] = useState(false);
  const [message, setMessage] = useState('');
  const mac = hostPlatform === 'macOS';
  async function authorize() {
    setPending(true);
    try { setMessage(await command<string>('music_capture_access')); await refresh(); }
    catch (e) { setMessage(errorText(e)); }
    finally { setPending(false); }
  }
  const hint = mac ? '需 macOS 13 或更高版本。请允许 DSC 录制屏幕与系统音频。音乐页只读取播放声音。'
    : blocked ? '请允许 DSC 访问默认输出的监听源，再重新连接。'
    : '请检查 PulseAudio 或 PipeWire 的 Pulse 兼容服务和默认输出设备。';
  return <div className="mix-speaker">
    <div className="mix-speaker-copy"><h3>电脑输出</h3><p role="status">{message || hint}</p></div>
    {blocked && <button type="button" className="button" disabled={pending} onClick={authorize}>
      {pending ? '正在连接…' : mac ? '允许系统音频' : '重新连接'}
    </button>}
  </div>;
}

function MacPlayerAccess({ refresh }: { refresh: () => Promise<void> }) {
  const [pending, setPending] = useState(false);
  const [message, setMessage] = useState('');
  async function authorize() {
    setPending(true);
    try { setMessage(await command<string>('music_authorize')); await refresh(); }
    catch (e) { setMessage(errorText(e)); }
    finally { setPending(false); }
  }
  return <div className="mix-speaker">
    <div className="mix-speaker-copy"><h3>播放器控制</h3>
      <p role="status">{message || '打开「音乐」或 Spotify 后授权，可显示曲目和控制播放。'}</p>
    </div>
    <button type="button" className="button" disabled={pending} onClick={authorize}>{pending ? '正在授权…' : '允许读取播放器'}</button>
  </div>;
}


function LyricsTools({ song, refresh }: { song: Output; refresh: () => Promise<void> }) {
  const upload = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const retry = song.lyricsState === 'missing' || song.lyricsState === 'error';
  const manual = song.lyricsState === 'manual' || song.lyricsState === 'disabled' || (!song.autoLyrics && (!song.lyricsState || song.lyricsState === 'none'));
  const canMatch = !song.lyricsSource && !!song.artist && !!song.title && (manual || retry);
  async function perform(commandName: string, args: Record<string, unknown>) {
    setBusy(true); setError('');
    try { await command(commandName, args); await refresh(); }
    catch (e) { setError(errorText(e)); }
    finally { setBusy(false); }
  }
  async function load(file?: File) {
    if (!file) return;
    setError('');
    if (!/\.lrc$/i.test(file.name) || file.size > 65536) { setError('请选择不超过 64 KiB 的 LRC 文件'); return; }
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const charset = bytes[0] === 255 && bytes[1] === 254 ? 'utf-16le' : bytes[0] === 254 && bytes[1] === 255 ? 'utf-16be' : 'utf-8';
      let text: string;
      try { text = new TextDecoder(charset, { fatal: true }).decode(bytes); }
      catch { text = new TextDecoder('gb18030', { fatal: true }).decode(bytes); }
      await perform('music_track_lyrics', { key: song.key, text });
    } catch { setError('无法读取文件，请检查歌词编码'); }
  }
  return <div className="mix-lyric-tools">
    <label title="优先读取本地歌词。开启后，用歌名和歌手依次查询 QQ 音乐、网易云音乐或 LRCLIB。">
      <Toggle label="联网自动匹配歌词" disabled={busy} checked={!!song.autoLyrics}
        onChange={enabled => void perform('music_auto_lyrics', { enabled })}/>
      自动联网匹配歌词
    </label>
    {canMatch && <button type="button" disabled={busy} title="按歌名和歌手查询同步歌词"
      onClick={() => void perform('music_track_lyrics', { key: song.key, text: null })}>
      {busy ? <LoaderCircle className="spin" size={15}/> : <Search size={15}/>}{retry ? '重新匹配' : '匹配歌词'}
    </button>}
    <input ref={upload} type="file" accept=".lrc" hidden onChange={e => { void load(e.target.files?.[0]); e.target.value = ''; }}/>
    <button type="button" disabled={busy} onClick={() => upload.current?.click()}><FileMusic size={15}/>导入 LRC</button>
    {error && <div role="alert">{error}</div>}
  </div>;
}

// Keep one previous cue only. Remounting NowPlaying on a track change never
// carries a line over to a different song. A seek skips intermediate rows.
function CueRoll({ song, line, next }: { song: Output; line: string; next?: string }) {
  const stamp = song.cueMs ?? -1;
  const current = { stamp, line, next, successor: song.nextCueMs };
  const [rows, setRows] = useState<{ active: typeof current; previous?: typeof current }>(() => ({ active: current }));
  if (rows.active.stamp !== stamp || rows.active.line !== line || rows.active.next !== next || rows.active.successor !== current.successor) {
    const forward = !!song.playing && rows.active.stamp >= 0 && stamp > rows.active.stamp
      && rows.active.successor === stamp && (song.positionMs ?? stamp) - stamp < 860;
    setRows({ active: current, previous: forward ? rows.active : undefined });
  }
  const pair = (row: typeof current, leaving: boolean) =>
    <div key={row.stamp} className={leaving ? 'mix-cue-leave' : rows.previous ? 'mix-cue-enter' : undefined}
      aria-hidden={leaving || undefined}
      onAnimationEnd={leaving ? () => setRows(latest => latest.previous === row ? { active: latest.active } : latest) : undefined}>
      <strong title={row.line}>{row.line}</strong>{row.next && <span title={row.next}>{row.next}</span>}
    </div>;
  return <div className="mix-cues" data-ready={!!song.lyric}>
    {rows.previous && pair(rows.previous, true)}{pair(current, false)}
  </div>;
}

function NowPlaying({ song, refresh }: { song: Output; refresh: () => Promise<void> }) {
  const meta = [song.artist, song.album && song.album !== song.title ? song.album : null].filter(Boolean).join(' · ');
  const message = song.lyricsSource ? '前奏' : song.lyricsState === 'missing' ? '未找到此版本的同步歌词' : song.lyricsState === 'error' ? '暂时无法连接歌词源'
    : song.lyricsState === 'retrying' || song.lyricsState === 'searching' ? '正在匹配歌词…'
    : song.lyricsState === 'incomplete' ? '歌曲信息不完整，可导入 LRC' : '';
  const line = song.lyric || song.nextLyric || message;
  const next = song.lyric && (song.translation || song.nextLyric);
  return <div className="mix-playing">
    <div className="mix-album">
      {song.cover ? <img alt="" src={'data:image/jpeg;base64,' + song.cover}/> : <Disc3 size={68} strokeWidth={1}/>}
    </div>
    <div className="mix-track">
      <div className="mix-player-name">{song.source || '电脑播放器'}{song.kbps ? ' · ' + song.kbps + ' kbps' : ''}</div>
      <h2 title={song.title}>{song.title}</h2>
      {meta && <p title={meta}>{meta}</p>}
      {line && <CueRoll song={song} line={line} next={next}/>}
    </div>
    <div className="mix-transport"><Transport song={song} refresh={refresh}/></div>
    {!!song.durationMs && <div className="mix-elapsed">
      <time>{clock(song.positionMs || 0)}</time><progress aria-label="播放进度" value={song.positionMs || 0} max={song.durationMs}/><time>{clock(song.durationMs)}</time>
    </div>}
    <LyricsTools song={song} refresh={refresh}/>
  </div>;
}

export function ComputerOutput({ visible }: { visible: boolean }) {
  const { output, active, unavailable, failure, refresh } = useOutput(visible);
  const state = failure ? undefined : output;
  const local = player.current;
  const localPlaying = !!local && !player.audio.paused && !player.audio.ended && !player.buffering;
  const localFallback = !state?.capture && localPlaying && !!player.meter;
  const system = state?.key && !state.key.startsWith('dsc-') ? state : undefined;
  const localControl = local && (localPlaying || (!system && (!state?.sound || state.key === player.key)));
  const track = !localControl ? system : undefined;
  const signal = !active ? 'idle' : state?.capture && state.sound ? 'system' : localFallback ? 'local' : 'idle';
  const paused = localControl ? player.audio.paused : track?.playing === false;
  const status = signal === 'system' ? '正在接收声音' : signal === 'local' ? '本地文件频谱'
    : !desktopRuntime ? '浏览器仅支持本地文件' : failure ? '电脑输出不可用' : !state ? '正在连接…'
    : state.captureBlocked ? '电脑输出已停止' : unavailable ? '暂时无法读取电脑输出'
    : !state.capture ? '正在连接电脑输出…' : paused ? '已暂停' : '暂无声音';
  const title = localControl ? local.title : track?.title || '电脑声音';
  const tag = localControl ? [local.artist, player.source] : [track?.artist, track?.source];
  const byline = tag.filter(Boolean).join(' · ') || (state?.sound ? '系统音频输出' : '播放音乐或视频，查看左右声道的频谱。');
  return <section className="mix-output" aria-label="电脑声音">
    {track && <NowPlaying key={track.key} song={track} refresh={refresh}/>}
    <header><AudioLines size={18}/><h2>双声道频谱</h2>
      <span data-live={signal !== 'idle'} role="status">{status}</span>
    </header>
    <Spectrum signal={signal}/>
    {!track && <div className="mix-source">
      <span className="mix-source-icon"><MonitorSpeaker size={23} strokeWidth={1.6}/></span>
      <div className="mix-info"><b title={title}>{title}</b><small title={byline}>{byline}</small></div>
      {failure && <div role="alert">{failure}</div>}
    </div>}
    {(hostPlatform === 'macOS' || hostPlatform === 'Linux') && (state?.captureBlocked || unavailable) &&
      <OutputAccess blocked={!!state?.captureBlocked} refresh={refresh}/>}
    {hostPlatform === 'macOS' && <MacPlayerAccess refresh={refresh}/>}
    <ScreenSpeaker state={output} failure={failure} refresh={refresh}/>
  </section>;
}
