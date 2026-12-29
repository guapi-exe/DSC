import {useEffect,useRef,useState} from 'react';
import {ImagePlus,Moon,Sun,Trash2} from 'lucide-react';
import {command,desktopRuntime} from './bridge';
import {useDesk} from './context';
import {prepareWallpaper} from './screenSkin';
import Scene from './Scene';
import {readPhoto,rememberPhoto} from './CardPhoto';
import type {CardScene,InstalledCard} from './types';
import {errorText} from './ui';

type Photo={id:string;jpeg?:string};
type Props={
 card:InstalledCard;prefs:Record<string,unknown>;change:(key:string,value:unknown)=>void;
 pending:boolean;setPending:(busy:boolean)=>void;
};

export function CardDraftPreview({card,prefs,change,pending,setPending}:Props){
 const {deviceSettings,app}=useDesk();
 const {id,name,settings,surfaces}=card.manifest;
 const background=card.builtin&&settings.find(s=>s.key==='dscBackground'&&s.type==='string');
 const mask=settings.find(s=>s.key==='dscShade'&&s.type==='number');
 const digest=background?String(prefs.dscBackground??''):'';
 const shade=Number(prefs.dscShade??64);
 const [theme,setTheme]=useState(deviceSettings.theme);
 const [surface,setSurface]=useState<'preview'|'detail'>(surfaces?.includes('preview')?'preview':'detail');
 const [result,draw]=useState<{surface:string;scene?:CardScene;error?:string}>();
 const [photo,setPhoto]=useState<Photo>();
 const [problem,warn]=useState('');const input=useRef<HTMLInputElement>(null);
 const jpeg=digest&&digest===photo?.id?photo.jpeg:undefined;
 const small=surface==='preview';const width=small?548:1024,height=small?322:768;
 // Preserve the last rendered frame until the new surface is ready.
 const scene=result?.scene;
 useEffect(()=>{
  let active=true;
  const timer=window.setTimeout(()=>{
   void command<CardScene>('render_card_preview',{id,width,height,surface,theme,draftSettings:prefs}).then(
    scene=>{if(active)draw({surface,scene});},error=>{if(active)draw({surface,error:errorText(error)});});
  },100);
  return ()=>{active=false;window.clearTimeout(timer);};
 },[id,width,height,surface,theme,prefs]);
 useEffect(()=>{
  warn('');
  if(!digest||jpeg)return;
  let current=true;
  void readPhoto(id,digest).then(jpeg=>{
   if(current)setPhoto({id:digest,jpeg});
  }).catch(e=>{if(current)warn(errorText(e));});
  return ()=>{current=false;};
 },[id,digest,jpeg]);
 async function upload(file:File){
  setPending(true);warn('');
  try{
   const jpeg=await prepareWallpaper(file);
   const value=await command<Photo>('card_wallpaper',{id,jpeg,digest:null});
   rememberPhoto(id,value.id,jpeg);setPhoto({id:value.id,jpeg});change('dscBackground',value.id);
  }catch(e){warn(errorText(e));}finally{setPending(false);}
 }
 const ThemeIcon=theme==='light'?Moon:Sun;
 const toggleTheme=theme==='light'?'预览深色':'预览浅色';
 return <aside className="cp-preview" aria-label="卡片预览">
  <div className="cp-preview-head">
   <strong>{desktopRuntime&&!app.demoMode?'本机预览':'示例预览'}</strong>
   {surfaces?.includes('preview')&&surfaces.includes('detail')&&<div className="segmented cp-density" role="group" aria-label="预览界面">
    <button aria-pressed={small} onClick={()=>setSurface('preview')}>小卡</button>
    <button aria-pressed={!small} onClick={()=>setSurface('detail')}>详情</button>
   </div>}
   <button className="icon-button" aria-label={toggleTheme} title={toggleTheme} onClick={()=>setTheme(theme==='light'?'dark':'light')}><ThemeIcon size={17}/></button>
  </div>
  <div className="cp-draft-scene" aria-busy={result?.surface!==surface} style={{aspectRatio:scene?`${scene.width}/${scene.height}`:`${width}/${height}`,background:scene?.background}}>
   {scene?<Scene scene={scene} photo={jpeg?{owner:id,digest,shade,jpeg}:undefined} label={name+'设置预览'}/>:<span role="status">{result?.error||'正在预览…'}</span>}
  </div>
  {background&&<>
   <div className="cp-picture-row"><span>卡片背景</span>
    <input ref={input} type="file" hidden accept="image/jpeg,image/png,image/webp" onChange={e=>{
     const file=e.currentTarget.files?.[0];e.currentTarget.value='';if(file)void upload(file);
    }}/>
    {digest&&<button className="icon-button" aria-label="移除背景图" title="移除背景图" disabled={pending} onClick={()=>{change('dscBackground','');setPhoto(undefined);}}><Trash2 size={16}/></button>}
    <button className="button button-small" disabled={pending} onClick={()=>input.current?.click()}><ImagePlus size={15}/>{pending?'正在处理…':digest?'更换图片':'选择图片'}</button>
   </div>
   {digest&&mask&&<label className="cp-picture-row"><span>{mask.label}</span><input type="range" min={mask.min??30} max={mask.max??90} value={shade} onChange={e=>change(mask.key,e.currentTarget.valueAsNumber)}/><output>{shade}%</output></label>}
   {problem&&<p role="alert" className="cp-picture-error">{problem}</p>}
  </>}
 </aside>;
}
