import { RollingValue } from '../RollingValue';
import {useEffect,useState,type ReactNode} from 'react';
import {ArrowRight,BriefcaseBusiness,HardDrive,Moon,DoorOpen,RotateCcw,RefreshCw,Download,Send} from 'lucide-react';
import {open,save} from '@tauri-apps/plugin-dialog';
import {command,desktopRuntime,hostPlatform} from '../bridge';
import {useAutoExtend} from '../useAutoExtend';
import {useDesk} from '../context';
import {errorText,Modal,Toggle} from '../ui';
import {Printer3D} from '../Printer3D';
import {NoticeHelper} from './NoticeHelper';
import './DeviceHub.css';

type Options={smart:boolean;computer:boolean;helper:boolean;printing:boolean;downloads:boolean;ai:boolean;hideTaskTitles:boolean};
type Hub={online:boolean;supported:boolean;undo:boolean;sceneUndo:boolean;systemAccess:boolean;options:Options};
type Space={apps:number;games:number;covers:number;cache:number;reclaimable:number;external:number;saves:number;total:number;free:number;cleared:number;partial:boolean;failed:number};
type Preview={sha256:string;created:string;cards:number;missing:number;printers:number;layout:string;brightness:number;theme:string;background?:boolean};
const scenes=[['work','工作','多卡 · 75%',BriefcaseBusiness],['night','夜间','时钟 · 10%',Moon],['print','打印监控','打印机 · 70%',Printer3D],['away','离开电脑','时钟 · 25%',DoorOpen]] as const;
const notifyPlatform=hostPlatform==='Linux' || hostPlatform==='Windows' ? hostPlatform : undefined;
const systemNote=hostPlatform==='Linux'?'接收本次桌面会话的标准通知。只提取应用名称和更新编号，不记录标题和正文。':'仅提示来源应用。需要支持通知访问的安装版和系统授权。';
const hooks=[['printing','打印完成','电脑管理的局域网打印机。屏端已配对的打印机独立提醒。'],['downloads','下载完成','下载目录出现新文件并停止增长后提醒。']] as const;
const fmt=(n:number)=>n<1024?`${n} B`:n<1048576?`${(n/1024).toFixed(1)} KiB`:n<1073741824?`${(n/1048576).toFixed(1)} MiB`:`${(n/1073741824).toFixed(1)} GiB`;
function Row({title,desc,children}:{title:string;desc?:string;children:ReactNode}){
  return <div className="desk-setting-row"><div><strong>{title}</strong>{desc&&<p>{desc}</p>}</div><div className="hub-actions">{children}</div></div>;
}
export default function DeviceHub({maintenance=false}:{maintenance?:boolean}){
  const {app,busy,notify,update,pendingDeviceSync,navigate,holdNavigation}=useDesk();
  const canEnableSmart=useAutoExtend();
  const deviceId=app.device.id,paired=desktopRuntime&&!app.demoMode&&!!deviceId;
  const [hub,setHub]=useState<Hub>(),[space,setSpace]=useState<Space>(),[doing,setDoing]=useState('');
  const [preview,setPreview]=useState<{data:Preview;path?:string;undo:boolean}>(),[issue,setIssue]=useState('');
  const blocked=busy||!!doing,online=!!hub?.online&&app.device.connected,enhanced=online&&!!hub?.supported;
  const call=<T,>(action:string,input:unknown={})=>command<T>('desk_hub',{action,input,deviceId});
  async function read(signal?:AbortSignal){
    if(!paired)return;
    const next=await call<Hub>('status');if(signal?.aborted)return;setHub(next);
    if(!maintenance||!next.supported||!next.online){setSpace(undefined);return;}
    const sizes=await call<Space>('storage');if(!signal?.aborted)setSpace(sizes);
  }
  useEffect(()=>{setHub(undefined);setSpace(undefined);setIssue('');setPreview(undefined);const ctrl=new AbortController();
    void read(ctrl.signal).catch(e=>{if(!ctrl.signal.aborted)setIssue(errorText(e))});return()=>ctrl.abort();
  },[deviceId,paired,app.device.connected,maintenance]);
  async function run(key:string,task:()=>Promise<void>){
    if(blocked)return;const release=holdNavigation();setDoing(key);setIssue('');
    try{await task()}catch(e){const text=errorText(e);setIssue(text);notify(text,'error')}
    finally{setDoing('');release()}
  }
  const config=(key:keyof Options,on:boolean)=>void run(key,async()=>{
    if(!hub)return;
    if(key==='computer'&&on&&!await command<boolean>('hub_permission'))throw Error(hostPlatform==='Windows'?'Windows 未授予通知权限。请检查系统权限及当前安装包的通知访问能力。':'无法获取系统通知，可改用脚本提醒。');
    const options=await call<Options>('configure',{...hub.options,[key]:on});setHub({...hub,options,systemAccess:key==='computer'?on:hub.systemAccess});
  });
  const toggle=(key:keyof Options,title:string)=><Toggle label={title} checked={!!hub?.options[key]} disabled={blocked||!hub||(!hub.options[key]&&!enhanced)} onChange={v=>config(key,v)}/>;
  const scene=(name:string)=>void run(name,async()=>{
    try{await call('scene',{name})}catch(e){await update('get_app_state',{});await read();throw e}
    await update('get_app_state',{});setHub(prev=>prev&&({...prev,sceneUndo:name!=='undo'}));
    notify(name==='undo'?'已恢复切换前的设置':`已切换到${scenes.find(s=>s[0]===name)?.[1]}场景`,'success');
  });
  const backup=()=>void run('backup',async()=>{
    const path=await save({title:'备份桌面屏',defaultPath:`DSC-${new Date().toISOString().slice(0,10)}.dscbackup`,filters:[{name:'DSC 配置',extensions:['dscbackup']}]});
    if(path){await call('backup',{path});notify('配置已备份','success')}
  });
  const choose=(undo=false)=>void run('preview',async()=>{
    const path=undo?undefined:await open({title:'选择 DSC 备份',multiple:false,directory:false,filters:[{name:'DSC 配置',extensions:['dscbackup']}]});
    if(!undo&&!path)return;
    const data=await call<Preview>('preview',{path,undo});setPreview({data,path:path||undefined,undo});
  });
  const restore=()=>void run('restore',async()=>{
    if(!preview)return;
    const result=await call<{added:number;warnings:string[]}>('restore',{path:preview.path,undo:preview.undo,sha256:preview.data.sha256});
    setPreview(undefined);await update('get_app_state',{});await read();
    const msg=['已恢复屏幕配置',result.added?`${result.added} 台打印机待重新授权`:'',...result.warnings].filter(Boolean).join(' · ');
    if(result.warnings.length)setIssue(msg);notify(msg,result.warnings.length?'info':'success');
  });
  const diagnose=()=>void run('diagnose',async()=>{
    const path=await save({title:'导出诊断包',defaultPath:`DSC-diagnostics-${Date.now()}.zip`,filters:[{name:'脱敏诊断包',extensions:['zip']}]});
    if(path){const r=await call<{online:boolean}>('diagnose',{path});notify(r.online?'诊断包已导出':'已导出本机诊断，屏幕离线','success')}
  });
  const dirty=blocked||pendingDeviceSync||!online;
  return <div className="hub-page" aria-busy={!!doing}>
    {!maintenance&&<>
    <div className="hub-line"><h3>快速场景</h3>{hub?.sceneUndo&&<button className="text-button" disabled={dirty} onClick={()=>scene('undo')}><RotateCcw size={15}/>恢复原设置</button>}</div>
    <div className="hub-scenes">{scenes.map(([id,label,detail,Icon])=><button key={id} disabled={dirty} onClick={()=>scene(id)}><Icon size={21}/><strong>{label}</strong><span>{doing===id?'正在应用…':detail}</span></button>)}</div>
    {pendingDeviceSync&&<p className="hub-note">请先同步已修改的设备设置，再切换场景或备份。</p>}
    {!enhanced&&<p className="hub-note">{!paired?'连接真实设备后可使用场景和联动。':!hub?'正在读取屏端能力…':online?'更新屏端运行时后可用自动副屏、通知和存储管理。':'设备离线，重新连接后刷新。'}</p>}
    <div className="hub-line"><h3>电脑联动</h3><button className="text-button" disabled={blocked||!enhanced} onClick={()=>void run('test',async()=>{await call('test');notify('已发送到屏幕通知中心','success')})}><Send size={14}/>发送测试通知</button></div>
    <section className="desk-settings-sheet" aria-label="电脑联动">
      {(canEnableSmart||hub?.options.smart)&&<Row title="登录电脑后自动进入副屏" desc="DSC 启动后连接这台屏幕。休眠断开后回到卡片，若未操作屏幕，支持的固件可在 12 小时内恢复副屏。">{toggle('smart','登录电脑后自动进入副屏')}</Row>}
      {notifyPlatform&&<Row title={`${notifyPlatform} 通知`} desc={hub?.options.computer&&!hub.systemAccess?'暂未连上通知服务，可重新开启或改用脚本提醒。':systemNote}>{toggle('computer',`${notifyPlatform} 通知`)}</Row>}
      <Row title="AI 任务提醒" desc="等待回答、请求授权、完成或失败时，在屏幕弹出提醒并播放对应音效。">{toggle('ai','AI 任务提醒')}</Row>
      <Row title="隐藏任务标题" desc="在任务卡和提醒中用编号代替标题。数据来源跟随「AI 用量」设置。">{toggle('hideTaskTitles','隐藏任务标题')}</Row>
      {hooks.map(([id,name,note])=><Row key={id} title={name} desc={note}>{toggle(id,name)}</Row>)}
      <Row title="脚本提醒" desc={hostPlatform==='macOS'?'用「快捷指令」或脚本发送指定的短消息，不读取其他应用的通知。':'用本机脚本发送指定的短消息，适合任务完成提醒。'}>{toggle('helper','脚本提醒')}</Row>
      {hub?.options.helper&&<NoticeHelper key={deviceId} deviceId={deviceId} name={app.device.name}/>}
    </section>
    </>}
    {issue&&<p role="alert" className="inline-error">{issue}</p>}
    {maintenance&&<>
    <div className="hub-line"><h3>设备维护</h3><button className="text-button" disabled={blocked||!paired} onClick={()=>void run('refresh',()=>read())}><RefreshCw size={15}/>{doing==='refresh'?'读取中…':'刷新'}</button></div>
    {(!online||pendingDeviceSync)&&<p className="hub-note">{pendingDeviceSync?'有待同步的更改，请先同步再备份。':!paired?'连接已配对的屏幕后可备份配置或管理存储。':!app.device.connected?'设备离线，仍可导出本机诊断包。':!hub?'正在读取设备信息…':'设备暂时无法访问，请刷新。'}</p>}
    <section className="desk-settings-sheet" aria-label="设备维护">
      <Row title="配置备份与恢复" desc="布局、主题、压缩后的背景图片及打印机资料。访问码需重新填写。">
        {hub?.undo&&<button className="text-button" disabled={dirty} onClick={()=>choose(true)}>恢复前的快照</button>}
        <button className="button" disabled={dirty} onClick={()=>choose()}>恢复</button>
        <button className="button primary" disabled={dirty} onClick={backup}>{doing==='backup'?'备份中…':'备份到电脑'}</button>
      </Row>
      <Row title="固件管理" desc="切换渠道、查看更新记录或回退版本。"><button className="text-button" onClick={()=>navigate('firmware')}>管理固件<ArrowRight size={16}/></button></Row>
      <Row title="问题反馈" desc="只导出版本和运行指标，不含账号、设备标识、地址或日志正文。"><button className="button" disabled={blocked||!desktopRuntime} onClick={diagnose}><Download size={16}/>导出诊断包</button></Row>
    </section>
    <div className="hub-line"><h3>屏幕存储</h3>{space&&<span>可用 <RollingValue text={fmt(space.free)}/> / <RollingValue text={fmt(space.total)}/></span>}</div>
    <section className="desk-settings-sheet hub-space" aria-label="屏幕存储">
      {space?<><progress aria-label="已用空间" max={Math.max(1,space.total)} value={Math.max(0,space.total-space.free)}/>
        <dl>{([['apps','应用与卡片'],['games','游戏'],['covers','封面'],['saves','存档'],['cache','缓存']] as const).map(([key,title])=><div key={key}><dt>{title}</dt><dd><RollingValue text={fmt(space[key])}/></dd></div>)}</dl>
        {(space.external>0||space.partial)&&<p className="hub-note">{space.external>0?`游戏和封面包含 TF 卡上的 ${fmt(space.external)}。`:''}{space.partial?'部分目录未统计。':''}</p>}
        <Row title="清理临时缓存" desc={`可清理 ${fmt(space.reclaimable)}，仅移除超过 24 小时的临时文件。`}><button className="button" disabled={blocked||!enhanced||!space.reclaimable} onClick={()=>void run('clean',async()=>{const r=await call<Space>('clean');setSpace(r);notify(`已清理 ${fmt(r.cleared)}${r.failed?`，${r.failed} 项未清理`:''}`,r.failed?'info':'success')})}>清理缓存</button></Row></>:<Row title="暂无存储数据"><HardDrive size={18}/></Row>}
    </section>
    </>}
    {!maintenance&&<details className="desk-disclosure"><summary>屏幕快捷手势</summary><p>卡片桌面三指下滑打开控制中心，双击左上日期区域息屏。在详情页从左边缘向右滑动返回。</p></details>}
    {preview&&<Modal title="恢复这份配置？" subtitle={app.device.name} onClose={()=>{if(!blocked)setPreview(undefined)}}><div className="form-body">
      <dl className="info-list">{[['备份时间',new Date(preview.data.created).toLocaleString()],['卡片',`${preview.data.cards} 张 · ${preview.data.layout==='grid'?'多卡':'单卡'}`],['显示',`${preview.data.theme==='light'?'浅色':'深色'} · ${preview.data.brightness}%`],['打印机',`${preview.data.printers} 台`]].map(([k,v])=><div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      <p>先保存当前配置，再恢复到卡片桌面。{preview.data.background?'备份包含自定义背景。':''}已有打印机将保留，新导入的打印机需重新启用和授权。{preview.data.missing>0?`跳过未安装的 ${preview.data.missing} 张卡片。`:''}</p>
      {issue&&<p role="alert" className="inline-error">{issue}</p>}
      <div className="modal-actions"><button className="button" disabled={blocked} onClick={()=>setPreview(undefined)}>取消</button><button className="button primary" disabled={dirty} onClick={restore}>{doing==='restore'?'正在恢复…':'恢复到屏幕'}</button></div></div></Modal>}
  </div>;
}
