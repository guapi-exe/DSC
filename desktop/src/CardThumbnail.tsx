import {useEffect,useRef,useState} from 'react';
import {command} from './bridge';
import {useWindowVisible} from './visibility';
import type {CardScene,InstalledCard} from './types';
import Scene from './Scene';
import {errorText} from './ui';

export default function CardThumbnail({card,revision,width,height,surface,theme}:{theme:'dark'|'light';surface?:'preview';card:InstalledCard;revision:string;width:number;height:number}){
  const {id,name}=card.manifest;
  const target=useRef<HTMLDivElement>(null),[onScreen,setOnScreen]=useState(false);
  const [scene,setScene]=useState<CardScene|null>(null),[error,setError]=useState('');
  const visible=useWindowVisible();
  useEffect(()=>{if(!target.current)return;const observer=new IntersectionObserver(([entry])=>setOnScreen(entry.isIntersecting));observer.observe(target.current);return()=>observer.disconnect();},[]);
  const cache=useRef('');
  useEffect(()=>{const key=JSON.stringify([id,revision,width,height,surface,theme]);if(!visible||!onScreen||cache.current===key)return;
    let active=true;void command<CardScene>('render_card_preview',{id,width,height,surface,theme}).then(value=>{if(active){cache.current=key;setScene(value);setError('');}},e=>{if(active){setError(errorText(e));setScene(null);}});
    return()=>{active=false;};
  },[id,revision,width,height,visible,onScreen,surface,theme]);
  return <div className="card-thumbnail" ref={target}>{scene?<Scene card={card} scene={scene} label={name+'缩略预览'}/>:<span>{error?'预览失败：'+error:'正在读取卡片预览…'}</span>}</div>;
}
