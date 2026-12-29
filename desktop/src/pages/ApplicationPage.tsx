import { useEffect, useRef, useState } from 'react';
import type { ApplicationPreferences, ApplicationSettingsState } from '../../../protocol/workspace';
import { listen } from '@tauri-apps/api/event';
import { command, desktopRuntime, hostPlatform, trayName } from '../bridge';
import { useDesk, useDirtyGuard } from '../context';
import SoftwareUpdate from './SoftwareUpdate';
import PageActions from '../PageActions';
import {ThemeChoice} from '../appearance';
import { errorText, Toggle } from '../ui';

export default function ApplicationPage(){
  const {notify}=useDesk();
  const [state,setState]=useState<ApplicationSettingsState|null>(null),[draft,setDraft]=useState<ApplicationPreferences|null>(null);
  const [error,setError]=useState(''),[busy,setBusy]=useState(false),[attempt,setAttempt]=useState(0);
  const accept=(value:ApplicationSettingsState)=>{setState(value);setDraft(value.preferences);};
  useEffect(()=>{let active=true;void command<ApplicationSettingsState>('get_application_settings').then(v=>{if(active){accept(v);setError('');}}).catch(e=>{if(active)setError(errorText(e));});return()=>{active=false;};},[attempt]);
  const lastSaved=useRef<ApplicationPreferences|null>(null);
  lastSaved.current=state?.preferences||null;
  useEffect(()=>{
    if(!desktopRuntime)return;
    let active=true;
    const unlisten=listen<ApplicationSettingsState>('application-settings-changed',event=>{
      if(!active)return;
      const previous=lastSaved.current, next=event.payload;
      setState(next);
      setDraft(current=>{
        if(!current||!previous)return next.preferences;
        // The tray changes collectionEnabled. Preserve any unfinished edits to other fields.
        return {...current,collectionEnabled:current.collectionEnabled===previous.collectionEnabled?next.preferences.collectionEnabled:current.collectionEnabled};
      });
    }).catch(()=>undefined);
    return ()=>{active=false;void unlisten.then(stop=>stop?.());};
  },[]);
  useDirtyGuard(Boolean(state && draft && JSON.stringify(draft)!==JSON.stringify(state.preferences)));
  if(!draft||!state)return <div role="status">{error||'正在读取应用设置…'}{error&&<button className="button" onClick={()=>setAttempt(v=>v+1)}>重试</button>}</div>;
  const dirty=JSON.stringify(draft)!==JSON.stringify(state.preferences);
  const noTray = desktopRuntime && !state.trayAvailable;
  const toggle=(key:'startHidden'|'autostartEnabled'|'closeToTray'|'lowPowerMode'|'collectionEnabled',label:string,hint:string)=><div className="settings-form-row"><div><strong className="control-label">{label}</strong><p>{hint}</p></div><Toggle label={label} disabled={busy || (noTray && (key==='closeToTray'||key==='startHidden'))} checked={noTray && (key==='closeToTray'||key==='startHidden') ? false : draft[key]} onChange={value=>setDraft({...draft,[key]:value})}/></div>;
  const save=async()=>{setBusy(true);setError('');try{const next=await command<ApplicationSettingsState>('save_application_settings',{preferences:draft});accept(next);notify('应用设置已保存。','success');}catch(e){setError(errorText(e));}finally{setBusy(false);}};
  return <div className="application-preferences"><ThemeChoice expanded/>
    <form id="application-preferences" className="desk-app-form" onSubmit={e=>{e.preventDefault();if(dirty&&!busy)void save();}}>
    <SoftwareUpdate prefs={draft.updates} dirty={dirty} changed={JSON.stringify(draft.updates)!==JSON.stringify(state.preferences.updates)} onChange={updates=>setDraft({...draft,updates})}/>
    <section><div className="panel-heading"><h2>启动与后台</h2><span className="field-help">{hostPlatform}</span></div><div className="preference-group">
      {!noTray && toggle('startHidden',`启动时收起到${trayName}`,`从${trayName}打开主窗口。`)}
      {toggle('autostartEnabled','登录系统后自动启动',desktopRuntime?`系统启动项：${state.autostartActual?'已启用':'未启用'}`:'浏览器演示仅保存偏好。')}
      {!noTray && toggle('closeToTray',`关闭窗口时留在${trayName}`,`从${trayName}选择退出可结束应用。`)}
      {state.autostartError&&<p className="inline-error">{state.autostartError}</p>}
      {noTray && <p className="field-help">{trayName}不可用，启动时会直接打开主窗口。</p>}
    </div></section>
    <section><div className="panel-heading"><h2>后台采集</h2></div><div className="preference-group">
      {toggle('collectionEnabled','后台更新数据','更新已启用的用量来源和打印机状态。关闭后仍可手动刷新。')}
      {toggle('lowPowerMode','省电模式','用量采集间隔至少 120 秒，打印机轮询间隔为 15 秒。')}
      <div className="settings-form-row"><label htmlFor="collection-period" className="control-label">后台刷新间隔</label><div className="number-unit"><input id="collection-period" type="number" required min="30" max="3600" value={draft.backgroundRefreshSeconds} onChange={e=>setDraft({...draft,backgroundRefreshSeconds:Number(e.target.value)})}/><span>秒</span></div></div>
    </div></section>{error&&<p role="alert" className="inline-error">{error}</p>}
    <PageActions>{dirty&&<button type="button" className="button" disabled={busy} onClick={()=>setDraft(state.preferences)}>撤销修改</button>}<button type="submit" form="application-preferences" className={'button'+(dirty?' primary has-changes':'')} disabled={!dirty||busy}>保存应用设置</button></PageActions>
  </form></div>;
}
