import { useEffect, useRef, useState } from 'react';
import type { ApplicationPreferences, ApplicationSettingsState } from '../../../protocol/workspace';
import { listen } from '@tauri-apps/api/event';
import { command, desktopRuntime } from '../bridge';
import { useDesk, useDirtyGuard } from '../context';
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
  const toggle=(key:'startHidden'|'autostartEnabled'|'closeToTray'|'lowPowerMode'|'collectionEnabled',label:string,hint:string)=><div className="settings-form-row"><div><strong className="control-label">{label}</strong><p>{hint}</p></div><Toggle label={label} checked={draft[key]} onChange={value=>setDraft({...draft,[key]:value})}/></div>;
  const save=async()=>{setBusy(true);setError('');try{const next=await command<ApplicationSettingsState>('save_application_settings',{preferences:draft});accept(next);notify('应用设置已保存。','success');}catch(e){setError(errorText(e));}finally{setBusy(false);}};
  return <div className="application-preferences"><ThemeChoice expanded/>
    <form id="application-preferences" className="desk-app-form" onSubmit={e=>{e.preventDefault();if(dirty&&!busy)void save();}}>
    <section><div className="panel-heading"><h2>启动与托盘</h2></div><div className="preference-group">
      {toggle('startHidden','启动时收起到托盘','从系统托盘打开主窗口。')}
      {toggle('autostartEnabled','登录系统后自动启动',desktopRuntime?`系统启动项：${state.autostartActual?'已启用':'未启用'}`:'浏览器演示仅保存偏好。')}
      {toggle('closeToTray','关闭窗口时留在托盘','从托盘菜单选择退出可结束应用。')}
      {state.autostartError&&<p className="inline-error">{state.autostartError}</p>}
      <p className="field-help">{desktopRuntime?(state.trayAvailable?'系统托盘可用':'系统托盘当前不可用'):'系统托盘需要桌面版。'}</p>
    </div></section>
    <section><div className="panel-heading"><h2>后台采集</h2></div><div className="preference-group">
      {toggle('collectionEnabled','后台更新数据','更新已启用的用量来源和打印机状态。关闭后仍可手动刷新。')}
      {toggle('lowPowerMode','省电模式','用量采集间隔至少 120 秒，打印机轮询间隔为 15 秒。')}
      <div className="settings-form-row"><label htmlFor="collection-period" className="control-label">后台刷新间隔</label><div className="number-unit"><input id="collection-period" type="number" required min="30" max="3600" value={draft.backgroundRefreshSeconds} onChange={e=>setDraft({...draft,backgroundRefreshSeconds:Number(e.target.value)})}/><span>秒</span></div></div>
    </div></section>{error&&<p role="alert" className="inline-error">{error}</p>}
    {desktopRuntime&&<SoftwareUpdate dirty={dirty}/> }
    <PageActions>{dirty&&<button type="button" className="button" disabled={busy} onClick={()=>setDraft(state.preferences)}>撤销修改</button>}<button type="submit" form="application-preferences" className={'button'+(dirty?' primary has-changes':'')} disabled={!dirty||busy}>保存应用设置</button></PageActions>
  </form></div>;
}

type VersionCheck={current:string;version:string|null;canInstall:boolean};
function SoftwareUpdate({dirty}:{dirty:boolean}){
  const {app}=useDesk();
  const [result,setResult]=useState<VersionCheck|null>(null);
  const [status,setStatus]=useState<'checking'|'installing'|null>(null);
  const [error,setError]=useState('');
  const run=async(action:'check'|'install'|'open')=>{
    setError('');
    try{
      if(action==='open'){await command('open_desktop_releases');return;}
      if(action==='install'&&result?.version){setStatus('installing');await command('install_desktop_update',{version:result.version});}
      else{setStatus('checking');setResult(await command<VersionCheck>('check_desktop_update'));}
    }catch(e){setError(errorText(e));}finally{setStatus(null);}
  };
  const hint=status==='checking'?'正在检查更新…':status==='installing'?'正在下载并验证安装包…':!result?'检查正式版更新':!result.canInstall?'此版本通过发布页更新':result.version?('新版本 '+result.version+(dirty?' · 请先保存设置':' · 安装后重启')):'已是最新版本';
  return <section><div className="panel-heading"><h2>软件更新</h2></div><div className="preference-group"><div className="settings-form-row"><div><strong className="control-label">DSC {app.appVersion}</strong><p aria-live="polite">{error||hint}</p></div><div className="device-tool-actions">
    <button className="text-button" type="button" disabled={!!status} onClick={()=>void run('open')}>发布页</button>
    {result?.version?<button type="button" className="button primary" disabled={dirty||!!status} onClick={()=>void run('install')}>安装并重启</button>:<button type="button" className="button" disabled={!!status} onClick={()=>void run('check')}>检查更新</button>}
  </div></div></div></section>;
}
