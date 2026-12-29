import {useMemo,useState} from 'react';
import {Moon,Sun} from 'lucide-react';
import type {PackageReview} from '../CardPackageReview';
import {useDesk} from '../context';
import Scene from '../Scene';
import {decode} from './compiler';
import {draw} from './render';
import {example} from './example';
import type {Surface} from './model';

export default function PackagePreview({info}:{info:PackageReview}){
  const {app,deviceSettings}=useDesk();
  const [surface,show]=useState<Surface>('preview'),[light,day]=useState(deviceSettings.theme==='light');
  const doc=useMemo(()=>{
    if(!info.studio)return null;
    try{return decode({manifest:info.manifest,source:info.studio.source,modules:info.studio.modules});}
    catch{return null;}
  },[info]);
  if(!doc)return <p className="field-help">设计稿与脚本不一致，无法预览。</p>;
  const scene=draw(doc,surface,example(app.data),light,deviceSettings.timeZone);
  return <div className="package-preview">
    <div className="package-preview-head">
      <div role="group" className="desk-segments" aria-label="卡包预览">
        <button aria-pressed={surface==='preview'} onClick={()=>show('preview')}>桌面小卡</button>
        <button aria-pressed={surface==='detail'} onClick={()=>show('detail')}>详情页</button>
      </div>
      <span>示例数据</span>
      {doc.theme==='system'&&<button className="icon-button" aria-label="切换卡包预览明暗" onClick={()=>day(!light)}>{light?<Moon size={16}/>:<Sun size={16}/>}</button>}
    </div>
    <div className="package-preview-stage"><Scene scene={scene} label={surface==='preview'?'安装前小卡预览':'安装前详情预览'}/></div>
  </div>;
}
