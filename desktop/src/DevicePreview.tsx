import { WeatherCity } from './WeatherCity';
import { useWindowVisible } from './visibility';
import {CardMotion, motion} from './motion';
import { useEffect, useRef, useState, useLayoutEffect } from 'react';
import { ChevronLeft, ChevronRight, Circle, Monitor, MousePointer2, RotateCcw } from 'lucide-react';
import { command } from './bridge';
import type { AppState, CardEvent, CardScene, InstalledCard } from './types';
import Scene from './Scene';
import {tilePlan,type Tile} from './tilePlan';
import { errorText } from './ui';

export function orderedCards(app: AppState): InstalledCard[] {
  return [...app.cards].sort((a, b) => {
    const ai = app.settings.cardOrder.indexOf(a.manifest.id), bi = app.settings.cardOrder.indexOf(b.manifest.id);
    return (ai < 0 ? 999 : ai) - (bi < 0 ? 999 : bi);
  });
}

export default function DevicePreview({ app, activeCard, onActive, onError, compact = false, homeSurface }: { app: AppState; activeCard?: string; onActive?: (id: string) => void; onError?: (message: string) => void; compact?: boolean; homeSurface?: Surface }) {
  const visible = useWindowVisible();
  const [carouselId, setCarouselId] = useState('');
  const cards = orderedCards(app).filter(card => card.enabled);
  const cardKey = cards.map(card => card.manifest.id).join(',');
  const selectedId = activeCard || carouselId || app.settings.activeCardId;
  const selected = cards.find(c => c.manifest.id === selectedId) || cards[0];
  const grid = !activeCard && app.settings.layout === 'grid';
  const plan=tilePlan(cards,app.settings.cardSpans,[90,270].includes(app.settings.rotation),app.settings.gridLayout);
  const page=plan.pageFor(selected?.manifest.id||'');
  const tiles=plan.tiles.filter(t=>t.page===page);
  useEffect(() => {
    setCarouselId('');
    if (!visible || homeSurface || activeCard || !app.settings.carouselEnabled || !cards.length) return;
    let index = Math.max(0, cards.findIndex(card => card.manifest.id === app.settings.activeCardId));
    const timer = window.setInterval(() => {
      index = grid?Math.max(0,cards.findIndex(c=>c.manifest.id===plan.first(plan.pageFor(cards[index].manifest.id)+1))):(index + 1) % cards.length;
      setCarouselId(cards[index].manifest.id);
    }, app.settings.carouselSeconds * 1000);
    return () => window.clearInterval(timer);
  }, [visible, homeSurface, activeCard, app.settings.activeCardId, app.settings.carouselEnabled, app.settings.carouselSeconds, cardKey, grid, app.settings.gridLayout, app.settings.cardSpans, app.settings.rotation]);
  const selectNext = onActive ? (delta: number) => {
    if (!cards.length) return;
    const index = cards.findIndex(card => card.manifest.id === selected?.manifest.id);
    onActive(grid?plan.first(page+delta)!:cards[(index + delta + cards.length) % cards.length].manifest.id);
  } : undefined;
  const shown = grid ? tiles.map(t=>cards.find(c=>c.manifest.id===t.id)!) : selected ? [selected] : [];
  return <PreviewWorkspace app={app} shown={shown} selected={selected} grid={grid} tiles={tiles} units={plan.height}
    visible={visible} compact={compact} count={grid?plan.pages:cards.length} index={grid?page:selected ? cards.indexOf(selected) : -1}
    onStep={selectNext} onError={onError} homeSurface={homeSurface}/>;
}

type Surface = 'preview' | 'detail';
type PreviewProps = {
  app: AppState; shown: InstalledCard[]; selected?: InstalledCard; grid: boolean;
  tiles:Tile[]; units:number;
  visible: boolean; compact: boolean; count: number; index: number;
  homeSurface?:Surface; onStep?: (delta: number) => void; onError?: (message: string) => void;
};

function PreviewWorkspace({ app, shown, selected, grid, tiles, units, visible, compact, count, index, onStep, onError, homeSurface }: PreviewProps) {
  const surfaces = selected?.manifest.surfaces;
  const dual = !grid && Boolean(surfaces?.includes('preview') && surfaces.includes('detail'));
  const [weatherOpen,setWeatherOpen]=useState(false);
  const [selectedSurface, setSurface] = useState<Surface>('preview');
  const currentId=selected?.manifest.id;
  const previous=useRef(currentId);
  useLayoutEffect(()=>{if(previous.current!==currentId){previous.current=currentId;setSurface('preview');}},[currentId]);
  const surface = homeSurface ?? (previous.current===currentId?selectedSurface:'preview');
  const small = dual && surface === 'preview';
  const quarterTurn = !homeSurface && (app.settings.rotation === 90 || app.settings.rotation === 270);
  const logicalWidth = small ? 548 : quarterTurn ? app.device.height : app.device.width;
  const logicalHeight = small ? 322 : quarterTurn ? app.device.width : app.device.height;
  const frameWidth = quarterTurn ? logicalHeight : logicalWidth;
  const frameHeight = quarterTurn ? logicalWidth : logicalHeight;
  const width = logicalWidth,height = logicalHeight;
  const requestedSurface = grid?'preview':dual ? surface : undefined;
  const frameKey = [grid?'grid':currentId,requestedSurface, width, height,grid?JSON.stringify(tiles):''].join('/');
  const [frame, setFrame] = useState<{ key: string; scenes: CardScene[];cards:InstalledCard[];tiles:Tile[];grid:boolean;units:number }>({ key: '', scenes: [],cards:[],tiles:[],grid,units });
  const stage=useRef<HTMLDivElement>(null);
  const lastSurface=useRef({index,surface:''});
  useLayoutEffect(()=>{
    if(!frame.key)return;
    const prev=lastSurface.current;
    const current=frame.key.split('/')[1]||'preview';
    const step=prev.index-index;
    const kind=!prev.surface?'preview':prev.surface!==current?(current==='detail'?'open':'back'):'swipe';
    lastSurface.current={index,surface:current};
    const opt=motion(kind,app.settings.appearance?.motion);
    if(!opt.duration||!stage.current)return;
    const dir=count>2&&Math.abs(step)===count-1?Math.sign(step):-Math.sign(step);
    const from=kind==='swipe'?'translateX('+dir*5+'%)':kind==='open'?'scale(.955)':kind==='back'?'scale(1.025)':'translateY(3px)';
    const a=stage.current.animate?.([{opacity:.86,transform:from},{opacity:1,transform:'none'}],opt);
    return()=>a?.cancel();
  },[frame.key]);
  const [previewError, setPreviewError] = useState('');
  const [revision, setRevision] = useState(0);
  const sending = useRef(false);

  const frames = useRef(new Map<string,{stamp:string;source?:string;next:number;scene:CardScene}>());
  const detailEntry=useRef('');
  const sourceCards=useRef(shown);
  sourceCards.current=shown;
  // Same-version edits still invalidate immediately. Keep the source by reference;
  // avoid concatenating or hashing large script bodies on every sensor update.
  const sources=useRef<(string|undefined)[]>([]);
  if(sources.current.length!==shown.length||shown.some((c,i)=>sources.current[i]!==c.source)){
    sources.current=shown.map(c=>c.source);
  }
  const sourceKey=sources.current;
  const resourceKey=JSON.stringify(shown.map(c=>[c.manifest.id,c.manifest.version,c.manifest.refreshMs,c.settings]));
  useEffect(() => {
    if (!visible) {detailEntry.current=''; frames.current.clear();return;}
    let active=true,rendering=false,first=true;
    const current=sourceCards.current;
    const ids=new Set(current.map(c=>c.manifest.id));
    for(const id of frames.current.keys()) if(!ids.has(id)) frames.current.delete(id);
    if(requestedSurface!=='detail')detailEntry.current='';
    async function refresh(){
      if(rendering||document.hidden||!active)return;
      rendering=true;
      try{
        const now=performance.now();let changed=false;
        const scenes=await Promise.all(current.map(async (card,i)=>{
          const id=card.manifest.id;
          const settings=card.settings;
          const w=grid?Math.round(tiles[i].w*width/1024):width;
          const h=grid?Math.round(tiles[i].innerHeight*width/1024):height;
          const stamp=JSON.stringify([card.manifest.version,settings,w,h,requestedSurface,app.settings.theme,app.settings.timeZone,app.device.id,app.demoMode,revision,app.data.cardStatus?.[id],id==='ai-usage'?app.data.usage.freshness:null]);
          const last=frames.current.get(id);
          const entering=requestedSurface==='detail'&&detailEntry.current!==id;
          if(!entering&&last?.stamp===stamp&&last.source===card.source&&last.next>now)return last.scene;
          const seconds=Number(settings.dscEvery);
          const ms=Number.isFinite(seconds)&&seconds>0?Math.min(300,seconds)*1000:
             Math.max(1000,Math.min(card.manifest.refreshMs||1000,300000));
          const scene=await command<CardScene>('render_card_preview',{
            id,width:w,height:h,theme:app.settings.theme,...(entering?{entering:true}:{}),...(requestedSurface?{surface:requestedSurface}:{})
          });
          if(active){
            if(entering)detailEntry.current=id;
            frames.current.set(id,{stamp,source:card.source,next:now+ms,scene});
          }
          changed=true;
          return scene;
        }));
        if(active){
          if(changed||first){first=false;setFrame({key:frameKey,scenes,cards:current,tiles,grid,units});}
          setPreviewError('');
        }
      }catch(error){if(active)setPreviewError(errorText(error));}
      finally{rendering=false;}
    }
    const wake=()=>{if(!document.hidden)void refresh();};
    void refresh();const timer=window.setInterval(refresh,500);
    document.addEventListener('visibilitychange',wake);
    return ()=>{active=false;window.clearInterval(timer);document.removeEventListener('visibilitychange',wake);};
  },[visible,frameKey,requestedSurface,width,height,revision,app.settings.theme,app.settings.timeZone,app.device.id,app.demoMode,app.data.cardStatus,app.data.usage.freshness,resourceKey,sourceKey]);

  const sendEvent = async (id: string, event: CardEvent, navigation?: 'home') => {
    if (sending.current) return;
    sending.current = true;
    try {
      await command<CardScene>('dispatch_card_event', { id, event });
      if (navigation === 'home') setSurface('preview');
      setRevision(value => value + 1);
    } catch (error) { onError?.(errorText(error)); }
    finally { sending.current = false; }
  };
  const legacyEvent = (event: CardEvent) => {
    if (selected) void sendEvent(selected.manifest.id, event);
  };
  const stageWidth = dual ? Math.min(548, 365 * frameWidth / frameHeight) : 245 * frameWidth / frameHeight;
  return <div className={`preview-shell ${compact ? 'compact' : ''}`}>
    {weatherOpen&&<WeatherCity key={app.device.id} onClose={()=>{setWeatherOpen(false);setRevision(v=>v+1)}}/>}
    <div className="preview-workspace">
      {dual && !homeSurface && <div className="segmented" role="group" aria-label="卡片预览界面">
        {(['preview', 'detail'] as const).map(value => <button key={value} type="button"
          aria-pressed={surface === value} className={surface === value ? 'selected' : ''} onClick={() => setSurface(value)}>
          {value === 'preview' ? '首页小卡' : '详情'}
        </button>)}
      </div>}
      <div className="device-object" style={{ '--preview-width': `${stageWidth}px` } as React.CSSProperties}>
        <CardMotion.Provider value={app.settings.appearance?.motion}><div ref={stage} className="device-screen" data-motion={app.settings.appearance?.motion} style={{ aspectRatio: `${frameWidth}/${frameHeight}` }}>
          {previewError ? <div className="preview-empty"><Monitor size={30}/><span>卡片预览失败</span><small>{previewError}</small></div>
            : !shown.length ? <div className="preview-empty"><Monitor size={30}/><span>还没有启用的卡片</span><small>请启用至少一张卡片。</small></div>
            : <div className={grid ? 'screen-grid home-grid' : 'screen-single'} style={{ width: `${logicalWidth / frameWidth * 100}%`, height: `${logicalHeight / frameHeight * 100}%`,
              position: 'absolute', top: '50%', left: '50%', background:grid?(app.settings.theme==='dark'?'#1A1A1D':'#F5F5F7'):undefined,transform: `translate(-50%, -50%) rotate(${homeSurface?0:app.settings.rotation}deg)` }}>
              {frame.grid===grid && frame.scenes.map((scene, i) => {
                const card = frame.cards[i];
                if(grid){const t=frame.tiles[i];return <div className="home-tile" key={t.id} data-card-id={t.id} style={{left:t.x/10.24+'%',top:t.y/frame.units*100+'%',width:t.w/10.24+'%',height:t.h/frame.units*100+'%',background:scene.background}}>
                  <Scene card={card} scene={scene} label={card.manifest.name+'预览'}/></div>;}
                return <Scene card={card} key={card.manifest.id} scene={scene} label={`${card.manifest.name}预览`}
                  onAction={frame.key!==frameKey || grid || compact ? undefined : (id, navigation) => {
                    const action=scene.actions?.find(a=>a.id===id);
                    if(card.builtin&&card.manifest.id==='weather'){
                      if(id==='refresh'){void command('device_weather',{deviceId:app.device.id,patch:{type:'refresh'}}).then(()=>setRevision(v=>v+1),e=>onError?.(errorText(e)));return;}
                      if(['location','computer','network','keys'].includes(id)||id.startsWith('place')){setWeatherOpen(true);return;}
                    }
                    if(action?.notes){onError?.('便签内容操作请打开“桌面便签”页面。');return;}
                    if(action?.clock){onError?.('计时和闹钟操作请打开“时钟”页面。');return;}
                    void sendEvent(card.manifest.id, { type: 'action', id }, navigation);
                  }}/>;
              })}
              {!grid && !homeSurface && !small && app.settings.showStatusBar && <svg viewBox={`0 0 ${logicalWidth} 28`} className="preview-status-overlay" style={{ height: `${28 / logicalHeight * 100}%` }}><rect width={logicalWidth} height={28} fill="#101820"/><text x={12} y={4} dominantBaseline="text-before-edge" fill="#A0B0BC" fontSize={14} fontFamily="Segoe UI, sans-serif">DSC · 转动换卡 · 短按进入</text></svg>}
            </div>}
        </div></CardMotion.Provider>
      </div>
      {!homeSurface&&<div className="preview-spec"><span>{frameWidth} × {frameHeight}</span><span>{app.settings.fpsLimit} FPS 上限</span><span>{app.settings.rotation}°</span></div>}
    </div>
    {!compact && <div className="preview-footer">
      <div className="preview-card-name"><span>{grid ? '多卡桌面' : selected?.manifest.name || '无卡片'}</span><span className="muted">{app.settings.carouselEnabled ? '自动轮播' : '当前卡片'}</span></div>
      <div className="preview-pagination"><button className="icon-button" aria-label="上一张卡片" title="上一张卡片" disabled={!count || !onStep} onClick={() => onStep?.(-1)}><ChevronLeft size={18}/></button>
        <span>{index + 1} / {count}</span><button className="icon-button" aria-label="下一张卡片" title="下一张卡片" disabled={!count || !onStep} onClick={() => onStep?.(1)}><ChevronRight size={18}/></button></div>
    </div>}
    {!compact && dual && <p className="event-controls">可预览页面切换；便签与时钟操作请进入对应功能页。</p>}
    {!compact && !grid && !dual && selected && <details className="event-controls"><summary><MousePointer2 size={14}/>模拟设备滚轮与按键</summary><div>
      <button className="button button-small" onClick={() => legacyEvent({type:'rotate', delta:-1})}>向左旋转</button>
      <button className="button button-small" onClick={() => legacyEvent({type:'click'})}><Circle size={13}/>按下</button>
      <button className="button button-small" onClick={() => legacyEvent({type:'rotate', delta:1})}>向右旋转</button>
      <button className="button button-small" onClick={() => legacyEvent({type:'back'})}><RotateCcw size={13}/>返回</button>
    </div></details>}
  </div>;
}
