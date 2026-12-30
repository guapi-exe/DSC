import { RollingValue } from '../RollingValue';
import { type CSSProperties, memo, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';
import { createPortal } from 'react-dom';
import {
  FolderPlus, ListOrdered, AudioLines, Captions, ChevronDown, ChevronUp, ImagePlus,
  ListMusic, LoaderCircle, LocateFixed, Music, Pause, Play, Repeat, Repeat1, Search,
  SkipBack, SkipForward, Trash2, Type, Upload, Volume2, VolumeX, X,
} from 'lucide-react';
import { ComputerOutput, clock as time } from './MusicExplore';
import PageActions from '../PageActions';
import { desktopRuntime } from '../bridge';
import { player as p, type Track } from '../musicPlayer';
import '../music.css';

function fill(ratio: number): CSSProperties {
  return { '--fill': `${100 * Math.min(1, Math.max(0, ratio))}%` } as CSSProperties;
}

function Sleeve({song}:{song:Track}) {
  const [local,setLocal]=useState('');
  useEffect(()=>{
    const file=song.picture;
    if(!file || file.size>8*1024*1024 || !/^image\/(jpeg|png)$/.test(file.type)) {setLocal('');return;}
    const url=URL.createObjectURL(file);
    setLocal(url);
    return ()=>URL.revokeObjectURL(url);
  },[song.picture]);
  const seed=Array.from(song.title).reduce((s,c)=>s+c.charCodeAt(0),0);
  return <span className="mix-sleeve" data-ink={seed%5}>
    <i/>{local && <img alt="" src={local} loading="lazy" decoding="async" onError={()=>setLocal('')}/>}
  </span>;
}

function Rate() {
  return p.kbps ? <span className="mu-kbps" title="音频平均码率">{p.kbps} kbps</span> : null;
}

function Controls({ stage = false }: { stage?: boolean }) {
  const playing = !p.audio.paused;
  const more = p.queue.length > 1;
  return <div className="mu-transport" data-stage={stage}>
    <button aria-label="上一首" disabled={!more} onClick={() => p.step(-1)}><SkipBack size={20} fill="currentColor"/></button>
    <button className="mu-play" aria-label={p.buffering ? '取消缓冲' : playing ? '暂停' : '播放'} onClick={() => p.toggle()}>
      {p.buffering ? <LoaderCircle className="spin"/> : playing ? <Pause fill="currentColor"/> : <Play fill="currentColor"/>}
    </button>
    <button aria-label="下一首" disabled={!more} onClick={() => p.step(1)}><SkipForward size={20} fill="currentColor"/></button>
  </div>;
}

function Timeline({ song }: { song: Track }) {
  const { position, duration } = p;
  return <div className="mix-timeline">
    <time><RollingValue key={song.title} text={time(position)}/></time>
    <input type="range" className="mu-seek" style={fill(position / (duration || 1))}
      aria-label="播放进度" aria-valuetext={time(position)} max={duration || 1} value={Math.min(position, duration)} step={1}
      disabled={!duration} onChange={e => p.seek(e.target.valueAsNumber)}
      onKeyDown={e => {
        if (!['ArrowLeft','ArrowDown','ArrowRight','ArrowUp'].includes(e.key)) return;
        e.preventDefault();
        p.seek(position + (['ArrowLeft','ArrowDown'].includes(e.key) ? -5000 : 5000));
      }}/>
    <time>{duration ? time(duration) : '—'}</time>
  </div>;
}

let lastVolume = .65;
function Volume() {
  const v = p.audio.volume;
  const toggle = () => {
    if (v) lastVolume = v;
    p.audio.volume = v ? 0 : lastVolume;
  };
  return <div className="mu-volume">
    <button title={v ? '静音' : '恢复音量'} aria-label={v ? '静音' : '恢复音量'} onClick={toggle}>
      {v ? <Volume2 size={18}/> : <VolumeX size={18}/>}
    </button>
    <input type="range" style={fill(v)} aria-label="播放器音量" aria-valuetext={`${Math.round(v*100)}%`} max={100}
      value={Math.round(v*100)} onChange={e => p.audio.volume = e.target.valueAsNumber / 100}/>
  </div>;
}

function Order({ text = false }: { text?: boolean }) {
  const Mode = [ListOrdered, Repeat, Repeat1][p.mode];
  return <button title={p.modeName} aria-label={p.modeName} onClick={() => p.cycle()}><Mode size={18}/>{text && p.modeName}</button>;
}

function Cover({ song }: { song: Track }) {
  return p.cover ? <img src={p.cover.image} alt="专辑封面"/> : <Sleeve key={song.title} song={song}/>;
}

const Queue = memo(function Queue({ stage = false }: { stage?: boolean }) {
  useSyncExternalStore(p.subscribe, p.librarySnapshot);
  const [confirm, setConfirm] = useState(false);
  const list = useRef<HTMLDivElement>(null);
  const active = p.current;
  function locate(force = false) {
    const box = list.current;
    const current = box?.querySelector<HTMLElement>('[data-current=true]');
    if (box && current && (force || current.offsetTop < box.scrollTop || current.offsetTop + current.offsetHeight > box.scrollTop + box.clientHeight)) {
      box.scrollTop = current.offsetTop - (box.clientHeight - current.offsetHeight) / 2;
    }
  }
  useLayoutEffect(() => { locate(); setConfirm(false); }, [active]);
  return <div className="mu-queue">
    <header>
      {confirm ? <><strong>停止播放并清空？</strong>
        <button onClick={() => setConfirm(false)}>取消</button><button className="mu-danger" onClick={() => p.clear()}>清空</button></>
        : <>{!stage ? <strong>本地队列 <small>{p.queue.length} 首</small></strong> :
          <button className="mu-locate" title="定位当前歌曲" aria-label="定位当前歌曲" onClick={() => locate(true)}>
            <LocateFixed size={16}/>当前第 {p.index + 1} 首
          </button>}
          <button aria-label="停止并清空列表" title="停止并清空列表" onClick={() => setConfirm(true)}><Trash2 size={16}/></button></>}
    </header>
    <div className="mu-list" ref={list}>
      {p.queue.map((track, i) => {
        const current = track === active;
        return <div className="mix-queued" data-current={current} key={i}>
          <button aria-current={current} title={track.title} onClick={() => current ? p.toggle() : p.choose(i)}>
            <span className="mu-thumbnail">
              {current ? <Cover song={track}/> : <Sleeve song={track}/>}
              {current && <span>{!p.audio.paused ? <AudioLines size={18}/> : <Play size={15} fill="currentColor"/>}</span>}
            </span>
            <span className="mix-info"><b>{track.title}</b><small>{track.artist || '本地文件'}</small></span>
            <time>{current && p.duration ? time(p.duration) : track.file.name.split('.').pop()?.toUpperCase()}</time>
          </button>
          <button title="移除" aria-label={'移除 ' + track.title} onClick={() => p.remove(i)}><X size={15}/></button>
        </div>;
      })}
    </div>
  </div>;
});

function currentLine(position: number) {
  let lo = 0, hi = p.lines.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (p.lines[mid].ms <= position) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

// Keep the cue tree independent of progress ticks. Browsing never seeks the player.
const Lyrics = memo(function Lyrics({ active, lines, duration, large }: {
  active: number; lines: typeof p.lines; duration: number; large: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [browsing, setBrowsing] = useState(false);
  const manual = useRef(false);
  useLayoutEffect(() => {
    setBrowsing(false);
    manual.current = false;
  }, [lines]);
  useLayoutEffect(() => {
    const el = ref.current;
    const cue = el?.children[Math.max(0, active)] as HTMLElement | undefined;
    if (!el || !cue || browsing) return;
    const center = (smooth: boolean) => el.scrollTo({
      top: cue.offsetTop - (el.clientHeight - cue.offsetHeight) / 2,
      behavior: smooth && !matchMedia('(prefers-reduced-motion: reduce)').matches ? 'smooth' : 'instant',
    });
    center(manual.current);
    manual.current = true;
    let first = true;
    const observer = new ResizeObserver(() => { if (!first) center(false); first = false; });
    observer.observe(el);
    return () => observer.disconnect();
  }, [active, lines, large, browsing]);
  return <div className="mu-words">
    <div className="mu-lyrics" ref={ref} onWheel={() => setBrowsing(true)} onTouchMove={() => setBrowsing(true)}
      onKeyDown={e => { if (['PageUp','PageDown','ArrowUp','ArrowDown','Home','End','Tab'].includes(e.key)) setBrowsing(true); }}>
      {lines.map((line, i) => <button key={line.ms} aria-current={active === i} disabled={!duration || line.ms >= duration}
        title={`跳到 ${time(line.ms)}`} onClick={() => { setBrowsing(false); p.seek(line.ms); }}>
        {(line.text || '···').split('\n').map((part, j) => j ? <small key={j}>{part}</small> : <span key={j}>{part}</span>)}
      </button>)}
    </div>
    {browsing && <button className="mu-follow" onClick={() => setBrowsing(false)}><LocateFixed size={15}/>回到当前</button>}
  </div>;
});

type View = 'lyrics' | 'queue' | 'focus';
function Stage({ song, initial, close }: { song: Track; initial: View; close: () => void }) {
  const [view, setView] = useState<View>(initial);
  const dialog = useRef<HTMLDialogElement>(null);
  const picture = useRef<HTMLInputElement>(null);
  const lrc = useRef<HTMLInputElement>(null);
  const hasLyrics = !!p.lines.length;
  const large = view === 'focus' && hasLyrics;
  const retry = p.lyricState === 'missing' || p.lyricState === 'error';
  const manual = ['disabled', 'manual', 'incomplete'].includes(p.lyricState);
  const emptyText = p.loading ? '正在载入歌词…' : ['searching', 'retrying'].includes(p.lyricState) ? '正在匹配歌词…'
    : p.lyricState === 'interrupted' ? '正在重新连接播放器…'
    : p.lyricState === 'missing' ? '未找到此版本的同步歌词' : p.lyricState === 'error' ? '暂时无法连接歌词源'
    : p.lyricState === 'checking' ? '正在读取本地歌词…' : '暂无同步歌词';
  const queue = view === 'queue';
  useLayoutEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => node.close();
  }, []);
  const attach = <div className="mu-tools">
    <button disabled={p.loading} onClick={() => lrc.current?.click()}><Upload size={15}/>导入歌词</button>
    {desktopRuntime && song.artist && !hasLyrics && (manual || retry) && <button disabled={p.loading} title="按歌名和歌手查询同步歌词" onClick={() => void p.attach()}>
      {p.loading ? <LoaderCircle size={15} className="spin"/> : <Search size={15}/>}{p.loading ? '正在匹配' : retry ? '重新匹配' : '匹配歌词'}
    </button>}
  </div>;
  return createPortal(<dialog className="mu-stage" ref={dialog} onCancel={close} aria-label="大屏播放">
    <div className="mu-layout" data-large={large} style={{ '--mu-tint': p.cover?.tint || 'var(--online)' } as CSSProperties}>
      <header className="mu-bar">
        <button className="mu-close" aria-label="退出大屏" title="退出大屏 (Esc)" onClick={close}><ChevronDown size={21}/>收起</button>
        {large && <strong>{song.title}{song.artist && <small> · {song.artist}</small>} <Rate/></strong>}
        <div className="mu-tabs">
          <button aria-pressed={!queue} onClick={() => setView('lyrics')}><Captions size={17}/>歌词</button>
          <button aria-pressed={queue} onClick={() => setView('queue')}><ListMusic size={17}/>播放队列 <span>{p.queue.length}</span></button>
        </div>
        {hasLyrics && <button className="mu-size" aria-pressed={large} aria-label="大字歌词" title="切换大字歌词" onClick={() => setView(large ? 'lyrics' : 'focus')}><Type size={18}/><span>大字歌词</span></button>}
      </header>
      <div className="mu-body">
        {!large && <section className="mu-player" aria-label="播放器">
          <button className="mu-art" aria-label="选择歌曲封面" title="更换封面" onClick={() => picture.current?.click()}>
            <span className="mu-vinyl" aria-hidden="true"/>
            <Cover song={song}/>
            <span className="mu-replace"><ImagePlus size={17}/></span>
          </button>
          <div className="mu-description">
            <div><h2 title={song.title}>{song.title}</h2><div className="mu-byline"><small>{p.buffering ? '正在缓冲…' : [song.artist,p.source].filter(Boolean).join('  ·  ')}</small><Rate/></div></div>
          </div>
        </section>}
        <section className="mu-pane">
          {queue ? <Queue stage/> : hasLyrics ? <>
            <Lyrics active={currentLine(p.position)} lines={p.lines} duration={p.duration} large={large}/>
            {!large && attach}
          </> : <div className="mu-empty"><Music size={36} strokeWidth={1.5}/><b>{emptyText}</b>{attach}</div>}
        </section>
      </div>
      <footer className="mu-footer">
        <Timeline song={song}/><Order text/><Controls stage/><Volume/>
      </footer>
      <Alert/>
      <input hidden type="file" ref={picture} accept=".jpg,.jpeg,.png" onChange={e => {
        const file = e.target.files?.[0]; if (file) p.picture(file); e.target.value = '';
      }}/>
      <input hidden type="file" ref={lrc} accept=".lrc" onChange={e => {
        const file = e.target.files?.[0]; if (file) void p.attach(file); e.target.value = '';
      }}/>
    </div>
  </dialog>, document.body);
}

function Alert() {
  const text = p.error || p.lyricStatus;
  return text ? <div className="mix-alert" role="alert">{text}
    <button className="mix-icon" aria-label="关闭提示" onClick={() => p.dismiss()}><X size={15}/></button>
  </div> : null;
}

function LocalPlayer({ view, open }: { view: View | null; open: (next: View | null) => void }) {
  useSyncExternalStore(p.subscribe, p.snapshot);
  const song = p.current;
  useEffect(() => { if (!song) open(null); }, [song, open]);
  return <>
    {view && song ? <Stage song={song} initial={view} close={() => open(null)}/> : <Alert/>}
    {song && <section aria-label="本地播放器" className="mix-dock" style={{ '--mu-tint': p.cover?.tint || 'var(--online)' } as CSSProperties}>
      <div className="mix-current">
        <button aria-label="大屏播放" title="查看封面与歌词" onClick={() => open('lyrics')}>
          <span className="mix-thumb"><Cover song={song}/><ChevronUp size={22}/></span>
          <span className="mix-info"><b>{song.title}</b><span className="mu-byline"><small>{p.buffering ? '正在缓冲…' : song.artist || p.source}</small><Rate/></span></span>
        </button>
      </div>
      <div className="mix-middle"><Controls/><Timeline song={song}/></div>
      <div className="mix-tools">
        <Order/><Volume/>
        <button title="歌词" aria-label="歌词" onClick={() => open('lyrics')}><Captions size={19}/><span>歌词</span></button>
        <button title="播放队列" aria-label="播放队列" onClick={() => open('queue')}><ListMusic size={19}/>{p.queue.length}</button>
      </div>
    </section>}
  </>;
}

export default function MusicPage() {
  useSyncExternalStore(p.subscribe, p.librarySnapshot);
  const [view, open] = useState<View | null>(null);
  const files = useRef<HTMLInputElement>(null);
  return <div className="dsc-music">
    <PageActions><button className="button" onClick={() => files.current?.click()}>
      <FolderPlus size={16}/>添加本地音乐
    </button></PageActions>
    <input hidden type="file" ref={files} accept=".mp3,.flac,.wav,.lrc,.jpg,.jpeg,.png" multiple onChange={e => {
      const list = Array.from(e.target.files || []);
      if (list.length) p.add(list);
      e.target.value = '';
    }}/>
    <div className="mix-scroll">
      <ComputerOutput visible={!view}/>
      {p.current ? <Queue/> : <button className="mix-import" onClick={() => files.current?.click()}>
        <ListMusic size={24} strokeWidth={1.6}/>
        <span><strong>本地队列</strong><small>添加 MP3、FLAC 或 WAV 文件，可同时选择同名的 LRC 歌词和封面。</small></span>
      </button>}
    </div>
    <LocalPlayer view={view} open={open}/>
  </div>;
}
