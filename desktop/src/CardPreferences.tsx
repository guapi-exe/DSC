import {useEffect,useState} from 'react';
import {ArrowDownToLine, ChartArea, ChartColumn, ChartLine, ChevronDown, ChevronUp, CircleAlert, GripVertical, History, Palette, RefreshCw, RotateCcw, Trash2} from 'lucide-react';
import {command,desktopRuntime,chooseExportPath} from './bridge';
import {useDesk} from './context';
import {errorText,Modal,Toggle} from './ui';
import type {CardSetting,InstalledCard} from './types';
import {WeatherCity} from './WeatherCity';
import {CardDraftPreview} from './CardDraftPreview';
import './CardPreferences.css';

const START:Record<string,string>={last:'上次查看',fleet:'总览',status:'状态',camera:'监控',ams:'耗材',control:'控制',history:'记录',connection:'连接',cpu:'CPU',gpu:'GPU',memory:'内存',network:'网络',performance:'性能',device:'设备信息',overview:'总览',trends:'趋势',sources:'来源',clock:'时钟',timer:'定时器',stopwatch:'秒表',alarms:'闹钟',all:'全部',pinned:'置顶',tasks:'待办',archive:'归档',forecast:'天气预报',metrics:'气象指标',calendar:'月历'};
const ACCENTS:Record<string,[string,string]>={auto:['自动',''],blue:['蓝色','#518EDF'],teal:['青绿','#249C89'],purple:['紫色','#9373DB'],amber:['琥珀','#CD862C'],rose:['玫瑰','#D36B82'],slate:['岩灰','#7C8CA1']};
const DENSITY:Record<string,string>={compact:'精简',standard:'标准',detailed:'详细'};
const CHARTS:Record<string,[string,typeof ChartLine|null]>={auto:['自动',null],line:['折线',ChartLine],area:['面积',ChartArea],bars:['柱状',ChartColumn]};
const STATUS:Record<string,string>={loading:'加载中',ready:'正常',cached:'缓存',stale:'已过期',offline:'离线',error:'异常',unconfigured:'未配置'};
const tabs={view:'显示',version:'版本',budget:'性能'};
type Tab=keyof typeof tabs;
type Row={key:string;version:string;sha256:string;bytes:number;savedAt:number;protected:boolean;restore:boolean};
type Version={id:string;version:string;sha256:string;bytes:number;revision:string;pinned:boolean;history:Row[];release?:{version:string;sha256:string;key:string;different:boolean}};
type Metric={version:string;sourceHash:string;refreshMs:number;samples:number;failures:number;cacheHits:number;status:string;nodes:number;maxNodes:number;nodeBudget:number;heapBytes:number;peakHeapBytes:number;heapBudget:number;lastUs:number;avgUs:number;peakUs:number;ageMs:number;hz?:number;preview:boolean};
type FrameMetric=Metric & {cacheMisses?:number;cacheHitRate?:number|null;luaP95Us?:number;frameSamples?:number;frameLastUs?:number;frameAvgUs?:number;frameP95Us?:number;framePeakUs?:number;slowFrames?:number;frameBudgetUs?:number};
const bytes=(n:number)=>n>=1048576?(n/1048576).toFixed(1)+' MiB':(n/1024).toFixed(1)+' KiB';
function optionLabel(key:string,v:string){
 if(key==='dscStart')return START[v]??v;
 if(key==='dscEvery')return v==='auto'?'跟随卡片':Number(v)>=60?Number(v)/60+' 分钟':v+' 秒';
 return v;
}
function Swatches({spec,saved,change}:{spec:CardSetting;saved:unknown;change:(v:string)=>void}){
 return <div className="cp-swatches" role="group" aria-label={spec.label}>{spec.options?.map(v=>{
  const [name,color]=ACCENTS[v]??[v,''];
  return <button key={v} title={name} aria-label={name} aria-pressed={saved===v} onClick={()=>change(v)}>{color?<i style={{backgroundColor:color}}/>:name}</button>;
 })}</div>;
}
function PaneRow({spec,saved,change,cardId}:{spec:CardSetting;saved:unknown;change:(v:unknown)=>void;cardId:string}){
 const {label,key,options,type}=spec;
 const title=key==='dscStart'&&cardId==='pc-monitor'?'首要指标':label;
 return <div className="cp-row"><span>{title}</span>
 {type==='boolean'?<Toggle label={title} checked={Boolean(saved)} onChange={change}/>:
 key==='dscDensity'?<div role="group" aria-label={title} className="segmented cp-density">{options?.map(v=><button key={v} aria-pressed={v===saved} className={v===saved?'selected':''} onClick={()=>change(v)}>{DENSITY[v]??v}</button>)}</div>:
 key==='dscChart'?<div role="group" aria-label={title} className="segmented cp-density cp-chart">{options?.map(v=>{
  const [name,Icon]=CHARTS[v]??[v,null];
  return <button key={v} title={name} aria-label={name} aria-pressed={v===saved} className={v===saved?'selected':''} onClick={()=>change(v)}>{Icon?<Icon size={17}/>:name}</button>;
 })}</div>:
 key==='dscAccent'?<Swatches spec={spec} saved={saved} change={change}/>:
 type==='select'?<select aria-label={title} value={String(saved??'')} onChange={e=>change(e.target.value)}>{options?.map(v=><option key={v} value={v}>{key==='dscStart'&&cardId==='pc-monitor'&&v==='last'?'默认顺序':optionLabel(key,v)}</option>)}</select>:
 type==='number'?<input aria-label={title} type="number" min={spec.min} max={spec.max} value={Number(saved??0)} onChange={e=>change(Number(e.target.value))}/>:
 <textarea aria-label={title} value={String(saved??'')} rows={2} onChange={e=>change(e.target.value)}/>}
 </div>;
}
type Preferences=Record<string,unknown>;
const fieldNumber=(s:CardSetting)=>s.key.slice('dscField'.length);
function FieldList({fields,order,accents,prefs,change}:{fields:CardSetting[];order?:CardSetting;accents:CardSetting[];prefs:Preferences;change:(key:string,value:unknown)=>void}){
 const [drag,start]=useState('');const [over,hover]=useState('');
 const [editing,edit]=useState('');
 const allowed=String(order?.default??'').split(',').filter(n=>fields.some(f=>fieldNumber(f)===n));
 const saved=String(prefs.dscOrder??'').split(',');
 const ids=Array.from(new Set([...saved.filter(n=>allowed.includes(n)),...allowed]));
 const rows=[...ids.map(n=>fields.find(f=>fieldNumber(f)===n)!),...fields.filter(f=>!ids.includes(fieldNumber(f)))];
 function move(from:number,to:number){
  if(from===to||from<0||to<0||from>=ids.length||to>=ids.length)return;
  const next=ids.slice();next.splice(to,0,...next.splice(from,1));change('dscOrder',next.join(','));
 }
 const stop=()=>{start('');hover('');};
 return <section className="cp-fields">
  <div className="cp-fields-title"><h3>桌面展示</h3>{order&&ids.length>1&&<button className="cp-order-reset" disabled={prefs.dscOrder===order.default} onClick={()=>change(order.key,order.default)}><RotateCcw size={13}/>默认顺序</button>}</div>
  {rows.map((s,i)=>{
   const movable=ids.length>1&&i<ids.length;
   const accent=accents.find(c=>c.key==='dscAccent'+fieldNumber(s));
   const [colorName,ink]=ACCENTS[String(accent&&prefs[accent.key])]??ACCENTS.auto;
   const expanded=editing===s.key;
   return <div key={s.key} className={'cp-row cp-field'+(drag===s.key?' dragging':over===s.key?' drop-target':'')}
    onDragOver={e=>{if(movable&&drag){e.preventDefault();e.dataTransfer.dropEffect='move';hover(s.key);}}}
    onDrop={e=>{if(movable&&drag){e.preventDefault();move(rows.findIndex(f=>f.key===drag),i);stop();}}}>
    {movable&&<span className="cp-grip" draggable title="拖动排序" onDragStart={e=>{
     e.dataTransfer.effectAllowed='move';e.dataTransfer.setData('text/plain',s.key);start(s.key);
    }} onDragEnd={stop}><GripVertical size={16}/></span>}
    <div className="cp-field-name">{s.label}</div>
    {accent&&<button type="button" className="icon-button cp-ink" aria-expanded={expanded} aria-label={s.label+'强调色'} title={s.label+' · '+colorName} onClick={()=>edit(expanded?'':s.key)}>
     {ink?<i style={{background:ink}}/>:<Palette size={16}/>}
    </button>}
    {movable&&<div className="cp-actions">{([-1,1] as const).map(offset=>{
     const Icon=offset<0?ChevronUp:ChevronDown;const text=(offset<0?'上移':'下移')+s.label;
     return <button type="button" className="icon-button" key={offset} aria-label={text} title={text} disabled={i+offset<0||i+offset>=ids.length} onClick={()=>move(i,i+offset)}><Icon size={16}/></button>;
    })}</div>}
    <Toggle label={s.label} checked={Boolean(prefs[s.key])} onChange={v=>change(s.key,v)}/>
    {accent&&expanded&&<Swatches spec={accent} saved={prefs[accent.key]} change={v=>change(accent.key,v)}/>}
   </div>;
  })}
 </section>;
}
function Meter({title,now,max,label,foot}:{title:string;now:number;max:number;label:string;foot:string}){
 const pct=100*now/max;
 return <div className="cp-meter"><div><span>{title}</span><strong>{label}</strong></div><div className="cp-track"><i className={pct>100?'over':''} style={{width:Math.min(100,pct)+'%'}}/></div><small>{foot}</small></div>;
}
function Budget({m,version}:{m:FrameMetric;version?:Version}){
 const ms=(v?:number)=>v==null?'—':(v/1000).toFixed(2)+' ms';
 const rate=m.hz==null?'等待采样':m.hz.toFixed(m.hz>1?1:3)+' Hz';
 if(!m.samples)return <p className="cp-message">屏幕还没有渲染过这张卡片。打开卡片即可开始采样。</p>;
 return <section className="cp-budget">
  <div className="cp-row"><strong>{m.preview?'桌面小卡':'卡片详情'} · {STATUS[m.status]??'未知'}</strong><span>{m.ageMs<1000?'刚刚渲染':Math.floor(m.ageMs/1000)+' 秒前'}</span></div>
  {version&&m.sourceHash!==version.sha256&&<p className="cp-message">屏幕上的脚本与本机不同，以下为屏幕 v{m.version} 的采样。</p>}
  <Meter title="场景节点" now={m.nodes} max={m.nodeBudget} label={m.nodes+' / '+m.nodeBudget} foot={'历史峰值 '+m.maxNodes+' 个'}/>
  <Meter title="脚本内存" now={m.heapBytes} max={m.heapBudget} label={bytes(m.heapBytes)+' / '+bytes(m.heapBudget)} foot={'单次 Lua 分配峰值 · 历史最高 '+bytes(m.peakHeapBytes)}/>
  <Meter title="Lua 场景生成" now={m.lastUs} max={m.frameBudgetUs||16667} label={ms(m.lastUs)} foot={'平均 '+ms(m.avgUs)+(m.luaP95Us!=null?' · P95 '+ms(m.luaP95Us):'')+' · 最慢 '+ms(m.peakUs)+(m.frameBudgetUs?'':' · 以 60 Hz 单帧为参考')}/>
  {m.frameSamples!=null&&(m.frameSamples>0&&m.frameLastUs!=null&&m.frameBudgetUs&&m.frameBudgetUs>0?<>
   <Meter title="所在整帧耗时" now={m.frameLastUs} max={m.frameBudgetUs} label={ms(m.frameLastUs)+' / '+ms(m.frameBudgetUs)} foot={'平均 '+ms(m.frameAvgUs)+' · P95 '+ms(m.frameP95Us)+' · 最慢 '+ms(m.framePeakUs)}/>
   <small>整屏共采样 {m.frameSamples} 帧{m.slowFrames!=null&&`，超时 ${m.slowFrames} 帧`}，包含同帧其他内容。</small>
  </>:<p className="cp-note">等待整帧采样</p>)}
  <div className="cp-row"><span>脚本刷新率</span><strong>{rate}</strong></div>
  <div className="cp-row"><span>设定间隔</span><span>{m.refreshMs/1000} 秒</span></div>
  {m.cacheHitRate!==undefined&&<div className="cp-row"><span>缓存命中率</span><strong>{m.cacheHitRate==null?'—':m.cacheHitRate.toFixed(1)+'%'}</strong></div>}
  <footer>脚本采样 {m.samples} 次　异常 {m.failures} 次<br/>缓存命中 {m.cacheHits} 次{m.cacheMisses!=null&&`　未命中 ${m.cacheMisses} 次`}</footer>
 </section>;
}
function fields(card:InstalledCard,defaults=false){return Object.fromEntries(card.manifest.settings.map(s=>[s.key,(!defaults?card.settings[s.key]:undefined)??s.default??(s.type==='boolean'?false:'')]))}
export function CardSettingsDialog({card,onClose}:{card:InstalledCard;onClose:()=>void}){
 const {app,update,busy,navigate,editCard,exportCard,notify}=useDesk();
 const [city,openCity]=useState(false);
 const [pending,setPending]=useState(false);
 const [tab,pick]=useState<Tab>('view');const [prefs,set]=useState<Record<string,unknown>>(()=>fields(card));
 const [v,version]=useState<Version>();const [metric,measure]=useState<FrameMetric>();
 const [error,warn]=useState('');const [load,reload]=useState(0);
 const [action,confirm]=useState<{key:string;title:string;release?:boolean;remove?:boolean}>();
 const {id,settings}=card.manifest;
 const dirty=JSON.stringify(prefs)!==JSON.stringify(fields(card));
 const group=settings.filter(s=>['dscDensity','dscStart','dscEvery','dscAccent','dscChart'].includes(s.key));
 const visible=settings.filter(s=>/^dscField\d+$/.test(s.key)&&s.type==='boolean');
 const order=settings.find(s=>s.key==='dscOrder'&&s.type==='string');
 const accents=settings.filter(s=>s.type==='select'&&visible.some(f=>s.key==='dscAccent'+fieldNumber(f)));
 const showPreview=tab==='view'&&settings.some(s=>s.key==='dscDensity'||(card.builtin&&s.key==='dscBackground'));
 const original=settings.filter(s=>!visible.includes(s)&&!group.includes(s)&&!accents.includes(s)&&s!==order&&!['dscBackground','dscShade'].includes(s.key));
 const change=(key:string,value:unknown)=>set(old=>({...old,[key]:value}));
 const row=(s:CardSetting)=>id==='pc-monitor'&&s.key==='dscStart'&&order&&prefs.dscOrder!==order.default?
  <div className="cp-row" key={s.key}><span>首要指标</span><span className="cp-note">按自定义顺序展示</span></div>:
  <PaneRow key={s.key} cardId={id} spec={s} saved={prefs[s.key]} change={value=>change(s.key,value)}/>;
 const [screenStatus,setScreenStatus]=useState('');
 useEffect(()=>{
  if(tab==='view'||!desktopRuntime)return;
  let live=true,timer=0;
  warn('');measure(undefined);version(undefined);
  const connected=app.device.connected&&!app.demoMode;
  setScreenStatus(connected?'读取中…':'未连接');
  // Local history must work even if the paired screen is unavailable or too old.
  void command<Version>('card_version_info',{id}).then(result=>{
    if(live)version(result);
  }).catch(e=>{if(live&&tab==='version')warn(errorText(e));});
  async function readScreen(){
   try{
    const result=await command<{cards:Record<string,FrameMetric>}>('card_device_metrics');
    if(!live)return;
    const sample=result.cards[id];
    if(!sample){
     setScreenStatus('未安装');
     if(tab==='budget')warn('屏幕上没有安装这张卡片。');
     return;
    }
    measure(sample);setScreenStatus('');
    if(tab==='budget')timer=window.setTimeout(readScreen,2500);
   }catch(e){
    if(!live)return;
    setScreenStatus('暂时无法读取');
    if(tab==='budget')warn(errorText(e));
   }
  }
  if(connected)void readScreen();
  else if(tab==='budget')warn('请先连接屏幕。');
  return ()=>{live=false;window.clearTimeout(timer);};
 },[id,tab,load,app.device.id,app.device.connected,app.demoMode]);
 const download=async (r:Row)=>{
  try{
   const path=await chooseExportPath(id+'-'+r.sha256.slice(0,10));if(!path)return;
   await command('export_card_version',{id,key:r.key,path});notify('历史卡包已导出。','success');
  }catch(e){notify(errorText(e),'error');}
 };
 const apply=async()=>{
  if(!action||!v)return;
  const done=await update(action.remove?'forget_card_version':'apply_card_version',{id,key:action.key,revision:v.revision,...(!action.remove?{release:Boolean(action.release)}:{})},action.remove?'已删除此历史副本。':'本机卡片已切换版本。');
  if(done){if(action.remove){confirm(undefined);reload(n=>n+1);}else onClose();}
 };
 const changes=action?.remove?'仅移除选中的历史副本，删除后无法找回。':'保留当前脚本和兼容设置，重置此卡片的页面状态。';
 const retry=()=>{warn('');reload(n=>n+1);};
 if(city)return <WeatherCity key={app.device.id} onClose={()=>openCity(false)}/>;
 return <Modal title={card.manifest.name} subtitle={undefined} onClose={onClose} className={'cp-dialog'+(showPreview?' cp-personalize':'')}>
  <nav aria-label="卡片设置" className="cp-tabs">{(Object.keys(tabs) as Tab[]).map(t=><button key={t} aria-pressed={t===tab} onClick={()=>{pick(t);warn('');confirm(undefined);}}>{tabs[t]}</button>)}</nav>
  <div className="cp-layout">
  {showPreview&&<CardDraftPreview card={card} prefs={prefs} change={change} pending={pending} setPending={setPending}/>}
  <div className="cp-body" key={tab}>
  {tab==='view'?<>
   {card.lastError&&<div className="notice error-notice"><CircleAlert size={16}/>{card.lastError}</div>}
   {group.length>0&&<section>{group.map(row)}</section>}
   {visible.length>0&&<FieldList fields={visible} order={order} accents={accents} prefs={prefs} change={change}/>}
   {original.length>0&&<section>{group.length>0&&<h3>更多设置</h3>}{original.map(row)}</section>}
   {!settings.length&&<div className="cp-message">此卡片没有独立显示设置。</div>}
   {id==='weather'&&card.builtin&&<button type="button" className="cp-link" disabled={app.demoMode||!app.device.connected||!card.enabled||!app.device.capabilities.includes('weather.v1')} onClick={()=>openCity(true)}>
    {!card.enabled?'启用天气后选择城市':!app.device.connected?'连接屏幕后选择城市':app.device.capabilities.includes('weather.v1')?'选择天气城市':'当前固件不支持选城'}
   </button>}
   {id==='notes'&&<button className="cp-link" onClick={()=>{onClose();navigate('notes');}}>编辑便签</button>}
   {['ai','finance'].includes(card.manifest.category)&&<button className="cp-link" onClick={()=>{onClose();navigate('data');}}>管理数据来源</button>}
  </>:!desktopRuntime?<p className="cp-message">{tab==='version'?'请在 DSC 客户端中管理卡片版本。':'连接实体屏后可在 DSC 客户端查看采样。'}</p>:error?<div className="cp-message" role="alert">{error}<button className="button button-small" onClick={retry}>重试</button></div>:
  tab==='budget'?(metric?<Budget m={metric} version={v}/>:<p className="cp-message">正在读取屏幕…</p>):!v?<p className="cp-message">正在检查版本…</p>:<>
   <div className="cp-row"><strong>本机 v{v.version}</strong><span>{v.pinned?'已回退':card.builtin?'随软件提供':'自定义'} · {bytes(v.bytes)}</span></div>
   <div className="cp-row"><strong>实体屏{metric?' v'+metric.version:''}</strong><span title={metric?.sourceHash}>{metric?(metric.sourceHash===v.sha256?'脚本一致':'脚本不同 · '+metric.sourceHash.slice(0,10)):screenStatus}</span></div>
   <div className="cp-hash"><span>脚本 SHA-256</span><code>{v.sha256}</code></div>
   {v.release?.different?<div className="cp-row"><span>随附版本 v{v.release.version}</span><button className="button button-small" disabled={dirty||busy} onClick={()=>confirm({key:v.release!.key,release:true,title:'应用随附版本 v'+v.release!.version})}>更新</button></div>:null}
   <section><h3>历史版本</h3>
   {!v.history.length&&<p className="cp-message">暂无历史版本。更新时自动保留原版。</p>}
   {v.history.map(r=><div className="cp-row cp-history" key={r.key}>
    <div><strong>v{r.version}{r.protected?' · 本地修改':''}</strong><small>{r.sha256.slice(0,12)} · {new Date(r.savedAt*1000).toLocaleDateString()}</small></div>
    <div className="cp-actions">
     <button title="导出历史卡包" aria-label={'导出 '+r.version} className="icon-button" onClick={()=>void download(r)}><ArrowDownToLine size={16}/></button>
     {r.restore&&<button className="button button-small" disabled={dirty||busy} onClick={()=>confirm({key:r.key,title:'回退到 v'+r.version})}><History size={15}/>回退</button>}
     <button title="删除历史副本" aria-label={'删除 '+r.version} className="icon-button" disabled={busy} onClick={()=>confirm({key:r.key,title:'删除历史版本 v'+r.version,remove:true})}><Trash2 size={15}/></button>
    </div>
   </div>)}
   </section>
   {card.builtin&&<p className="cp-note">本机版本用于预览。实体屏内置脚本随固件更新，设置可独立同步。</p>}
   {dirty&&<p className="cp-note">切换版本前请先保存显示设置。</p>}
   {v.history.some(r=>r.protected&&!r.restore)&&<p className="cp-note">本地修改已保留。可导出源码，使用新的标识安装为自定义卡片。</p>}
  </>}
  </div>
  </div>
  {action?<div className="cp-confirm" role="alert"><strong>{action.title}？</strong><p>{changes}</p><div className="cp-actions"><button className="button" onClick={()=>confirm(undefined)}>取消</button><button className="button primary" disabled={busy} onClick={()=>void apply()}>确认</button></div></div>:
   <footer className="cp-footer">
    {tab==='view'?<>
     {settings.length>0&&<button className="button cp-reset" disabled={busy||pending} onClick={()=>set(fields(card,true))}><RotateCcw size={15}/>恢复默认</button>}
     <button className="button" onClick={onClose}>{settings.length?'取消':'关闭'}</button>
     {settings.length>0&&<button className="button primary" disabled={busy||pending||!dirty} onClick={async()=>{if(await update('save_card_settings',{id,settings:prefs}))onClose();}}>保存设置</button>}
    </>:<>
     {tab==='version'&&<><button className="button cp-reset" onClick={()=>{onClose();editCard(card);}}>查看代码</button>{desktopRuntime&&<button className="button" onClick={()=>void exportCard(id)}>导出当前版本</button>}</>}
     {desktopRuntime&&<button className="button" onClick={retry}><RefreshCw size={15}/>刷新</button>}
     <button className="button" onClick={onClose}>关闭</button>
    </>}
   </footer>}
 </Modal>;
}
