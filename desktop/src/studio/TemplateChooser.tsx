import {useMemo,useState} from 'react';
import {Activity,ChartColumn,Clock,FilePlus2,Moon,Sun,ArrowRight} from 'lucide-react';
import Scene from '../Scene';
import {design,templates,type Template} from './templates';
import {example} from './example';
import {draw} from './render';
import {actionState,type StudioState} from './data';
import type {DataSnapshot} from '../types';
import type {Surface} from './model';

const library=[
  {key:'pulse',icon:Activity,hint:'性能、温度与存储'},
  {key:'shift',icon:Clock,hint:'周历、月历与计数'},
  {key:'usage',icon:ChartColumn,hint:'Token 构成与年度活动'},
  {key:'blank',icon:FilePlus2,hint:'从空白开始'},
] as const;

export default function Templates({data,zone,light,create,time}:{data:DataSnapshot;zone:string;light:boolean;create:(key:Template,surface:Surface,light:boolean)=>void;time:Date}){
  const [key,select]=useState<Template>('pulse'),[surface,change]=useState<Surface>('preview');
  const [day,invert]=useState(light),[state,update]=useState<StudioState>({});
  const item=useMemo(()=>design(key),[key]),demo=useMemo(()=>example(data),[data]);
  const detail=surface==='detail';
  const act=(id:string)=>{
    if(id==='back')change('preview');else update(previous=>actionState(item.detail,previous,id));
  };
  const scene=useMemo(()=>key==='blank'?null:draw(item,surface,demo,day,zone,state,time),[item,surface,demo,day,zone,state,time,key]);
  return <div className="studio-templates">
    <div className="studio-template-list" role="group" aria-label="卡片模板">
      {library.map(({key:id,icon:Icon,hint})=><button key={id} aria-label={templates[id]} aria-pressed={id===key}
        onClick={()=>{if(id!==key){update({});select(id);}}}>
        <Icon size={19}/><span>{templates[id]}<small>{hint}</small></span>
      </button>)}
    </div>
    <div className="studio-template-inspector">
      <div className="studio-template-controls">
        <div role="group" className="studio-segments" aria-label="模板预览">
          <button aria-pressed={!detail} onClick={()=>change('preview')}>桌面小卡</button>
          <button aria-pressed={detail} onClick={()=>change('detail')}>详情页</button>
        </div>
        <span>{scene?'示例数据':detail?'1024 × 768':'548 × 322'}</span>
        <button className="icon-button" aria-label={day?'切换深色预览':'切换浅色预览'} onClick={()=>invert(!day)}>{day?<Moon size={16}/>:<Sun size={16}/>}</button>
      </div>
      <div className="studio-template-stage">
        <div key={key+'-'+surface} className={'studio-template-sample '+(detail?'is-detail ':'')+(day?'is-day':'is-night')}>
          {scene?(detail?<Scene label="试用模板详情" scene={scene} onAction={act}/>:
            <button aria-label="查看模板详情" className="studio-template-open" onClick={()=>change('detail')}><Scene label="模板小卡" scene={scene}/></button>):<FilePlus2 aria-hidden size={34}/>}
        </div>
      </div>
    </div>
    <button className="button primary studio-template-create" onClick={()=>create(key,surface,day)}>{key==='blank'?'新建空白卡片':'使用'+templates[key]}<ArrowRight size={16}/></button>
  </div>;
}
