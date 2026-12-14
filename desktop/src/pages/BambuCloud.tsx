import {useCallback,useEffect,useRef,useState} from 'react';
import {Cloud,ExternalLink,LogOut,RefreshCw} from 'lucide-react';
import type {CloudOp,CloudView,Region} from '../../../protocol/bambu-cloud';
import {command} from '../bridge';
import {Modal,errorText} from '../ui';
import {useDesk} from '../context';

const empty:CloudView={region:null,message:'',printers:[]};
export function useBambuCloud(native:boolean,visible:boolean){
 const [data,setData]=useState(empty),[error,setError]=useState(''),[busy,setBusy]=useState(false);
 const [readError,setReadError]=useState('');
 const generation=useRef(0),reading=useRef(false),writing=useRef(false);
 const run=useCallback(async(op:CloudOp)=>{
  if(!native||writing.current||(op.action==='view'&&reading.current))return false;
  const write=op.action!=='view',g=++generation.current;
  if(write){writing.current=true;setBusy(true);}else reading.current=true;
  try{const v=await command<CloudView>('bambu_cloud',{op});if(g===generation.current){setData(v);setReadError('');if(write)setError('');}return true;}
  catch(e){if(g===generation.current)(write?setError:setReadError)(errorText(e));return false;}
  finally{if(write){writing.current=false;setBusy(false);}else reading.current=false;}
 },[native]);
 useEffect(()=>{if(!native){setData(empty);setError('');return;}if(!visible)return;
  void run({action:'view'});const i=setInterval(()=>{if(!document.hidden)void run({action:'view'});},3000);
  return()=>{clearInterval(i);generation.current++;};
 },[native,visible,run]);
 return {data:native?data:empty,busy,error:error||readError,run,clear:()=>{setError('');setReadError('');}};
}
export function CloudDialog({cloud,close,onDone}:{cloud:ReturnType<typeof useBambuCloud>;close:()=>void;onDone:()=>void}) {
 const {data,busy,error,run,clear}=cloud;
 const [region,regionSet]=useState<Region>('cn');
 const [account,setAccount]=useState(''), [code,setCode]=useState(''), [sent,setSent]=useState(false);
 const [remember,setRemember]=useState(false), [cooldown,setCooldown]=useState(0);
 const email=account.includes('@') || region==='global';
 const id=email?account.trim():account.replace(/[ ()-]/g,'').replace(/^(?:\+86|0086)/,'');
 const valid=email?/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(id):/^1[3-9]\d{9}$/.test(id);
 const recipient=email?id.replace(/^(.).*@/,'$1***@'):id.slice(0,3)+' **** '+id.slice(-4);
 useEffect(()=>{if(!cooldown)return;const t=setTimeout(()=>setCooldown(n=>n-1),1000);return()=>clearTimeout(t);},[cooldown]);
 const reset=()=>{clear();setSent(false);setCode('');};
 const send=async()=>{
  if(!valid||cooldown||busy)return;
  clear();if(await run({action:'sendCode',region,account:id})){setSent(true);setCode('');setCooldown(60);}
 };
 const submit=async()=>{
  if(!sent)return send();
  if(!busy&&valid&&/^\d{4,8}$/.test(code)&&await run({action:'login',region,account:id,code,remember})) onDone();
 };
 return <Modal title="拓竹云" className="cloud-account" onClose={()=>{if(!busy)close();}}>
 {data.region?<div className="form-body"><p>{data.region==='cn'?'中国大陆':'国际区'} · 已绑定 {data.printers.length} 台打印机</p>
 {(error||data.message)&&<div role="alert" className="inline-error">{error||data.message}</div>}
 <div className="modal-actions"><button className="button danger-text" disabled={busy} onClick={async()=>{if(await run({action:'logout'}))onDone();}}><LogOut size={15}/>退出账号</button>
 <button className="button" disabled={busy} onClick={async()=>{if(await run({action:'refresh'}))onDone();}}><RefreshCw size={15}/>刷新设备列表</button></div></div>:
 <form className="form-body" onSubmit={e=>{e.preventDefault();void submit();}}>
 {!sent?<><div className="desk-segments" role="group" aria-label="拓竹账号区域">{(['cn','global'] as const).map(r=><button type="button" disabled={busy} key={r} aria-pressed={r===region} onClick={()=>{if(region!==r){regionSet(r);setAccount('');reset();}}}>{r==='cn'?'中国大陆':'国际区'}</button>)}</div>
 <label className="field-label">{region==='cn'?'手机号或邮箱':'邮箱'}<input required disabled={busy} autoFocus maxLength={160} type={region==='cn'?'text':'email'} autoComplete="username" placeholder={region==='cn'?'11 位手机号（支持 +86）或邮箱':'拓竹账号邮箱'} value={account} onChange={e=>{reset();setAccount(e.target.value);}}/></label></>:
 <><div className="cloud-recipient" role="status"><span>{email?'邮件':'短信'}已发送至 {recipient}</span><button type="button" className="text-button" disabled={busy} onClick={reset}>更换账号</button></div>
 <label className="field-label">{email?'邮箱验证码':'短信验证码'}<input autoFocus disabled={busy} required autoComplete="one-time-code" inputMode="numeric" pattern="[0-9]{4,8}" maxLength={8} value={code} onChange={e=>{clear();setCode(e.target.value.replace(/\D/g,''));}}/></label></>}
 <label className="checkbox-label"><input type="checkbox" checked={remember} disabled={busy} onChange={e=>setRemember(e.target.checked)}/>在这台电脑上记住登录</label>
 {error&&<div role="alert" className="inline-error">{error}</div>}
 <div className="modal-actions">{sent&&<button type="button" className="text-button" disabled={busy||!!cooldown} onClick={send}>{cooldown?cooldown+' 秒后重发':'重新发送'}</button>}
 <button className="button primary" disabled={busy||!valid||(sent?code.length<4:!!cooldown)}><Cloud size={16}/>{busy?(sent?'正在验证':'正在发送'):sent?'登录并加载打印机':cooldown?cooldown+' 秒后重发':email?'获取邮箱验证码':account?'获取短信验证码':'获取验证码'}</button></div></form>}
 </Modal>;
}
export function OfficialControls(){const {notify}=useDesk();return <button className="button" onClick={async()=>{try{const name=await command<string>('open_bambu_control');notify('已启动 '+name+'，请在设备页选择打印机。');}catch(e){notify(errorText(e),'error');}}}><ExternalLink size={15}/>打开拓竹官方应用</button>}
