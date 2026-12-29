import { useId, useLayoutEffect, useRef, useState } from 'react';
import { ArrowUp, ArrowDown, ChevronDown, Copy, Check, KeyRound, Plus, Server, Star, Trash2, House, Lightbulb, Plug, Fan, Thermometer, Droplet, DoorOpen, Monitor, Activity, Power, Wind, Gauge, Sun, Moon, Music, Eye, Bell, Cloud, Wifi, Cpu } from 'lucide-react';

export type Host = { name:string; base:string; mount:string; user?:string; fingerprint?:string; localTarget?:string };
export type Entity = { id:string; name:string; available?:boolean; display?:string; room?:string; control?:boolean };
export type DeviceChoice = { alias?:string; room?:string; icon?:string; favorite?:boolean; readOnly?:boolean };
export type House = { base?:string; hasToken?:boolean; entities:string[]; options?:Record<string,DeviceChoice> };
export type SshInfo = { publicKey?:string; peers?:{base:string; fingerprint:string}[] };
export const homeLabels:Record<string,string> = {
  light:'灯光',switch:'开关',fan:'风扇',sensor:'传感器',binary_sensor:'状态',climate:'空调',cover:'窗帘',media_player:'播放器',vacuum:'扫地机',
  air_quality:'空气质量',weather:'天气',device_tracker:'设备位置',number:'数值',input_boolean:'辅助开关',humidifier:'加湿器',
};
const controllable=['light','fan','switch','input_boolean','humidifier'];
const symbols={lightbulb:Lightbulb,plug:Plug,fan:Fan,thermometer:Thermometer,droplet:Droplet,'door-open':DoorOpen,monitor:Monitor,house:House,activity:Activity,power:Power,wind:Wind,gauge:Gauge,sun:Sun,moon:Moon,music:Music,eye:Eye,bell:Bell,cloud:Cloud,wifi:Wifi,cpu:Cpu};
const iconNames=['灯光','插座','风扇','温度','水滴','门窗','显示器','住宅','活动','电源','气流','仪表','太阳','月亮','音乐','可见','通知','云','网络','处理器'];
const autoIcon:Record<string,string>={light:'lightbulb',switch:'plug',fan:'fan',binary_sensor:'door-open',climate:'wind',cover:'sun',media_player:'music',weather:'cloud',device_tracker:'wifi',humidifier:'droplet',vacuum:'gauge'};
const bytes=(s:string)=>new TextEncoder().encode(s).byteLength;
const localPrefix='desktop-ssh://';
function newLocalId(){
  const bytes=crypto.getRandomValues(new Uint8Array(16));
  return localPrefix+Array.from(bytes,b=>b.toString(16).padStart(2,'0')).join('');
}
function cleanLocalHost(h:Host,i:number){
  const name=h.name.trim(),mount=h.mount.trim()||'/',localTarget=h.localTarget?.trim();
  if(!name||bytes(name)>48||!/^desktop-ssh:\/\/[0-9a-f]{32}$/.test(h.base))throw Error('请填写第 '+(i+1)+' 台主机的名称');
  if(mount!=='/'&&(!/^\/[\w.\/-]+$/.test(mount)||mount.endsWith('/')||mount.includes('//')||mount.split('/').some(p=>p==='.'||p==='..')||bytes(mount)>90))throw Error(name+' 的挂载点无效');
  if(h.localTarget!==undefined&&(!localTarget||!/^(?:[a-zA-Z0-9_][\w.-]{0,63}@)?[a-zA-Z0-9_][\w.-]{0,252}(?::\d{1,5})?$/.test(localTarget)))throw Error('请填写 SSH 别名或 用户名@主机:端口');
  return {name,mount,base:h.base,...(localTarget?{localTarget}:{})};
}
export function sshOrigin(raw:string){
  const input=raw.trim().replace(/^ssh:\/\//i,'').replace(/\/+$/,'');
  return 'ssh://'+input+(input.includes(':')?'':':22');
}
export function cleanHosts(hosts:Host[],origin:(s:string,n:number)=>string,local:(s:string)=>boolean){
  const result=hosts.map((h,i)=>{
    if(h.base.startsWith(localPrefix))return cleanLocalHost(h,i);
    const ssh=h.base.startsWith('ssh://');
    const base=ssh?sshOrigin(h.base):origin(h.base,9100),mount=h.mount.trim()||'/',name=h.name.trim();
    if(!name||bytes(name)>48||!local(base.replace(/^ssh:/,'http:'))||!mount.startsWith('/')||bytes(mount)>90||/["\\\x00-\x1F]/.test(mount))throw Error(`请检查第 ${i+1} 台主机的名称、局域网地址和挂载点`);
    if(!ssh)return {base,mount,name};
    const user=h.user?.trim(),fingerprint=h.fingerprint?.trim();
    if(!user||!/^[A-Za-z0-9_][A-Za-z0-9_.-]{0,31}$/.test(user))throw Error(`请检查 ${name} 的 SSH 用户名`);
    if(mount!=='/'&&(!/^\/[\w.\/-]+$/.test(mount)||mount.endsWith('/')||mount.includes('//')||mount.split('/').some(p=>p==='.'||p==='..')))throw Error(`${name} 的 SSH 挂载点应为实际的 Linux 分区路径`);
    if(fingerprint&&!/^SHA256:[A-Za-z0-9+/]{43}$/.test(fingerprint))throw Error(`请检查 ${name} 的 SHA256 主机指纹`);
    return {base,mount,name,user,...(fingerprint?{fingerprint}:{})};
  });
  if(new Set(result.map(v=>v.name)).size<result.length||new Set(result.map(v=>v.base+v.mount)).size<result.length)throw Error('请使用不同的主机名称，地址和挂载点不能重复');
  return {hosts:result};
}
export function homeOptions(home:House){
  const picked:Record<string,DeviceChoice>={};
  for(const id of home.entities){
    const pref=home.options?.[id];if(!pref)continue;
    const alias=pref.alias?.trim(),room=pref.room?.trim();
    if(bytes(alias??'')>64||bytes(room??'')>48)throw Error(`请缩短 ${id} 的设备名或房间名`);
    const value={...(alias?{alias}:{}),...(room?{room}:{}),...(pref.icon?{icon:pref.icon}:{}),...(pref.favorite?{favorite:true}:{}),...(pref.readOnly?{readOnly:true}:{})};
    if(Object.keys(value).length)picked[id]=value;
  }
  return Object.keys(picked).length?{options:picked}:{};
}
function moved<T>(list:T[],from:number,to:number){
  const out=list.slice();const [item]=out.splice(from,1);out.splice(to,0,item);return out;
}
function Arrows({i,n,name,swap}:{i:number;n:number;name:string;swap:(target:number)=>void}){
  return <div className="cs-order">{[-1,1].map(step=>{
    const Icon=step===-1?ArrowUp:ArrowDown;
    return <button key={step} type="button" className="icon-button" aria-label={`${step<0?'上移':'下移'}${name}`} disabled={i+step<0||i+step>=n} onClick={()=>swap(i+step)}><Icon size={15}/></button>;
  })}</div>;
}
function PublicKey({value}:{value?:string}){
  const [status,setStatus]=useState('');
  return <div className="cs-pubkey">
    <div className="cs-selection-title"><KeyRound size={16}/><h3>屏幕公钥</h3>{value&&<button type="button" className="button" onClick={async()=>{
      try{await navigator.clipboard.writeText(value);setStatus('已复制');}catch{setStatus('请手动复制');}
    }}>{status==='已复制'?<Check size={15}/>:<Copy size={15}/>}{status||'复制公钥'}</button>}</div>
    {value?<><code>{value}</code><p>把公钥添加到服务器监控用户的 authorized_keys，再核对主机指纹。</p></>:<p>首次保存后，屏幕会生成专用公钥并读取主机指纹。无需提供 SSH 密码或私钥。</p>}
  </div>;
}
// Keep a newly opened row visible in the list without scrolling the whole settings page.
function useExpandedRow(open:string|number|null){
  const ref=useRef<HTMLDivElement>(null);
  useLayoutEffect(()=>{
    const list=ref.current;
    if(!list||open==null||open==='')return;
    const row=list.querySelector<HTMLElement>('[data-expanded="true"]');
    if(!row)return;
    const bounds=list.getBoundingClientRect(),box=row.getBoundingClientRect();
    if(box.top<bounds.top||box.height>=bounds.height)list.scrollTop+=box.top-bounds.top;
    else if(box.bottom>bounds.bottom)list.scrollTop+=box.bottom-bounds.bottom;
  },[open]);
  return ref;
}
export function HostEditor({hosts,limit,ssh,sshInfo,desktopSsh,change}:{hosts:Host[];limit:number;ssh:boolean;desktopSsh:boolean;sshInfo?:SshInfo;change:(v:Host[])=>void}){
  const [open,setOpen]=useState<number|null>(hosts.length<=1?0:null);
  const [query,setQuery]=useState('');
  const listRef=useExpandedRow(open);
  const visible=hosts.map((host,i)=>({host,i})).filter(({host})=>`${host.name} ${host.localTarget??host.base} ${host.mount}`.toLowerCase().includes(query.trim().toLowerCase()));
  function add(kind:'local'|'ssh'|'http'){
    const isSsh=kind==='ssh';
    setQuery('');setOpen(hosts.length);
    if(kind==='local'){change([...hosts,{name:'',base:newLocalId(),localTarget:'',mount:'/'}]);return;}
    change([...hosts,{name:'',base:isSsh?'ssh://':'',mount:'/',...(isSsh?{user:'dsc'}:{})}]);
  }
  return <>
    <div className="cs-selection-title"><h3>监控主机 · {hosts.length}/{limit}</h3>
      <button type="button" className="button" disabled={hosts.length>=limit} onClick={()=>add(desktopSsh?'local':ssh?'ssh':'http')}><Plus size={15}/>添加主机</button>
    </div>
    {desktopSsh&&hosts.some(h=>h.base.startsWith(localPrefix))&&<p>本机 SSH 由这台电脑采集，DSC 留在托盘即可。局域网主机也可使用屏幕直连。</p>}
    {hosts.length>5&&<input type="search" aria-label="筛选主机" placeholder="名称、IP 或挂载点" value={query} onChange={e=>setQuery(e.target.value)}/>}
    {hosts.length===0?<p>{ssh?'SSH 直接读取 Linux 指标，也可使用 Node Exporter。':'添加局域网 Node Exporter 地址。SSH 需屏幕支持。'}</p>:
      <div className="cs-edit-list" ref={listRef}>{!visible.length&&<p>没有匹配的主机</p>}{visible.map(({host:h,i})=>{
        const local=h.base.startsWith(localPrefix);
        const isSsh=h.base.startsWith('ssh://');const expanded=i===open;
        const remote=sshInfo?.peers?.find(v=>v.base===sshOrigin(h.base))?.fingerprint;
        const mismatch=!!(remote&&h.fingerprint&&remote!==h.fingerprint);
        const patch=(value:Partial<Host>)=>change(hosts.map((row,j)=>j===i?{...row,...value}:row));
        function connectAs(mode:string){
          patch({base:mode==='local'?newLocalId():mode==='ssh'?'ssh://':'',localTarget:mode==='local'?'':undefined,user:mode==='ssh'?'dsc':undefined,fingerprint:undefined});
        }
        const label=h.name||`主机 ${i+1}`;
        return <div key={i} className="cs-editor" data-expanded={expanded}>
          <div className="cs-editor-heading">
            <button type="button" className="cs-editor-toggle" aria-expanded={expanded} onClick={()=>setOpen(expanded?null:i)}>
              <Server size={19}/><span><b>{label}</b><small>{local?(h.localTarget===undefined?'其他电脑采集':'本机 SSH'):(isSsh?'屏幕 SSH':'Node Exporter')} · {h.mount||'/'}</small></span><ChevronDown size={16}/>
            </button>
            <Arrows i={i} n={hosts.length} name={`主机 ${i+1}`} swap={to=>{change(moved(hosts,i,to));setOpen(to);}}/>
            <button className="icon-button" type="button" aria-label={`移除主机 ${i+1}`} onClick={()=>{change(hosts.filter((_,j)=>j!==i));setOpen(null);}}><Trash2 size={16}/></button>
          </div>
          {expanded&&<div className="cs-editor-body">
            <div className="cs-fields"><label>名称<input value={h.name} placeholder="书房 NAS" maxLength={16} onChange={e=>patch({name:e.target.value})}/></label>
              <label>连接方式<select value={local?'local':isSsh?'ssh':'http'} onChange={e=>connectAs(e.target.value)}>{(desktopSsh||local)&&<option value="local">本机 SSH</option>}{(isSsh||ssh)&&<option value="ssh">屏幕直连 · SSH</option>}<option value="http">屏幕直连 · Node Exporter</option></select></label>
            </div>
            {local?<label>SSH 别名或地址<input autoComplete="off" spellCheck={false} maxLength={324} value={h.localTarget??''} placeholder={h.localTarget===undefined?'由其他电脑采集，填写后改用本机':'my-server 或 user@host:22'} onChange={e=>patch({localTarget:e.target.value,base:newLocalId()})}/></label>:
            <label>{isSsh?'主机与端口':'监控地址'}<input value={isSsh?h.base.slice(6):h.base} placeholder={isSsh?'192.168.1.20:22':'192.168.1.20:9100'} onChange={e=>{const base=isSsh?'ssh://'+e.target.value.replace(/^ssh:\/\//i,''):e.target.value.replace(/^ssh:\/\//i,'ssh://');patch({base,fingerprint:undefined,...(!isSsh&&base.startsWith('ssh://')?{user:'dsc'}:{})});}}/></label>
            }
            <div className="cs-fields">
              {isSsh&&<label>SSH 用户名<input value={h.user??''} placeholder="dsc" maxLength={32} autoComplete="off" onChange={e=>patch({user:e.target.value})}/></label>}
              <label>挂载点<input value={h.mount} readOnly={local&&h.localTarget===undefined} placeholder="/volume1" maxLength={90} onChange={e=>patch({mount:e.target.value,...(local?{base:newLocalId()}:{})})}/></label>
            </div>
            {isSsh&&!ssh&&<p role="alert">当前屏幕不支持 SSH，请更新固件或选择 Node Exporter。</p>}
            {isSsh&&ssh&&<>
              <label>主机指纹<input value={h.fingerprint??''} maxLength={60} spellCheck={false} placeholder="SHA256:…   首次可留空" onChange={e=>patch({fingerprint:e.target.value})}/></label>
              {remote&&remote!==h.fingerprint&&<div className="cs-confirm-key">
                <p role={mismatch?'alert':undefined}>{mismatch?'主机指纹已更改，连接已暂停。':'核对服务器上的主机指纹后再使用。'}</p>
                <code>{remote}</code>
                <button type="button" className="button" onClick={()=>patch({fingerprint:remote})}>已核对，使用此指纹</button>
              </div>}
            </>}
          </div>}
        </div>;
      })}</div>}
    {ssh&&hosts.some(h=>h.base.startsWith('ssh://'))&&<PublicKey value={sshInfo?.publicKey}/>}
  </>;
}
export function FamilyEditor({home,available,rooms,limit,change,remove}:{home:House;available:Entity[];rooms:boolean;limit:number;change:(v:House)=>void;remove:(id:string)=>void}){
  const [open,setOpen]=useState('');const [query,setQuery]=useState('');const [filter,setFilter]=useState('');
  const listId=useId();
  const listRef=useExpandedRow(open);
  const roomNames=[...new Set(home.entities.map(id=>home.options?.[id]?.room?.trim()).filter((v):v is string=>!!v))];
  const room=filter==='*'||filter==='-'||roomNames.includes(filter)?filter:'';
  function patch(id:string,value:Partial<DeviceChoice>){change({...home,options:{...home.options,[id]:{...home.options?.[id],...value}}});}
  const list=home.entities.map((id,i)=>{
    const item=available.find(it=>it.id===id);const pref=home.options?.[id]??{};const domain=id.split('.')[0];
    const label=pref.alias||item?.name||id;
    return {id,i,item,pref,domain,label};
  }).filter(({label,id,pref,item})=>(!room||room==='*'&&pref.favorite||room==='-'&&!pref.room||pref.room?.trim()===room||id===open)&&`${label} ${pref.room??''} ${item?.name??''} ${id}`.toLowerCase().includes(query.trim().toLowerCase()));
  return <>
    <div className="cs-selection-title"><h3>桌面设备 · {home.entities.length}/{limit}</h3><small>{rooms?'常用优先，首页显示前 4 个':'前 4 个显示在首页'}</small></div>
    {rooms&&home.entities.length>0&&<>
      <div className="cs-family-toolbar"><input type="search" placeholder="筛选已选设备" aria-label="筛选已选设备" value={query} onChange={e=>setQuery(e.target.value)}/>
        <select aria-label="按房间筛选" value={room} onChange={e=>{setOpen('');setFilter(e.target.value);}}>
          <option value="">全部房间</option><option value="*">常用</option>{roomNames.map(r=><option key={r} value={r}>{r}</option>)}<option value="-">未分房间</option>
        </select>
      </div>
      <datalist id={listId}>{roomNames.map(r=><option value={r} key={r}/>)}</datalist>
    </>}
    {!!home.entities.length&&<div className="cs-edit-list" ref={listRef}>{!list.length&&<p>没有匹配的设备</p>}{list.map(({id,i,pref,domain,item,label})=>{
      const expanded=rooms&&open===id;
      const Icon=symbols[(pref.icon||autoIcon[domain]) as keyof typeof symbols]??Activity;
      const canSwitch=controllable.includes(domain);
      return <div className="cs-editor" key={id} data-expanded={expanded}>
        <div className="cs-editor-heading">
          <button className="cs-editor-toggle" title={id} type="button" aria-expanded={expanded} disabled={!rooms} onClick={()=>setOpen(expanded?'':id)}>
            <Icon size={19}/><span><b>{label}</b><small>{pref.room?pref.room+' · ':''}{homeLabels[domain]}{item?.available&&item.display?' · '+item.display:''}{pref.readOnly?' · 只读':''}</small></span>{rooms&&<ChevronDown size={16}/>}
          </button>
          {rooms&&<button className="icon-button cs-star" aria-label={`常用 ${label}`} aria-pressed={!!pref.favorite} type="button" onClick={()=>patch(id,{favorite:!pref.favorite})}><Star size={16} fill={pref.favorite?'currentColor':'none'}/></button>}
          <Arrows i={i} n={home.entities.length} name={label} swap={to=>change({...home,entities:moved(home.entities,i,to)})}/>
          <button type="button" className="icon-button" aria-label={`移除 ${label}`} onClick={()=>remove(id)}><Trash2 size={15}/></button>
        </div>
        {expanded&&<div className="cs-editor-body">
          <div className="cs-fields">
            <label>房间<input list={listId} placeholder="选择或输入房间" maxLength={16} value={pref.room||''} onChange={e=>patch(id,{room:e.target.value})}/></label>
            <label>显示名称<input placeholder={item?.name||id} value={pref.alias||''} maxLength={21} onChange={e=>patch(id,{alias:e.target.value})}/></label>
          </div>
          <div className="cs-icon-choice" role="group" aria-label="设备图标">
            <button type="button" aria-pressed={!pref.icon} onClick={()=>patch(id,{icon:''})}>自动</button>
            {Object.entries(symbols).map(([name,Svg],j)=><button type="button" aria-label={iconNames[j]} title={iconNames[j]} aria-pressed={pref.icon===name} key={name} onClick={()=>patch(id,{icon:name})}><Svg size={18}/></button>)}
          </div>
          {canSwitch?<label className="cs-readonly"><input type="checkbox" checked={!!pref.readOnly} onChange={e=>patch(id,{readOnly:e.target.checked})}/>仅显示状态</label>:<small>此类型仅显示状态</small>}
          <small title={id}>{id}</small>
        </div>}
      </div>;
    })}</div>}
  </>;
}
