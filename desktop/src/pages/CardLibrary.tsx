import {useState} from 'react';
import {ArrowDown,ArrowUp,FileCode2,Info,LayoutGrid,MoreHorizontal,PackagePlus,PenLine,Plus,Search,Settings2,Trash2,Upload,X} from 'lucide-react';
import {useDesk} from '../context';
import {orderedCards} from '../DevicePreview';
import {LayoutEditor} from '../HomeLayout';
import {desktopRuntime} from '../bridge';
import {AccessList} from '../CardPackageReview';
import {Empty,Modal,Toggle} from '../ui';
import {useReflow} from '../motion';
import PageActions from '../PageActions';
import CardThumbnail from '../CardThumbnail';
import type {InstalledCard} from '../types';

const filterNames={all:'全部',enabled:'已启用',disabled:'已停用',custom:'自定义',error:'异常'};
type Filter=keyof typeof filterNames;
const madeInStudio=(c:InstalledCard)=>!c.builtin&&(c.source?.includes('-- DSC-STUDIO:1 ')||(!c.source&&c.manifest.author==='DSC Studio'));
export default function CardLibrary(){
  const {app,orientation,deviceSettings:d,editDeviceSettings,update,busy,configureCard,editStudio,editCard,importCard,exportCard}=useDesk();
  const [query,search]=useState(''),[filter,choose]=useState<Filter>('all'),[category,setCategory]=useState('all');
  const [deleting,remove]=useState<InstalledCard|null>(null),[inspecting,inspect]=useState(''),[layout,arrange]=useState(false);
  const cards=orderedCards({...app,settings:d});
  const enabled=cards.filter(c=>c.enabled),grid=d.layout==='grid',info=cards.find(c=>c.manifest.id===inspecting);
  const angle=orientation?(orientation.automatic?orientation.degrees:orientation.locked):d.rotation;
  const categoryNames={utility:'工具',ai:'AI',custom:'自定义',finance:'行情',audio:'音频'};
  const groups=Array.from(new Set(cards.map(c=>c.manifest.category)));
  const matches=(c:InstalledCard,f:Filter)=>f==='all'||(f==='enabled'?c.enabled:f==='disabled'?!c.enabled:f==='custom'?!c.builtin:!!c.lastError);
  const subset=cards.filter(({manifest:m})=>(category==='all'||category===m.category)&&[m.name,m.id,m.author,m.description].some(t=>t.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())));
  const list=subset.filter(c=>matches(c,filter));
  const ref=useReflow<HTMLDivElement>(list.map(c=>c.manifest.id).join(','),d.appearance?.motion);
  function move(id:string,delta:number){
    const neighbour=list[list.findIndex(c=>c.manifest.id===id)+delta];
    if(!neighbour)return;
    const ids=cards.map(c=>c.manifest.id),from=ids.indexOf(id),to=ids.indexOf(neighbour.manifest.id);
    [ids[from],ids[to]]=[ids[to],ids[from]];
    editDeviceSettings({cardOrder:ids});
  }
  const thumbnail=(c:InstalledCard)=><CardThumbnail theme={d.theme} card={c}
    surface={c.manifest.surfaces?.includes('preview')?'preview':undefined} width={548} height={322}
    revision={JSON.stringify([c.settings,c.manifest.version,d.timeZone,c.builtin?'':c.source])}/>;
  function clear(){search('');setCategory('all');choose('all');}
  return <div className="card-manager">
    <PageActions>
      {desktopRuntime&&<button className="button" onClick={()=>void importCard()} disabled={busy}><PackagePlus size={16}/>导入卡包</button>}
      <button className="button primary" onClick={()=>editStudio()}><Plus size={16}/>创建卡片</button>
    </PageActions>
    <div className="cm-tools">
      <div className="cm-filters" role="group" aria-label="卡片状态">
        {(Object.keys(filterNames) as Filter[]).map(k=>{
          const count=subset.filter(c=>matches(c,k)).length;
          if(k==='error'&&!count&&filter!==k)return null;
          return <button key={k} aria-pressed={filter===k} onClick={()=>choose(k)}>{filterNames[k]}<span>{count}</span></button>;
        })}
      </div>
      <div className="cm-right">
        <div className="cm-search"><Search size={15}/><input aria-label="搜索卡片" placeholder="搜索卡片" value={query} onChange={e=>search(e.target.value)}/>{query&&<button aria-label="清空搜索" onClick={()=>search('')}><X size={14}/></button>}</div>
        <select aria-label="卡片分类" value={category} onChange={e=>setCategory(e.target.value)}><option value="all">所有分类</option>{groups.map(k=><option value={k} key={k}>{categoryNames[k]}</option>)}</select>
        <button className="button" disabled={busy||!enabled.length} onClick={()=>arrange(true)}><LayoutGrid size={16}/>桌面布局</button>
      </div>
    </div>
    {!list.length&&<Empty icon={Search} title="没有匹配的卡片" description="请调整搜索词或筛选条件。" action={<button className="button" onClick={clear}>清除筛选</button>}/>}
    <div className="cm-cards" ref={ref}>{list.map((c,i)=>{
      const m=c.manifest,designed=madeInStudio(c),onScreen=c.enabled&&d.activeCardId===m.id;
      return <article key={m.id} data-motion-key={m.id} data-card-id={m.id} data-enabled={c.enabled}>
        <button className="cm-tile" aria-label={'查看'+m.name} onClick={()=>inspect(m.id)}>{thumbnail(c)}</button>
        <div className="cm-id">
          <div><h2 title={m.name}>{m.name}</h2>{onScreen&&<span className="cm-now">当前显示</span>}{c.lastError&&<span className="danger-text">异常</span>}</div>
          <p title={c.lastError||m.description} className={c.lastError?'danger-text':''}>{c.lastError||m.description}</p>
          <small>{c.builtin?'内置':designed?'DSC Studio':m.author||'自定义'} · v{m.version}</small>
        </div>
        <div className="cm-buttons">
          {!grid&&<div className="cm-reorder">
            <button className="icon-button" aria-label={'上移'+m.name} title="上移" disabled={busy||!i} onClick={()=>move(m.id,-1)}><ArrowUp size={15}/></button>
            <button className="icon-button" aria-label={'下移'+m.name} title="下移" disabled={busy||i===list.length-1} onClick={()=>move(m.id,1)}><ArrowDown size={15}/></button>
          </div>}
          {designed?<button className="button button-small" onClick={()=>editStudio(c)}><PenLine size={15}/>编辑设计</button>:
            <button className="button button-small" aria-label={'配置'+m.name} onClick={()=>configureCard(c)}><Settings2 size={15}/>{c.builtin&&['github','servers','smart-home'].includes(m.id)?'连接设置':'设置'}</button>}
          <details className="cm-more" onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node|null))e.currentTarget.open=false;}}
            onKeyDown={e=>{if(e.key==='Escape'){e.currentTarget.open=false;e.currentTarget.querySelector('summary')?.focus();}}}>
            <summary aria-label={m.name+'更多操作'} title="更多操作"><MoreHorizontal size={17}/></summary>
            <div onClick={e=>e.currentTarget.closest('details')?.removeAttribute('open')}>
              {designed&&<button onClick={()=>configureCard(c)}><Settings2/>卡片设置</button>}
              <button onClick={()=>inspect(m.id)}><Info/>卡片信息</button>
              <button aria-label={'编辑'+m.name} onClick={()=>editCard(c)}><FileCode2/>{c.builtin?'复制为源码':'编辑代码'}</button>
              {desktopRuntime&&<button aria-label={'导出'+m.name} onClick={()=>void exportCard(m.id)}><Upload/>导出卡包</button>}
              {!c.builtin&&<button className="danger-text" aria-label={'卸载'+m.name} onClick={()=>remove(c)}><Trash2/>卸载卡片</button>}
            </div>
          </details>
          <Toggle label={(c.enabled?'停用':'启用')+m.name} checked={c.enabled} disabled={busy||(c.enabled&&enabled.length<2)} onChange={value=>void update('set_card_enabled',{id:m.id,enabled:value},(value?'已启用':'已停用')+m.name+'。同步后在屏幕上生效。')}/>
        </div>
      </article>;
    })}</div>
    {info&&<Modal title={info.manifest.name} subtitle={info.manifest.description} onClose={()=>inspect('')} className="cm-info">
      <div className="form-body">
        <div className="cm-preview">{thumbnail(info)}</div>
        <dl><dt>来源</dt><dd>{info.builtin?'内置卡片':info.manifest.author||'自定义'}</dd><dt>版本</dt><dd>v{info.manifest.version}</dd>
          <dt>标识</dt><dd>{info.manifest.id}</dd><dt>视图</dt><dd>{info.manifest.surfaces?.includes('preview')?'桌面小卡、详情页':'单视图'}</dd></dl>
        <div><strong>数据权限</strong><AccessList list={info.manifest.permissions}/></div>
        <div className="modal-actions">{desktopRuntime&&<button className="button" onClick={()=>void exportCard(info.manifest.id)}>导出卡包</button>}
          <button className="button" onClick={()=>{inspect('');editCard(info);}}>查看代码</button>
          <button className="button primary" onClick={()=>{inspect('');if(madeInStudio(info))editStudio(info);else configureCard(info);}}>{madeInStudio(info)?'编辑设计':'卡片设置'}</button></div>
      </div>
    </Modal>}
    {deleting&&<Modal title={'卸载“'+deleting.manifest.name+'”？'} subtitle="将从本机移除。下次同步时会从实体屏移除。" onClose={()=>remove(null)}>
      <div className="form-body"><div className="modal-actions">
        {desktopRuntime&&<button className="button" onClick={()=>void exportCard(deleting.manifest.id)}>先导出</button>}
        <button className="button" onClick={()=>remove(null)}>取消</button>
        <button className="button danger-button" disabled={busy} onClick={async()=>{
          if(await update('remove_custom_card',{id:deleting.manifest.id},'已卸载卡片，需同步到设备。')){remove(null);if(list.length===1)clear();}
        }}>确定卸载</button>
      </div></div>
    </Modal>}
    {layout&&<LayoutEditor cards={enabled} all={cards} settings={d} portrait={angle===90||angle===270} close={()=>arrange(false)} apply={editDeviceSettings}/>}
  </div>;
}
