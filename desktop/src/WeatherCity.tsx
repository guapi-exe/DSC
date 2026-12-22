import {useEffect, useRef, useState} from 'react';
import {Check, ChevronRight, LoaderCircle, LocateFixed, Search, Wifi} from 'lucide-react';
import {command} from './bridge';
import {useDesk} from './context';
import {Modal} from './ui';
import './weather-city.css';

type Place = {city:string;region?:string;lat:number;lon:number;source:'computer'|'manual'|'network'};
type Report = {pending:number;notice?:string;places?:Place[];data?:{site:Place;savedAt:number;time:string}};
const wait = (ms:number) => new Promise<void>(done=>window.setTimeout(done,ms));
function computerPosition():Promise<Place> {
  return new Promise((resolve,reject)=>{
    if(!navigator.geolocation) return reject(new Error('本机没有提供定位，请搜索城市。'));
    navigator.geolocation.getCurrentPosition(({coords})=>{
      const round=(v:number)=>Math.round(v*10)/10;
      resolve({city:'电脑位置',source:'computer',lat:round(coords.latitude),lon:round(coords.longitude)});
    },()=>reject(new Error('没有获取到电脑位置，请检查系统位置权限或搜索城市。')),
    {enableHighAccuracy:false,timeout:9000,maximumAge:300000});
  });
}
function describe(p:Place){return p.region||[p.lat.toFixed(2)+'°',p.lon.toFixed(2)+'°'].join(' · ')}
export function WeatherSetting(){
  const {app}=useDesk();const [open,setOpen]=useState(false);
  if(!app.device.capabilities.includes('weather.v1')) return null;
  const ready=!app.demoMode&&app.device.connected&&app.cards.some(c=>c.builtin&&c.enabled&&c.manifest.id==='weather');
  return <><div className="desk-setting-row"><div><strong>天气城市</strong></div>
    <button type="button" className="text-button" disabled={!ready} onClick={()=>setOpen(true)}>{ready?'选择城市':!app.device.connected?'请连接屏幕':'请启用天气卡片'}<ChevronRight size={16}/></button></div>
    {open&&ready&&<WeatherCity key={app.device.id} onClose={()=>setOpen(false)}/>}</>;
}
export function WeatherCity({onClose}:{onClose:()=>void}){
  const {app,notify}=useDesk();const deviceId=app.device.id;
  const [query,setQuery]=useState(''),[rows,setRows]=useState<Place[]>([]),[picked,select]=useState<Place>(),[current,setCurrent]=useState<Place>();
  const [message,show]=useState(''),[busy,setBusy]=useState('读取中');
  const epoch=useRef(0),last=useRef(0);
  const ready=!app.demoMode&&app.device.connected&&app.device.capabilities.includes('weather.v1');
  const request=(patch?:Record<string,unknown>)=>command<Report>('device_weather',{deviceId,patch});
  async function action(mode:'open'|'search'|'computer'|'locate'|'set'){
    const id=++epoch.current;const live=()=>epoch.current===id;
    const label={open:'读取中',search:'正在搜索',computer:'正在定位',locate:'正在定位',set:'正在更新屏幕'}[mode];
    setBusy(label);show('');
    try {
      if(mode==='computer'){
        const point=await computerPosition();if(live()){setRows([point]);select(point);}return;
      }
      if(mode!=='open'){
        await wait(Math.max(0,1000-(Date.now()-last.current)));if(!live())return;
        last.current=Date.now();
      }
      const patch=mode==='open'?undefined:mode==='search'?{type:mode,query:query.trim()}:mode==='set'?{...picked,type:'set'}:{type:mode};
      let r=await request(patch);const deadline=Date.now()+29000;
      while(r.pending&&live()){
        if(Date.now()>deadline)throw new Error('屏幕还在处理，请稍后查看。');
        await wait(650);if(!live())return;r=await request();
      }
      if(!live())return;
      setCurrent(r.data?.site);
      if(r.notice)throw new Error(r.notice);
      if(mode==='set'){
        const p=r.data?.site;
        if(!picked||!p||p.city!==picked.city||Math.abs(p.lat-picked.lat)>.001||Math.abs(p.lon-picked.lon)>.001)throw new Error('屏幕还未保存所选城市，请重试。');
        notify('屏幕天气已更新：'+p.city,'success');onClose();return;
      }
      if(mode==='search'||mode==='locate'){
        const result=(r.places||[]).filter(p=>p.source===(mode==='search'?'manual':'network'));
        setRows(result);select(result[0]);if(!result.length)show('未找到城市，请换用拼音或英文名。');
      }
    }catch(e){if(live())show(e instanceof Error?e.message:'屏幕暂时没有响应。')}
    finally{if(live())setBusy('')}
  }
  useEffect(()=>{if(ready)void action('open');else setBusy('');return()=>{epoch.current++}},[deviceId,ready]);
  const disabled=!ready||!!busy;
  return <Modal className="weather-city" title="天气城市" onClose={onClose}>
    <div className="form-body">
      {!ready?<p role="status">请先连接支持天气卡片的 DSC 屏幕。</p>:<>
        <div className="wx-current"><span>当前城市</span><strong>{current?.city||(busy?'读取中…':'尚未设置')}</strong></div>
        <form className="wx-search" onSubmit={e=>{e.preventDefault();if(!disabled&&query.trim().length>=2)void action('search')}}>
          <label className="zone-search"><Search size={16}/><input type="search" aria-label="搜索天气城市" placeholder="城市名、拼音或英文" value={query} maxLength={32} onChange={e=>{setQuery(e.target.value);select(undefined);setRows([])}} disabled={disabled}/></label>
          <button className="button" disabled={disabled||query.trim().length<2}>搜索</button>
        </form>
        <div className="wx-methods">
          <button className="button" disabled={disabled} onClick={()=>void action('computer')}><LocateFixed size={16}/>电脑定位</button>
          <button className="button" disabled={disabled} onClick={()=>void action('locate')}><Wifi size={16}/>屏幕 Wi-Fi 定位</button>
        </div>
        {busy?<div role="status" className="wx-load"><LoaderCircle size={16}/>{busy}…</div>:null}
        {message&&<p role="alert" className="wx-error">{message}</p>}
        {!!rows.length&&<div className="wx-list" aria-label="候选城市">{rows.map((p,i)=><button key={i} type="button" disabled={disabled} aria-pressed={p===picked} onClick={()=>select(p)}>
          <strong>{p.city}</strong><span>{describe(p)}</span>{p===picked?<Check size={17}/>:null}</button>)}</div>}
        {picked?.source==='computer'&&<label className="field-label"><span>屏幕显示名称</span><input aria-label="屏幕显示名称" value={picked.city} maxLength={22} onChange={e=>{const p={...picked,city:e.target.value};select(p);setRows([p])}} disabled={disabled}/></label>}
        <div className="wx-help">{picked?.source==='computer'?'仅发送取整到 0.1° 的坐标。':picked?.source==='network'?'按屏幕公网 IP 估算，请确认城市。':'城市保存在屏幕上，电脑关机后天气仍会更新。'}</div>
        <div className="modal-actions"><button className="button" onClick={onClose}>关闭</button><button className="button primary" disabled={disabled||!picked?.city.trim()} onClick={()=>void action('set')}>发送到屏幕</button></div>
      </>}
    </div>
  </Modal>;
}
