import { useState } from 'react';
import { Download, ExternalLink, FolderOpen, RefreshCw, RotateCw } from 'lucide-react';
import type { UpdatePreferences, UpdateRoute } from '../../../protocol/workspace';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import { errorText, Toggle } from '../ui';

const routes: [UpdateRoute,string][] = [['auto','自动'],['accelerated','国内加速'],['direct','仅直连']];
const phaseNames = { checking:'正在检查更新', downloading:'正在下载', verifying:'正在校验安装包', installing:'正在安装', idle:'' };
const mb = (bytes:number) => (bytes/1048576).toFixed(1);
type Props = {prefs:UpdatePreferences;dirty:boolean;changed:boolean;onChange:(next:UpdatePreferences)=>void};

export default function SoftwareUpdate({prefs,dirty,changed,onChange}:Props){
  const {app,softwareUpdate:s,holdNavigation,pendingDeviceSync}=useDesk();
  const [waiting,setWaiting]=useState(false), [error,setError]=useState('');
  const phase=s?.phase??'idle', busy=waiting||phase!=='idle';
  const install=s?.ready && s.canInstall;
  const blocked=install && (dirty||pendingDeviceSync);
  const button=busy ? phaseNames[phase]||'请稍候' : install?'安装并重启':s?.ready?'打开文件夹':s?.version?'下载更新':'检查更新';
  const Icon=busy?RefreshCw:install?RotateCw:s?.ready?FolderOpen:s?.version?Download:RefreshCw;
  const action=async (checkOnly=false)=>{
    setWaiting(true);setError('');
    const release=(!checkOnly&&install)?holdNavigation():undefined;
    try{
      if (!checkOnly && s?.ready) await command('install_desktop_update',{version:s.version});
      else await command('check_desktop_update',{download:!checkOnly && (Boolean(s?.version)||(prefs.enabled&&prefs.download))});
    }catch(e){setError(errorText(e));}finally{release?.();setWaiting(false);}
  };
  const checked=s?.checkedAt?new Date(s.checkedAt).toLocaleString('zh-CN',{month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit',hour12:false}):'';
  const problem=error||s?.error;
  const hint=!desktopRuntime?'在 DSC 桌面应用中检查更新':changed?'保存设置后应用新的更新偏好':
    phase==='downloading'&&s?.total ? [s.via,mb(s.received)+' / '+mb(s.total)+' MB'].filter(Boolean).join(' · '):
    phase!=='idle'?phaseNames[phase]:problem|| (blocked?'请先保存或同步待处理的设置':
    s?.ready?(install?'签名已验证，重启后生效':'已校验，请打开文件夹安装'):
    s?.version?'可下载 · '+mb(s.total)+' MB':checked?'未发现更新 · '+checked:'从 GitHub Releases 获取新版本');
  return <section className="software-update" aria-label="软件更新">
    <div className="panel-heading"><h2>软件更新</h2></div>
    <div className="preference-group">
      <div className="settings-form-row update-release">
        <div className="update-version">
          <strong className="control-label">DSC {s?.current||app.appVersion}{s?.full?' · 完整版':''}</strong>
          {s?.version&&<span className="update-next">新版本 {s.version}</span>}
          <p role="status" data-error={!!problem}>{hint}</p>
          {phase==='downloading'&&s?.total?<progress aria-label="更新下载进度" value={s.received} max={s.total}/>:null}
        </div>
        <div className="update-actions">
          {desktopRuntime?<button type="button" className="text-button" onClick={()=>void command('open_desktop_releases').catch(e=>setError(errorText(e)))}>发布页<ExternalLink size={13}/></button>:
            <a className="text-button" href="https://github.com/guapi-exe/DSC/releases" target="_blank" rel="noreferrer">发布页<ExternalLink size={13}/></a>}
          {s?.version&&!busy&&<button className="icon-button" type="button" disabled={changed} aria-label="重新检查" title="重新检查" onClick={()=>void action(true)}><RefreshCw size={15}/></button>}
          <button className={'button'+(s?.version?' primary':'')} type="button" disabled={!desktopRuntime||busy||blocked||changed} onClick={()=>void action()}><Icon className={busy?'spin':''} size={15}/>{button}</button>
        </div>
      </div>
      <div className="update-grid">
        <div className="settings-form-row"><span>自动检查更新</span><Toggle label="自动检查更新" checked={prefs.enabled} onChange={enabled=>onChange({...prefs,enabled})}/></div>
        <div className="settings-form-row"><span>自动下载更新</span><Toggle label="自动下载更新" disabled={!prefs.enabled} checked={prefs.enabled&&prefs.download} onChange={download=>onChange({...prefs,download})}/></div>
        <div className="settings-form-row"><span>更新通道</span><div className="desk-segments" role="group" aria-label="更新通道">
          {[false,true].map(preview=><button type="button" key={String(preview)} aria-pressed={prefs.preview===preview} onClick={()=>onChange({...prefs,preview})}>{preview?'含预览版':'正式版'}</button>)}
        </div></div>
        <div className="settings-form-row"><span>下载线路</span><div className="desk-segments" role="group" aria-label="下载线路">
          {routes.map(([route,label])=><button key={route} type="button" aria-pressed={prefs.route===route} onClick={()=>onChange({...prefs,route})}>{label}</button>)}
        </div></div>
      </div>
    </div>
  </section>;
}
