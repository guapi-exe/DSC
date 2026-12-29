import {memo,useEffect,useId,useState} from 'react';
import {command} from './bridge';

// Share in-flight reads as well as decoded responses across the live screen and thumbnails.
const photos=new Map<string,Promise<string>>();
function keep(key:string,value:Promise<string>){
 photos.delete(key);photos.set(key,value);
 if(photos.size>16)photos.delete(photos.keys().next().value!);
 return value;
}
export function rememberPhoto(owner:string,digest:string,jpeg:string){
 keep(owner+':'+digest,Promise.resolve(jpeg));
}
export function readPhoto(owner:string,digest:string){
 if(!/^[a-zA-Z0-9_.-]{1,128}$/.test(owner)||!/^[a-f0-9]{64}$/.test(digest))return Promise.reject(new Error('背景图片标识无效'));
 const key=owner+':'+digest,existing=photos.get(key);
 if(existing)return keep(key,existing);
 const value=command<{id:string;jpeg?:string}>('card_wallpaper',{id:owner,digest,jpeg:null}).then(photo=>{
  if(photo.id!==digest||!photo.jpeg)throw new Error('未找到背景图片，请重新选择。');
  return photo.jpeg;
 });
 value.catch(()=>{if(photos.get(key)===value)photos.delete(key);});
 return keep(key,value);
}

type Props={owner:string;digest:string;shade:number;width:number;height:number;x?:number;y?:number;radius?:number;opacity?:number;jpeg?:string};
export const CardPhoto=memo(function CardPhoto({owner,digest,shade,width,height,x=0,y=0,radius=0,opacity=1,jpeg}:Props){
 const clip=useId();
 const [loaded,setLoaded]=useState<{owner:string;digest:string;data:string}>();
 useEffect(()=>{
  if(jpeg)return;
  let active=true;
  void readPhoto(owner,digest).then(data=>{if(active)setLoaded({owner,digest,data});},()=>{});
  return ()=>{active=false;};
 },[owner,digest,jpeg]);
 const data=jpeg||(loaded?.owner===owner&&loaded.digest===digest?loaded.data:undefined);
 if(!data)return null;
 const mask=Number.isFinite(shade)?Math.min(90,Math.max(30,shade)):64;
 return <g pointerEvents="none" opacity={opacity*(1-mask/100)}>
  {radius>0&&<clipPath id={clip}><rect x={x} y={y} width={width} height={height} rx={radius}/></clipPath>}
  <image x={x} y={y} width={width} height={height} clipPath={radius>0?`url(#${clip})`:undefined} preserveAspectRatio="xMidYMid slice" href={'data:image/jpeg;base64,'+data}/>
 </g>;
});
