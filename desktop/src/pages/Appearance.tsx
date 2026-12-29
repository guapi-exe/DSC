import {useEffect,useRef,useState,type CSSProperties} from 'react';
import {ChevronRight,ImagePlus,RotateCcw,X} from 'lucide-react';
import {command,desktopRuntime} from '../bridge';
import {useDesk} from '../context';
import type {ScreenAppearance} from '../types';
import {defaultAppearance,homePalette,palettes,prepareWallpaper} from '../screenSkin';
import './appearance.css';

const motions=[['fluid','流畅'],['quick','轻快'],['reduced','减少动效']] as const;
const radii=[[10,'小'],[20,'中'],[30,'大']] as const;
type ImageData={id:string;jpeg?:string};
let last:{device:string;image:ImageData}|undefined;

export default function Appearance(){
  const {app,deviceSettings:s,editDeviceSettings,notify,busy}=useDesk();
  const device=app.device.id,local=!desktopRuntime||app.demoMode;
  const supported=local||app.device.capabilities.includes('display.appearance');
  const [open,setOpen]=useState(false),[saving,setSaving]=useState(false);
  const input=useRef<HTMLInputElement>(null),alive=useRef(false);
  const [photo,setPhoto]=useState<ImageData|undefined>(()=>last?.device===device?last.image:undefined);
  const a={...defaultAppearance,...s.appearance};
  const latest=useRef({a,editDeviceSettings});latest.current={a,editDeviceSettings};
  const paint=homePalette(s.theme==='light',a);
  const image=a.wallpaper===photo?.id?photo.jpeg:undefined;
  const active=palettes.find(p=>p.accent===a.accent&&p.tint===a.tint);
  const canUpload=local||supported&&app.device.connected;
  const patch=(next:Partial<ScreenAppearance>)=>latest.current.editDeviceSettings({appearance:{...latest.current.a,...next}});
  useEffect(()=>{alive.current=true;return ()=>{alive.current=false;};},[]);
  useEffect(()=>{
    if(!open||!canUpload||!a.wallpaper||image||local||saving)return;
    let stale=false;
    void command<ImageData>('device_wallpaper',{deviceId:device,jpeg:null}).then(value=>{
      if(!stale&&value.id===a.wallpaper&&value.jpeg){last={device,image:value};setPhoto(value);}
    }).catch(()=>{if(!stale)notify('背景预览暂时不可用，可重新选择图片','info');});
    return ()=>{stale=true;};
  },[open,canUpload,local,a.wallpaper,device,image,saving]);
  async function upload(file:File){
    if(!canUpload||saving)return;
    setSaving(true);
    try{
      const jpeg=await prepareWallpaper(file);if(!alive.current)return;
      const {id}=local?{id:'demo-'+Date.now()}:await command<ImageData>('device_wallpaper',{deviceId:device,jpeg});
      if(!alive.current)return;
      const picture={id,jpeg};last={device,image:picture};setPhoto(picture);patch({wallpaper:id});
    }catch(e){if(alive.current)notify(e instanceof Error?e.message:String(e),'error');}
    finally{if(alive.current)setSaving(false);}
  }
  function clear(reset=false){last=undefined;setPhoto(undefined);patch(reset?defaultAppearance:{wallpaper:''});}
  const style={'--wp-ink':paint.ink,'--wp-page':paint.page,'--wp-tile':paint.paper,'--wp-accent':paint.focus,'--wp-dock':paint.dock,'--wp-r':a.radius+'px'} as CSSProperties;
  return <details className="skin-edit" onToggle={e=>setOpen(e.currentTarget.open)}>
    <summary data-setting="主页个性化">主页个性化<span><i style={{background:paint.focus}}/>{supported?(active?.name??'自定')+(a.wallpaper?' · 图片':''):'请更新屏幕固件'}<ChevronRight size={16}/></span></summary>
    {supported?<div className="skin-layout">
      <div className="skin-sample" style={style} aria-label="主页色彩预览">
        {image&&<img alt="" src={'data:image/jpeg;base64,'+image} style={{opacity:1-a.shade/100}}/>}
        <header><b>DSC</b><span>09:41</span></header>
        <div className="skin-tiles"><div><b>09:41</b><span>时钟</span></div><div><span>CPU</span><b>24%</b><i/></div></div>
        <div className="skin-dots"><i/><i/><i/></div><footer>{['模式','副屏','网络','亮度','声音','屏保','设置'].map(v=><span key={v}>{v}</span>)}</footer>
      </div>
      <fieldset disabled={busy||saving}>
        <div className="skin-options" role="group" aria-label="配色预设">
          {palettes.map(p=><button key={p.name} type="button" title={p.name} aria-pressed={p===active} onClick={()=>patch({accent:p.accent,tint:p.tint})}><i style={{background:p.accent||paint.ink}}/>{p.name}</button>)}
        </div>
        <div className="skin-row skin-colours">{(['accent','tint'] as const).map((k,i)=><label key={k}><input type="color" value={a[k]||(i?paint.page:paint.focus)} onChange={e=>patch({[k]:e.target.value})}/>{i?'背景色调':'强调色'}</label>)}
          <button className="skin-link" type="button" onClick={()=>clear(true)}><RotateCcw size={14}/>恢复默认</button></div>
        <div className="skin-row"><span>圆角</span><div className="desk-segments" role="group" aria-label="卡片圆角">{radii.map(([r,t])=><button key={r} type="button" aria-pressed={a.radius===r} onClick={()=>patch({radius:r})}>{t}</button>)}</div></div>
        <div className="skin-row"><span>切换动画</span><div className="desk-segments" role="group" aria-label="切换动画">{motions.map(([motion,t])=><button key={motion} type="button" aria-pressed={a.motion===motion} onClick={()=>patch({motion})}>{t}</button>)}</div></div>
        <div className="skin-row"><span>背景图片</span><div className="skin-actions">
          <input hidden ref={input} type="file" accept="image/jpeg,image/png,image/webp" onChange={e=>{const file=e.target.files?.[0];e.target.value='';if(file)void upload(file);}}/>
          {a.wallpaper&&<button className="skin-link" type="button" onClick={()=>clear()}><X size={15}/>移除</button>}
          <button className="skin-link" type="button" disabled={!canUpload} onClick={()=>input.current?.click()}><ImagePlus size={16}/>{saving?'正在处理…':!canUpload?'连接后可选择':a.wallpaper?'更换图片':'选择图片'}</button></div>
        </div>
        {a.wallpaper&&<label className="skin-row"><span>背景遮罩</span><input type="range" min="0" max="100" value={a.shade} onChange={e=>patch({shade:Number(e.target.value)})}/><output>{a.shade}%</output></label>}
      </fieldset>
    </div>:<p>更新屏幕固件后即可选择配色、背景图片和动画。</p>}
  </details>;
}
