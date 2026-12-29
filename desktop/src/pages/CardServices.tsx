import { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowDown, ArrowUp, Clock, Music, Github, Star, GitFork, CircleDot, House, KeyRound, Layers, LoaderCircle, Plus, RefreshCw, Search, Server } from 'lucide-react';
import { command, desktopRuntime } from '../bridge';
import { useDesk, useDirtyGuard } from '../context';
import { Toggle } from '../ui';
import { HostEditor, FamilyEditor, cleanHosts, homeOptions, homeLabels, type Entity, type Host, type House as HouseConfig, type SshInfo } from './ServiceEditors';
import ServicePreview from './ServicePreview';
import { Printer3D } from '../Printer3D';
import { Sparkline } from '../Sparkline';
import './cardServices.css';

const services = [
  { id:'github', label:'GitHub 动态', icon:Github },
  { id:'servers', label:'服务器与 NAS', icon:Server },
  { id:'smart-home', label:'智能家居', icon:House },
  { id:'smart-slot', label:'动态卡片', icon:Layers },
] as const;
type Service = typeof services[number]['id'];
const sources = {printers:'3D 打印', servers:'主机告警', timer:'定时器', music:'正在播放', github:'GitHub 动态'};
const sourceIcons={printers:Printer3D,servers:Server,timer:Clock,music:Music,github:Github};
type Source = keyof typeof sources;
type Config = { revision:number; github:{login?:string;repo?:string}; servers:{hosts:Host[]};
  'smart-home':HouseConfig; 'smart-slot':{sources:Source[];hold:number;pin:Source|'clock'|''} };
type Feed = { loading?:boolean; error?:string; age?:number;stale?:boolean };
type Snapshot={ config:Config; network:boolean; features?:{hosts:number;entities:number;rooms:boolean;ssh:boolean;desktopSsh?:boolean;desktopCalendar?:boolean}; ssh?:SshInfo; data:{
  github:Feed&{eventsError?:string;calendarError?:string;profileError?:string;calendar?:{active:number;total?:number;longest:number;levels?:number[];first?:string;weekday?:number};items?:{label:string;repo:string;time:number;subject?:string}[]; repository?:{name:string;stars:number;forks:number;issues:number};repoError?:string};
  servers:{items:(Feed&{name:string;offline?:boolean;cpu?:number;disk?:number;memory?:number;history?:number[];memoryHistory?:number[];freeGiB?:number;cores?:number;ramGiB?:number;diskGiB?:number;via?:string})[]};
  'smart-home':Feed&{items?:Entity[]}; 'smart-slot':{items:{key:string;title:string;value:string;line:string}[];selected:number;waiting?:boolean};
}};
const blank:Config={revision:0,github:{},servers:{hosts:[]},'smart-home':{entities:[]},'smart-slot':{sources:Object.keys(sources) as Source[],hold:15,pin:''}};
function origin(value:string,port:number){
  const input=value.trim().replace(/\/+$/,'');
  if(!input)return '';
  const base=input.includes('://')?input:'http://'+input;
  return /:\d+$/.test(base)?base:`${base}:${port}`;
}
function local(base:string){
  const match=/^https?:\/\/(\d+\.\d+\.\d+\.\d+):(\d+)$/.exec(base);
  if(!match||+match[2]<1||+match[2]>65535||String(+match[2])!==match[2])return false;
  const n=match[1].split('.').map(Number);
  return n.every(v=>v<=255)&&n.join('.')===match[1]&&(n[0]===10||n[0]===192&&n[1]===168||n[0]===172&&n[1]>=16&&n[1]<=31);
}
function message(e:unknown){return e instanceof Error?e.message:String(e);}
const percent=(v?:number)=>v==null?'—':`${Math.round(v)}%`;
const freshness=(v?:Feed)=>v?.error||(v?.stale?'已过期':v?.loading?'正在更新':v?.age==null?'等待采集':v.age<60?'刚刚更新':`${Math.floor(v.age/60)} 分钟前`);
function Contributions({data}:{data:NonNullable<Snapshot['data']['github']['calendar']>}){
  const cells=data.levels??[];
  const offset=Math.max(0,Math.min(6,data.weekday??0));
  const weeks=Math.ceil((cells.length+offset)/7);
  return <div className="cs-contributions">
    <div className="cs-statline">{data.total!=null&&<span><strong>{data.total.toLocaleString()}</strong> 次贡献</span>}<span><strong>{data.active}</strong> 天活跃</span><span>最长连续 <strong>{data.longest}</strong> 天</span></div>
    {weeks>0&&<svg viewBox={'0 0 '+(weeks*8)+' 56'} role="img" aria-label={'近一年 GitHub 活动，'+data.active+' 天有贡献'}>
      {cells.map((value,i)=>{
        const n=i+offset, date=data.first&&Date.parse(data.first+'T00:00:00Z')+i*86400000;
        const day=typeof date==='number'&&isFinite(date)?new Date(date).toISOString().slice(0,10):'';
        const level=value<0?-1:Math.min(4,Math.round(value*4));
        return <rect key={n} x={Math.floor(n/7)*8} y={n%7*8} width="6.5" height="6.5" rx="1.5" data-level={level}><title>{day+' · '+(level<0?'暂无记录':level===0?'无贡献':'活跃等级 '+level)}</title></rect>;
      })}
    </svg>}
  </div>;
}
function HostTrend({label,samples=[]}:{label:string;samples?:number[]}){
  // Both histories are ordered by sample, with no wall-clock timestamps.
  const runs:{x:number;y:number}[][]=[];
  let count=0,peak=0;
  samples.forEach((value,i)=>{
    if(!Number.isFinite(value))return;
    if(!i||!Number.isFinite(samples[i-1]))runs.push([]);
    runs[runs.length-1].push({x:3+174*i/Math.max(1,samples.length-1),y:46-42*Math.max(0,Math.min(100,value))/100});
    count++;peak=Math.max(peak,value);
  });
  return <figure>
    <figcaption>{label} 趋势{count>1&&<span>峰值 {percent(peak)}</span>}</figcaption>
    {count<2?<small>{count?'等待下次采样':'暂无采样'}</small>:
      <svg viewBox="0 0 180 50" preserveAspectRatio="none" role="img" aria-label={`${label} 使用率趋势，最近 ${count} 次采样，峰值 ${percent(peak)}`}>
        {[4,25,46].map(y=><line key={y} x1="3" x2="177" y1={y} y2={y} stroke="var(--border)"/>)}
        {runs.map((run,i)=>run.length===1?<circle key={i} cx={run[0].x} cy={run[0].y} r="2" fill="currentColor"/>:
          <Sparkline key={i} id={`${label}-${i}`} points={run} baseline={46} color="currentColor" stroke={1.8} opacity={1} shade/>)}
      </svg>}
  </figure>;
}
function HostReadings({items}:{items:Snapshot['data']['servers']['items']}){
  const connected=items.filter(h=>!h.offline&&!h.stale&&!h.error&&h.age!=null).length;
  return <><h3>主机状态<span>{connected} / {items.length} 在线</span></h3>
    {items.map((h,i)=>{
      const band=(v?:number)=>v==null?'empty':v>=90?'critical':v>=80?'warn':'normal';
      const diskBand=band(h.disk);
      return <article className="cs-machine" key={`${i}:${h.name}`} data-late={h.offline||h.stale||!!h.error}>
        <div><b title={h.name}>{h.name}</b><span>{!!h.cores&&h.cores+' 核'}{h.ramGiB!=null&&' · '+h.ramGiB.toFixed(1)+' GiB'}</span><small>{h.offline?'离线':freshness(h)}</small></div>
        <dl>{([['CPU',h.cpu],['内存',h.memory],['磁盘',h.disk]] as const).map(([label,v])=>
          <div key={label} data-band={band(v)}><dt>{label}</dt><dd>{percent(v)}<span className="cs-util" aria-hidden="true"><i style={{width:(v==null?0:Math.max(0,Math.min(100,v)))+'%'}}/></span></dd></div>)}</dl>
        <section className="cs-history" aria-label={`${h.name} 使用率历史`}>
          <HostTrend label="CPU" samples={h.history}/>
          <HostTrend label="内存" samples={h.memoryHistory}/>
        </section>
        {h.freeGiB!=null&&<p data-band={diskBand}>{diskBand==='critical'?'磁盘空间紧张 · ':''}可用 {h.freeGiB.toFixed(1)} GiB{h.diskGiB!=null?' / '+h.diskGiB.toFixed(1)+' GiB':''}</p>}
      </article>;
    })}</>;
}

function firstService(){
  const stored=sessionStorage.getItem('dsc.service.section');return services.find(v=>v.id===stored)?.id??'github';
}
export default function CardServices(){
  const {app}=useDesk();
  return <Services key={`${app.device.id}/${app.device.address}/${app.device.connected}/${app.demoMode}`}/>;
}
function Services(){
  const {app,navigate,connect,update,busy,guardNavigation}=useDesk();
  const {device}=app;
  const connected=device.connected&&!app.demoMode;
  const supported=connected&&device.capabilities.includes('links.v1');
  const [page,setPage]=useState<Service>(firstService);
  const [loaded,setLoaded]=useState<Snapshot>();
  const [draft,setDraft]=useState<Config>(blank);
  const [dirty,setDirty]=useState(false);
  const [task,setTask]=useState('');
  const [saved,setSaved]=useState<Service>();
  const [failure,setFailure]=useState('');
  const [networkError,setNetworkError]=useState('');
  const [token,setToken]=useState('');
  const [available,setAvailable]=useState<Entity[]>([]);
  const [search,setSearch]=useState('');
  const [manual,setManual]=useState('');
  const [hint,setHint]=useState('');
  const [identity,setIdentity]=useState<{login:string;via:string}>();
  const current=useRef({dirty:false,revision:-1,epoch:0,auto:false,polling:false});
  const taskRef=useRef(task);taskRef.current=task;
  const isBusy=busy||!!task;
  const card=app.cards.find(c=>c.manifest.id===page&&c.builtin);
  const git=draft.github;const hosts=draft.servers.hosts;const home=draft['smart-home'];const slot=draft['smart-slot'];
  const data=loaded?.data;
  const rooms=!!loaded?.features?.rooms;
  const hostLimit=Math.min(16,loaded?.features?.hosts||4);
  const entityLimit=Math.min(48,loaded?.features?.entities||18);
  const switchDraft=useCallback((cfg:Config)=>{
    current.current.revision=cfg.revision;setDraft(cfg);current.current.dirty=false;setDirty(false);
    setToken('');setAvailable([]);setSearch('');setManual('');setFailure('');
  },[]);
  useDirtyGuard(dirty,page);
  function change(next:Config[Service]){
    setSaved(undefined);setDraft(prev=>({...prev,[page]:next}));current.current.dirty=true;setDirty(true);setFailure('');
  }
  const read=useCallback(async(force=false)=>{
    const state=current.current;if(!supported||(!force&&state.polling))return;
    const epoch=force?++state.epoch:state.epoch;state.polling=true;
    try{
      const next=await command<Snapshot>('card_services',{deviceId:device.id,action:null});
      if(epoch!==state.epoch)return;
      setLoaded(next);setNetworkError('');
      if(force||(!state.dirty&&state.revision!==next.config.revision))switchDraft(next.config);
    }catch(e){if(epoch===state.epoch)setNetworkError(message(e));}
    finally{if(epoch===state.epoch)state.polling=false;}
  },[supported,device.id,switchDraft]);
  useEffect(()=>{
    const state=current.current;void read();
    const timer=window.setInterval(()=>{if(!document.hidden&&!taskRef.current)void read();},6000);
    return()=>{window.clearInterval(timer);state.epoch++;state.polling=false;};
  },[read]);
  const detection=useRef(0);
  const identify=useCallback(async(method:'auto'|'ssh',silent=false)=>{
    const attempt=++detection.current;
    if(!silent)setTask(method);setHint('');
    try{
      const person=await command<{login:string;via:string}>('github_identity',{method});
      if(attempt===detection.current)setIdentity(person);
    }catch(e){if(!silent)setHint(message(e));}
    finally{if(!silent)setTask('');}
  },[]);
  useEffect(()=>{
    if(desktopRuntime&&page==='github'&&!current.current.auto&&(!supported||loaded&&!loaded.config.github.login)){
      current.current.auto=true;void identify('auto',true);
    }
  },[page,loaded,supported,identify]);
  function changePage(next:Service){
    if(next===page||task)return;
    const go=()=>{setSaved(undefined);switchDraft(loaded?.config??blank);sessionStorage.setItem('dsc.service.section',next);setPage(next);};
    if(dirty)guardNavigation(go);else go();
  }
  const conflict=dirty&&loaded&&draft.revision!==loaded.config.revision;
  function value(){
    if(page==='github'){
      const login=git.login?.trim().replace(/^@/,'')||'',repo=git.repo?.trim().replace(/^https:\/\/github\.com\//i,'').replace(/\/$/,'').replace(/\.git$/,'')||'';
      if(!login&&!repo)return {};
      if(!/^[a-z0-9](?:[a-z0-9-]{0,37}[a-z0-9])?$/i.test(login)||login.includes('--'))throw Error('请输入 GitHub 用户名，不是邮箱或个人主页链接');
      if(repo&&!/^[\w-]{1,39}\/[\w.-]{1,100}$/i.test(repo))throw Error('仓库格式为 所有者/仓库名');
      return {login,...(repo?{repo}:{})};
    }
    if(page==='servers'){
      if(!loaded?.features?.ssh&&hosts.some(h=>h.base.startsWith('ssh://')))throw Error('当前屏幕不支持 SSH，请更新固件或选择 Node Exporter');
      if(!loaded?.features?.desktopSsh&&hosts.some(h=>h.base.startsWith('desktop-ssh://')))throw Error('请先更新屏幕固件以启用本机 SSH');
      return cleanHosts(hosts,origin,local);
    }
    if(page==='smart-home'){
      const base=origin(home.base||'',8123);
      if(!base&&!home.entities.length&&!token)return {entities:[]};
      if(!local(base))throw Error('请使用局域网 IPv4 地址，如 192.168.1.20:8123');
      if(!token.trim()&&!(loaded?.config['smart-home'].hasToken&&base===loaded.config['smart-home'].base))throw Error('首次连接或更换地址时需要填写长期访问令牌');
      if(!home.entities.length)throw Error('请至少选择一个家庭设备');
      return {base,entities:home.entities,...(rooms?homeOptions(home):{}),...(token.trim()?{token:token.trim()}:{})};
    }
    return slot;
  }
  async function send(type:'save'|'refresh'){
    if(!supported||task||!loaded)return;
    const state=current.current;state.epoch++;state.polling=false;setTask(type);setFailure('');
    try{
      const action=type==='save'?{type,source:page,revision:draft.revision,config:value()}:{type,source:page};
      const next=await command<Snapshot>('card_services',{deviceId:device.id,action});
      setLoaded(next);setNetworkError('');
      if(type==='save'){
        switchDraft(next.config);setSaved(page);
      }
    }catch(e){setFailure(message(e));}
    finally{setTask('');}
  }
  async function discover(){
    setTask('discover');setFailure('');
    try{
      const list=!token.trim()&&home.hasToken?await command<Entity[]>('saved_home_entities',{deviceId:device.id,revision:draft.revision}):await command<Entity[]>('home_entities',{base:origin(home.base||'',8123),token:token.trim()});
      const compatible=list.filter(item=>canAdd(item.id));
      setAvailable(compatible);setSearch('');if(!compatible.length)setFailure('服务已连接，未找到当前固件支持的设备');
    }catch(e){setFailure(message(e));}finally{setTask('');}
  }
  function canAdd(id:string){
    const domain=id.split('.')[0];
    return !(!/^[a-z_]+\.[a-z0-9_]+$/.test(id)||id.length>92||!Object.hasOwn(homeLabels,domain)||!rooms&&!['light','switch','fan','sensor','binary_sensor'].includes(domain));
  }
  function choose(id:string){
    const removing=home.entities.includes(id);
    if(!removing&&home.entities.length>=entityLimit){setFailure(`每张卡最多 ${entityLimit} 个设备`);return;}
    if(!removing&&!canAdd(id)){setFailure('请输入当前固件支持的实体 ID，如 light.living_room');return;}
    change({...home,entities:removing?home.entities.filter(v=>v!==id):[...home.entities,id]});setManual('');
  }
  function selectSources(next:Source[]){change({...slot,sources:next,pin:slot.pin==='clock'||slot.pin&&next.includes(slot.pin)?slot.pin:''});}
  function move(key:Source,delta:number){
    const next=[...slot.sources];const i=next.indexOf(key);next.splice(i,1);next.splice(i+delta,0,key);selectSources(next);
  }
  const found=available.filter(e=>!home.entities.includes(e.id)&&(e.name+e.id).toLowerCase().includes(search.toLowerCase()));
  const active=data?.['smart-slot'];const selected=active?.items[active.selected-1];
  const github=data?.github;
  const title=services.find(v=>v.id===page)!.label;
  const readOnly=!!networkError||!supported||!loaded;
  return <div className="card-services">
    <aside aria-label="服务类型">
      {services.map(({id,label,icon:Icon})=><button type="button" key={id} aria-current={page===id?'page':undefined} onClick={()=>changePage(id)} disabled={!!task}><Icon size={18}/>{label}</button>)}
    </aside>
    <div className="cs-columns">
    <section className="cs-form">
      <header><h2>{page==='github'&&loaded?.config.github.login?'@'+loaded.config.github.login:page==='servers'?'主机连接':title}</h2>
        {card&&<label className="cs-inline">桌面显示<Toggle checked={card.enabled} label={`在桌面显示${title}`} disabled={isBusy||readOnly} onChange={enabled=>void update('set_card_enabled',{id:page,enabled},'桌面显示已修改，请同步到设备')}/></label>}
      </header>
      {!connected?<div className="cs-banner">连接桌面屏后即可保存服务配置。<button className="button" onClick={connect}>连接设备</button></div>:
       !supported?<div className="cs-banner">当前固件不支持卡片服务。<button className="button" onClick={()=>navigate('firmware')}>查看固件</button></div>:
       networkError?<div className="cs-banner" role="alert">{networkError}<button className="button" onClick={()=>void read()}>重试</button></div>:
       !loaded?<p role="status">正在读取屏幕配置…</p>:!loaded.network?<p role="alert">此固件未开启后台采集</p>:null}
      <fieldset disabled={!!task||supported&&!loaded}>
        {page==='github'&&<>
          <div className="cs-inline cs-detect">
            <button className="button" disabled={!desktopRuntime} onClick={()=>void identify('auto')}><Github size={16}/>识别本机账号</button>
            <button className="button" disabled={!desktopRuntime} onClick={()=>void identify('ssh')}><KeyRound size={16}/>通过 SSH 识别</button>
          </div>
          {identity&&<div className="cs-inline cs-candidate"><b>@{identity.login}</b><span>{identity.via}</span><button className="button" disabled={git.login===identity.login} onClick={()=>change({...git,login:identity.login})}>{git.login===identity.login?'已选择':'使用此账号'}</button></div>}
          {hint&&<p role="status">{hint}</p>}
          <label>GitHub 用户名<input autoComplete="off" value={git.login??''} placeholder="octocat" maxLength={40} onChange={e=>change({...git,login:e.target.value})}/></label>
          <label>关注仓库（可选）<input value={git.repo??''} placeholder="所有者/仓库名" maxLength={170} onChange={e=>change({...git,repo:e.target.value})}/></label>
          <p>仅读取公开资料。识别账号时，SSH 密钥保留在电脑上。</p>
        </>}
        {page==='servers'&&<>
          <HostEditor hosts={hosts} limit={hostLimit} ssh={!!loaded?.features?.ssh} sshInfo={loaded?.ssh} desktopSsh={!!loaded?.features?.desktopSsh&&desktopRuntime} change={hosts=>change({hosts})}/>
        </>}
        {page==='smart-home'&&<>
          <p>通过局域网连接 Home Assistant。米家设备请先接入 Xiaomi Home。</p>
          <label>Home Assistant 地址<input value={home.base??''} placeholder="192.168.1.20:8123" onChange={e=>{change({base:e.target.value,entities:[]});setToken('');setAvailable([]);}}/></label>
          <label>长期访问令牌<div className="cs-inline"><input autoComplete="new-password" type="password" value={token} maxLength={1024} onChange={e=>{setToken(e.target.value);setAvailable([]);change(home);}} placeholder={home.hasToken?'已保存在屏幕，留空沿用':'从 Home Assistant 个人资料 → 安全中创建'}/>
            <button className="button" disabled={(!token&&!home.hasToken)||!home.base||!desktopRuntime} onClick={()=>void discover()}><Search size={16}/>{task==='discover'?'查找中…':'查找设备'}</button></div></label>
          <FamilyEditor home={home} available={[...available,...(data?.['smart-home'].items||[])]} rooms={rooms} limit={entityLimit} change={change} remove={choose}/>
          {available.length>0&&<><input type="search" aria-label="查找家庭设备" placeholder="搜索名称或实体 ID" value={search} onChange={e=>setSearch(e.target.value)}/>
            <div className="cs-entities">{found.slice(0,100).map(item=><button key={item.id} type="button" title={item.id} aria-pressed="false" onClick={()=>choose(item.id)}><Plus size={16}/><span>{item.name}</span><small>{homeLabels[item.id.split('.')[0]]}</small></button>)}</div>
            {found.length>100&&<p>还有 {found.length-100} 项，可按名称筛选。</p>}{!found.length&&<p>没有更多符合条件的设备</p>}</>}
          <div className="cs-inline"><input value={manual} aria-label="实体 ID" placeholder="或手动输入实体 ID，如 light.living_room" onChange={e=>setManual(e.target.value)}/>
            <button className="button" disabled={!manual.trim()||home.entities.includes(manual.trim())} onClick={()=>choose(manual.trim())}>添加</button></div>
        </>}
        {page==='smart-slot'&&<>
          <p>顺序越靠前，优先级越高。异常优先，空闲时显示时钟。</p>
          <div className="cs-list">{[...slot.sources,...(Object.keys(sources) as Source[]).filter(k=>!slot.sources.includes(k))].map((id,i)=>{
            const on=slot.sources.includes(id);const Icon=sourceIcons[id];
            return <div key={id} data-active={on}><span>{on?i+1:'—'}</span><Icon size={18}/><b>{sources[id]}</b>
              <button className="icon-button" disabled={!on||!i} aria-label={'上移'+sources[id]} onClick={()=>move(id,-1)}><ArrowUp size={16}/></button>
              <button className="icon-button" disabled={!on||i===slot.sources.length-1} aria-label={'下移'+sources[id]} onClick={()=>move(id,1)}><ArrowDown size={16}/></button>
              <Toggle label={`显示${sources[id]}`} checked={on} onChange={v=>selectSources(v?[...slot.sources,id]:slot.sources.filter(k=>k!==id))}/>
            </div>;
          })}</div>
          <div className="cs-pair">
            <label>显示内容<select value={slot.pin} onChange={e=>change({...slot,pin:e.target.value as Config['smart-slot']['pin']})}><option value="">自动切换</option>{slot.sources.map(s=><option key={s} value={s}>{sources[s]}</option>)}<option value="clock">时钟</option></select></label>
            <label>最短停留<select disabled={!!slot.pin} value={slot.hold} onChange={e=>change({...slot,hold:Number(e.target.value)})}>{[5,15,30,60,120,300].map(n=><option key={n} value={n}>{n<60?n+' 秒':n/60+' 分钟'}</option>)}</select></label>
          </div>
        </>}
      </fieldset>
      {failure&&<p className="danger-text" role="alert">{failure}</p>}
      {conflict&&<p role="alert">另一端修改了配置，请重新读取后再编辑。</p>}
      <footer>
        {page!=='smart-slot'&&<button className="button" disabled={!!task||readOnly||dirty} onClick={()=>void send('refresh')}><RefreshCw size={15}/>刷新状态</button>}
        <span role="status">{saved===page?(card?.enabled?'已保存到屏幕':'已保存 · 打开桌面显示后同步'):''}</span>
        {(page==='github'&&!!git.login||page==='smart-home'&&!!home.base)&&<button className="button" disabled={!!task} onClick={()=>{change(page==='github'?{}:{entities:[]});setToken('');setAvailable([]);}}>解除关联</button>}
        {dirty&&<button className="button" disabled={!!task} onClick={()=>conflict?void read(true):switchDraft(loaded?.config??blank)}>{conflict?'重新读取':'撤销'}</button>}
        <button className="button primary" disabled={readOnly||!dirty||!!task||!!conflict} onClick={()=>void send('save')}>{task==='save'&&<LoaderCircle size={16}/>}保存到屏幕</button>
      </footer>
      {page==='github'&&loaded?.config.github.login&&github?.calendar&&<section className="cs-live cs-calendar" aria-label="近一年贡献">
        <h3>近一年贡献<span>@{loaded.config.github.login}</span></h3>
        <Contributions data={github.calendar}/>
      </section>}
    </section>
    <div className="cs-results">
      {loaded&&card&&<ServicePreview key={page} id={page} title={title} revision={JSON.stringify([loaded.config.revision,loaded.data[page]])} dirty={dirty}/>}
      {loaded&&page!=='servers'?<section className="cs-live" aria-label="屏幕采集结果">
        {page==='github'&&loaded.config.github.login&&<>
          <h3>公开活动 <span>{freshness(github)}</span></h3>
          {github?.calendarError&&<p>年度贡献：{github.calendarError}</p>}
          {github?.profileError&&<p>公开资料：{github.profileError}</p>}
          {github?.eventsError&&<p>最近动态：{github.eventsError}</p>}
          {github?.repository&&<div className="cs-repo"><b title={github.repository.name}>{github.repository.name}</b>
            <span title="星标" aria-label={github.repository.stars+' 个星标'}><Star size={15}/>{github.repository.stars}</span>
            <span title="复刻" aria-label={github.repository.forks+' 个复刻'}><GitFork size={15}/>{github.repository.forks}</span>
            <span title="待处理（含 PR）" aria-label={github.repository.issues+' 项待处理（含 PR）'}><CircleDot size={15}/>{github.repository.issues}</span>
          </div>}
          {github?.repoError&&<p>仓库：{github.repoError}</p>}
          {github?.items?.slice(0,4).map((v,i)=><div key={i} className="cs-event"><span>{v.label}</span><b title={v.repo}>{v.repo}{v.subject&&<small>{v.subject}</small>}</b><time title={new Date(v.time*1000).toLocaleString()}>{new Date(v.time*1000).toLocaleString('zh-CN',{month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit'})}</time></div>)}
          {github?.age!=null&&!github.eventsError&&!github.items?.length&&<p>暂无公开活动</p>}
        </>}
        {page==='smart-home'&&loaded.config['smart-home'].base&&<><h3>家庭设备<span>{freshness(data?.['smart-home'])}</span></h3>
          {data?.['smart-home'].items?.map(item=><div key={item.id}><b>{item.name}</b><span>{item.available?item.display:'不可用'}</span></div>)}
        </>}
        {page==='smart-slot'&&selected&&<><h3>活动队列<span>{active?.waiting?'等待固定项':loaded.config['smart-slot'].pin?'固定显示':'自动切换'}</span></h3>{active?.items.map(item=><div className="cs-queue" key={item.key}><span className={item===selected?'cs-now':''}>{item.title}</span><b>{item.value}</b><span>{item.line}</span></div>)}</>}
      </section>:null}
    </div>
    {page==='servers'&&loaded&&!!loaded.config.servers.hosts.length&&<section className="cs-live cs-server-fleet" aria-label="主机状态"><HostReadings items={loaded.data.servers.items}/></section>}
    </div>
  </div>;
}
