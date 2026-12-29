import { zoneFormat } from '../zones';
import { idleRange } from '../../../protocol/screensaver';
import {useState,useRef,useEffect} from 'react';
import type {ReactNode,CSSProperties} from 'react';
import {ChevronRight,ChevronLeft,Check,LayoutGrid,RotateCw,Moon,Sun,SunMoon,Volume2,Timer,Settings,Monitor,GalleryHorizontalEnd,SlidersHorizontal,Network,Expand,Minimize2,Wifi} from 'lucide-react';
import {useAutoExtend} from '../useAutoExtend';
import {useDesk} from '../context';
import {useDeviceBrightness} from '../useDeviceBrightness';
import type {PanelDirection} from '../context';
import DevicePreview,{orderedCards} from '../DevicePreview';
import CardThumbnail from '../CardThumbnail';
import {CardIcon,Toggle} from '../ui';
import ChoiceMenu from './ChoiceMenu';
import {LayoutEditor,LiveHome} from '../HomeLayout';
import {tilePlan,place,orientationKey} from '../tilePlan';

function Option({icon:Icon,label,children}:{icon:typeof Sun;label:string;children:ReactNode}){
 return <div className="quick-option"><Icon size={18}/><span>{label}</span>{children}</div>;
}
function Slider({label,value,min=0,onChange,icon}:{label:string;value:number;min?:number;onChange:(v:number)=>void;icon:typeof Sun}){
 return <div className="quick-slider"><Option label={label} icon={icon}><strong>{value}%</strong></Option><input type="range" aria-label={label} value={value} min={min} max={100} style={{'--fill':(value-min)/(100-min)*100+'%'} as CSSProperties} onChange={e=>onChange(Number(e.target.value))}/></div>;
}
const times=(choices:number[],current:number)=>[...new Set([...choices,current])].sort((a,b)=>a-b).map(n=>({value:String(n),label:n===0?'关闭':n%60?n+' 秒':n/60+' 分钟'}));
function QuickSettings(){
 const canAutoExtend=useAutoExtend();
 const {app,deviceSettings:d,editDeviceSettings:edit,orientation:o,editOrientation,navigate,notify}=useDesk();
 const brightness=useDeviceBrightness();
 const hasImu=app.device.capabilities.includes('display.orientation');
 const fixed=[0,90,180,270].map(n=>({value:String(n),label:'锁定 '+n+'°'}));
 return <aside className="quick-controls" aria-label="快捷设置"><h2>{canAutoExtend?'显示模式':'屏幕控制'}</h2>
  {!canAutoExtend?(d.mode==='cards'?<button className="button" onClick={()=>navigate('streaming')}>选择共享屏幕</button>:<button className="button" type="button" onClick={()=>edit({mode:'cards'})}>返回桌面卡片</button>):<div className="desk-segments" role="group" aria-label="显示模式">{([['cards','卡片'],['wired','有线副屏'],['wireless','无线副屏']] as const).map(([mode,label])=><button type="button" key={mode} aria-pressed={d.mode===mode} onClick={()=>{
    if(mode!=='cards'&&!app.device.capabilities.includes('mode.'+mode)){notify('当前设备未提供该副屏模式。');return;}
    edit({mode});}}>{label}</button>)}</div>}
  <div className="quick-slider">
    <Option label="屏幕亮度" icon={Sun}>{brightness.hint&&<small style={{color:'var(--muted)'}}>{brightness.hint}</small>}<strong>{brightness.input.value}%</strong></Option>
    <input {...brightness.input}/>
  </div>
  {d.speakerVolume!=null&&<Slider icon={Volume2} label="播放音量" value={d.speakerVolume} onChange={speakerVolume=>edit({speakerVolume})}/>}
  <div className="quick-group">
    <Option icon={RotateCw} label="屏幕方向">{hasImu&&!o?<span>等待设备</span>:<ChoiceMenu label="屏幕方向" value={o?(o.automatic?(o.landscapeOnly?'horizontal':'all'):String(o.locked)):String(d.rotation)}
      options={[...(o?.landscapeOnly!==undefined?[{value:'horizontal',label:'仅上下翻转'}]:[]),...(o?[{value:'all',label:'四向自动'}]:[]),...fixed]}
      onChange={v=>{if(!o)edit({rotation:Number(v) as PanelDirection});else if(v==='horizontal'||v==='all')editOrientation({automatic:true,...(o.landscapeOnly!==undefined?{landscapeOnly:v==='horizontal'}:{})});else editOrientation({automatic:false,locked:Number(v) as PanelDirection});}}/>}</Option>
    <Option icon={Moon} label="自动屏保"><ChoiceMenu label="自动屏保"
      value={!d.idleClock.enabled?'0':d.idlePolicy.scheduled?'window':String(d.idleClock.idleSeconds)}
      options={[...times([0,60,180,300,600],d.idleClock.idleSeconds).map(v=>v.value==='0'?v:{...v,label:'全天 · '+v.label}),
        ...(d.idleClock.enabled&&d.idlePolicy.scheduled?[{value:'window',label:idleRange(d.idlePolicy)}]:[]),{value:'edit',label:'设置屏保时段…'}]}
      onChange={v=>v==='edit'?navigate('screensaver'):edit(v==='0'?{idleClock:{enabled:false}}:{idleClock:{enabled:true,idleSeconds:Number(v)},idlePolicy:{scheduled:false}})}/></Option>
    <Option icon={SunMoon} label="屏幕外观"><ChoiceMenu label="屏幕外观" value={d.theme} options={[{value:'light',label:'浅色'},{value:'dark',label:'深色'}]} onChange={v=>edit({theme:v==='dark'?'dark':'light'})}/></Option>
  </div>
  <div className="quick-group"><Option icon={GalleryHorizontalEnd} label="自动轮播"><Toggle label="自动轮播" checked={d.carouselEnabled} onChange={carouselEnabled=>edit({carouselEnabled})}/></Option>
   {d.carouselEnabled&&<Option icon={Timer} label="间隔"><ChoiceMenu label="轮播间隔" value={String(d.carouselSeconds)} options={times([5,10,15,30,60,120],d.carouselSeconds)} onChange={v=>edit({carouselSeconds:Number(v)})}/></Option>}
  </div>
  <button type="button" className="quick-more" onClick={()=>navigate('settings')}><SlidersHorizontal size={17}/>更多设备设置<ChevronRight size={16}/></button>
 </aside>;
}
const dock=[['模式',LayoutGrid],['副屏',Monitor],['网络',Network],['亮度',Sun],['声音',Volume2],['屏保',Moon],['设置',Settings]] as const;
export default function Overview(){
 const {app,deviceSettings:d,orientation,editDeviceSettings:edit,navigate,notify}=useDesk();
 const [detail,setDetail]=useState(false),[large,setLarge]=useState(false),[index,setIndex]=useState(0);
 const [editing,setEditing]=useState(false),[stream,setStream]=useState(false);
 const canView=app.device.connected&&!app.demoMode&&d.mode==='cards';
 const live=stream&&canView;
 useEffect(()=>{setStream(false);},[app.device.id,canView]);
 const drag=useRef<{x:number;y:number;tile?:string}|null>(null),strip=useRef<HTMLDivElement>(null);
 // The preview glass owns pointer events, including the gaps between cards.
 const tileAt=(element:HTMLElement,x:number,y:number)=>{
  if(!grid||live)return;
  for(const tile of Array.from(element.querySelectorAll<HTMLElement>('.home-tile[data-card-id]'))){
   const b=tile.getBoundingClientRect();
   if(x>=b.left&&x<b.right&&y>=b.top&&y<b.bottom)return tile.dataset.cardId;
  }
 };
 const rotation=orientation?(orientation.automatic?orientation.degrees:orientation.locked):d.rotation;
 const portrait=rotation===90||rotation===270;
 const model={...app,settings:{...d,rotation},device:portrait?{...app.device,width:app.device.height,height:app.device.width}:app.device};
 const all=orderedCards(model),cards=all.filter(c=>c.enabled),count=cards.length;
 const selected=Math.max(0,cards.findIndex(c=>c.manifest.id===d.activeCardId));
 const plan=tilePlan(cards,d.cardSpans,portrait,d.gridLayout),grid=d.layout==='grid'&&!detail;
 const pages=grid?plan.pages:count,base=grid?plan.pageFor(d.activeCardId):selected;
 const cycling=d.carouselEnabled&&!detail&&!large&&!live&&!editing&&pages>1;
 const page=(base+(cycling?index:0))%Math.max(1,pages);
 const current=grid?(page===base?selected:Math.max(0,cards.findIndex(c=>c.manifest.id===plan.first(page)))):page,card=cards[current];
 const hasDetail=card?.manifest.surfaces?.includes('detail')&&card.manifest.surfaces.includes('preview');
 const expanded=!!(detail&&hasDetail);
 const small=hasDetail&&!expanded&&!grid&&!live;
 const pick=(id:string)=>{setStream(false);setIndex(0);setDetail(false);edit({activeCardId:id});};
 const step=(delta:number)=>{if(count)pick(grid?plan.first(page+delta)!:cards[(current+delta+count)%count].manifest.id);};
 useEffect(()=>{if(!cycling)return;const timer=setInterval(()=>{if(!document.hidden)setIndex(i=>(i+1)%pages);},d.carouselSeconds*1000);return()=>clearInterval(timer);},[cycling,d.carouselSeconds,pages,selected]);
 useEffect(()=>{const target=strip.current?.querySelector<HTMLElement>('[aria-pressed=true]');if(target&&strip.current){const p=strip.current;if(target.offsetLeft<p.scrollLeft||target.offsetLeft+target.offsetWidth>p.scrollLeft+p.clientWidth)p.scrollLeft=target.offsetLeft;}},[current]);
 useEffect(()=>{if(!large)return;const exit=(e:KeyboardEvent)=>{if(e.key==='Escape')setLarge(false);};window.addEventListener('keydown',exit);return()=>window.removeEventListener('keydown',exit);},[large]);
 const date=zoneFormat(d.timeZone,new Date(),{year:'numeric',month:'long',day:'numeric',weekday:'short'});
 const preview={...model,settings:{...model.settings,activeCardId:card?.manifest.id||'',layout:expanded?'single' as const:d.layout,carouselEnabled:false}};
 function reorder(from:string,to:string){const ids=all.map(c=>c.manifest.id),i=ids.indexOf(from),j=ids.indexOf(to);if(i<0||j<0||i===j)return;
   if(d.layout==='grid'&&plan.grid[from]&&plan.grid[to]){
     const axis=orientationKey(portrait);
     const placements=place(cards.map(c=>c.manifest.id),plan.grid,portrait,from,plan.grid[to].cell,plan.grid[from].size);
     edit({gridLayout:{...d.gridLayout,[axis]:{...d.gridLayout?.[axis],...placements}},activeCardId:from});setIndex(0);return;
   }
   ids.splice(i,1);ids.splice(j,0,from);edit({cardOrder:ids});}
 return <div className="screen-hub"><section className={'hub-left'+(large?' is-large':'')}>
  <header className="hub-heading"><h2>{live?'实时预览':'本机预览'}</h2><div className="hub-actions">
    {canView&&<button type="button" className="text-button" onClick={()=>{setDetail(false);setStream(!live);}}>{live?'返回本机':'查看实机'}</button>}
    {!live&&<button className="text-button" type="button" disabled={!count} onClick={()=>setEditing(true)}><LayoutGrid size={15}/>布局</button>}
    {hasDetail&&!live&&<button type="button" className="text-button" onClick={()=>{if(!detail&&index)pick(card.manifest.id);setDetail(!detail);}}>{expanded?'返回首页':'查看详情'}</button>}
    <button type="button" className="icon-button" aria-label={large?'缩小预览':'放大预览'} onClick={()=>{if(!live&&!large&&index)pick(card.manifest.id);setLarge(!large);}}>{large?<Minimize2 size={17}/>:<Expand size={17}/>}</button>
  </div></header>
  <div className="hub-stage" data-portrait={portrait}>
   <button className="hub-prev" aria-label="上一张卡片" disabled={pages<2||live} onClick={()=>step(-1)}><ChevronLeft size={21}/></button>
   <div className="hub-frame" data-theme-screen={d.theme} data-small={!!small} data-live={live}
    onPointerDown={e=>{if(!live&&!expanded&&e.button===0&&e.isPrimary){drag.current={x:e.clientX,y:e.clientY,tile:tileAt(e.currentTarget,e.clientX,e.clientY)};e.currentTarget.setPointerCapture(e.pointerId);}}}
    onPointerCancel={()=>drag.current=null} onPointerUp={e=>{
      if(!e.isPrimary)return;
      const start=drag.current;drag.current=null;if(!start)return;
      const dx=e.clientX-start.x,dy=e.clientY-start.y;
      if(Math.abs(dx)>36&&Math.abs(dx)>Math.abs(dy)){step(dx<0?1:-1);return;}
      if(start.tile&&Math.hypot(dx,dy)<9&&start.tile===tileAt(e.currentTarget,e.clientX,e.clientY)&&start.tile!==d.activeCardId)pick(start.tile);
    }}
    onDoubleClick={e=>{
      if(small){if(index)pick(card.manifest.id);setDetail(true);return;}
      const id=tileAt(e.currentTarget,e.clientX,e.clientY),target=cards.find(c=>c.manifest.id===id);
      if(target?.manifest.surfaces?.includes('detail')&&target.manifest.surfaces.includes('preview')){
       if(index||id!==d.activeCardId)pick(target.manifest.id);
       setDetail(true);
      }
    }}>
    <div className="hub-glass">
     {live?<LiveHome deviceId={app.device.id}/>:<>
     {(small||grid)&&<div className="hub-date" data-grid={grid}><strong>DSC</strong>{date}{grid&&<span className="home-right">通知　｜　控制中心<Wifi/></span>}</div>}
     <div className="hub-scene" key={grid?'page'+page:card?.manifest.id+String(expanded)}><DevicePreview app={preview} compact homeSurface={expanded?'detail':'preview'} onError={e=>notify(e,'error')}/></div>
     {(small||grid)&&<><div className="hub-dots" data-grid={grid} aria-hidden="true">{pages>1&&Array.from({length:pages},(_,i)=><i key={i} data-active={i===page}/>)}</div><div className="hub-dock" data-grid={grid} aria-hidden="true">{dock.map(([name,Icon])=><span key={name}><Icon size={15}/>{name}</span>)}</div></>}
     </>}
    </div>
   </div>
   <button className="hub-next" aria-label="下一张卡片" disabled={pages<2||live} onClick={()=>step(1)}><ChevronRight size={21}/></button>
  </div>
  <header className="hub-heading"><h2>显示卡片</h2><button className="text-button" onClick={()=>navigate('cards')}>管理卡片<ChevronRight size={15}/></button></header>
  <div className="hub-strip" ref={strip} aria-label="显示卡片">{(grid?plan.tiles.map(t=>cards.find(c=>c.manifest.id===t.id)!):cards).map(c=>{
    const i=cards.indexOf(c),id=c.manifest.id,sm=c.manifest.surfaces?.includes('preview');
    return <button key={id} draggable aria-pressed={current===i} className="hub-thumb" title={c.manifest.name+' · 拖动排序'} onClick={()=>pick(id)}
      onDragStart={e=>e.dataTransfer.setData('application/x-dsc-card',id)} onDragOver={e=>e.preventDefault()} onDrop={e=>{e.preventDefault();reorder(e.dataTransfer.getData('application/x-dsc-card'),id);}}>
      <CardThumbnail theme={d.theme} card={c} surface={sm?'preview':undefined} width={sm?548:app.device.width} height={sm?322:app.device.height} revision={JSON.stringify([c.settings,c.manifest.version,d.timeZone,app.data.receivedAt])}/>
      <span><CardIcon card={c} size={16}/><span>{c.manifest.name}</span>{current===i&&d.layout==='single'&&<Check size={15}/>}</span>
    </button>;})}</div>
 </section><QuickSettings/>{editing&&<LayoutEditor cards={cards} all={all} settings={d} portrait={portrait} close={()=>setEditing(false)} apply={patch=>{setDetail(false);setIndex(0);edit(patch);}}/>}</div>;
}
