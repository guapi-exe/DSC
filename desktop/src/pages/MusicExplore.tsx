import { memo, useCallback, useEffect, useRef, useState } from 'react';
import { AudioLines, LoaderCircle, MonitorSpeaker, Pause, Play, SkipBack, SkipForward, Speaker } from 'lucide-react';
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
  title?: string; artist?: string; source?: string; key?: string; playing?: boolean;
  durationMs?: number; positionMs?: number; kbps?: number;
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
  const version = useRef(0);
  const refresh = useCallback(async () => {
    if (!desktopRuntime || document.hidden) return;
    const request = ++version.current;
    try {
      const state = await command<Output>('music_output');
      if (request === version.current) { setOutput(state); setFailure(''); }
    } catch (e) {
      if (request === version.current) setFailure(errorText(e));
    }
  }, []);
  useEffect(() => {
    if (!active || !desktopRuntime) return;
    void refresh();
    const timer = window.setInterval(refresh, 700);
    return () => { clearInterval(timer); ++version.current; };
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
    : state.linked ? '仅同步频谱' : '正在连接音乐卡片…';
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
    <header><AudioLines size={18}/><h2>双声道频谱</h2>
      <span data-live={signal !== 'idle'} role="status">{status}</span>
    </header>
    <Spectrum signal={signal}/>
    <div className="mix-source">
      <span className="mix-source-icon"><MonitorSpeaker size={23} strokeWidth={1.6}/></span>
      <div className="mix-info"><b title={title}>{title}</b><small title={byline}>{byline}</small></div>
      {!!track?.kbps && <span className="mu-kbps">{track.kbps} kbps</span>}
      {!!track?.durationMs && <time>{clock(track.positionMs || 0)} / {clock(track.durationMs)}</time>}
      {track && <Transport key={track.key} song={track} refresh={refresh}/>}
      {failure && <div role="alert">{failure}</div>}
    </div>
    {(hostPlatform === 'macOS' || hostPlatform === 'Linux') && (state?.captureBlocked || unavailable) &&
      <OutputAccess blocked={!!state?.captureBlocked} refresh={refresh}/>}
    {hostPlatform === 'macOS' && <MacPlayerAccess refresh={refresh}/>}
    <ScreenSpeaker state={output} failure={failure} refresh={refresh}/>
  </section>;
}
