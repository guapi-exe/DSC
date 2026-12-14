import PageActions from '../PageActions';
import { useState } from 'react';
import { ArrowDown, ArrowUp, Download, FileCode2, MoreHorizontal, Plus, Search, Settings2, Trash2, Upload, X } from 'lucide-react';
import { useDesk } from '../context';
import { orderedCards } from '../DevicePreview';
import type { InstalledCard } from '../types';
import CardThumbnail from "../CardThumbnail";
import { Empty, Modal, Toggle } from '../ui';

const categories = [{ id: 'all', label: '全部' }, { id: 'utility', label: '工具' }, { id: 'ai', label: 'AI' }, { id: 'finance', label: '行情' }, { id: 'custom', label: '自定义' }];

export default function CardLibrary() {
  const { app, deviceSettings, update, busy, saveSettings, navigate, configureCard, editCard, importCard, exportCard } = useDesk();
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState('all');
  const [deleting, setDeleting] = useState<InstalledCard | null>(null);
  const ordered = orderedCards(app);
  const cards = ordered.filter(card => !card.builtin || card.manifest.category !== 'audio');
  const filtered = cards.filter(card => (category === 'all' || (category === 'custom' ? !card.builtin : card.manifest.category === category)) && `${card.manifest.name} ${card.manifest.description} ${card.manifest.id}`.toLocaleLowerCase().includes(query.toLocaleLowerCase()));
  const move = async (id: string, delta: number) => {
    const neighbour = cards[cards.findIndex(card => card.manifest.id === id) + delta];
    if (!neighbour) return;
    const ids = ordered.map(card => card.manifest.id);
    const from = ids.indexOf(id), to = ids.indexOf(neighbour.manifest.id);
    [ids[from], ids[to]] = [ids[to], ids[from]];
    await saveSettings({ cardOrder: ids }, '顺序已保存到本机，需同步到设备。');
  };
  return <div className="cards-page">
    <div className="library-controls"><div className="search-field"><Search size={16} /><input aria-label="搜索卡片" placeholder="搜索卡片名称或 ID" value={query} onChange={e => setQuery(e.target.value)} />{query && <button aria-label="清空搜索" onClick={() => setQuery('')}><X size={14} /></button>}</div><PageActions><button className="button" onClick={() => void importCard()}><Download size={15} />导入</button><button className="button primary" onClick={() => editCard()}><Plus size={15} />创建卡片</button></PageActions>
      <div className="tab-row" role="group" aria-label="卡片分类">{categories.filter(item=>item.id!=='finance'||cards.some(c=>c.manifest.category==='finance')).map(item => <button aria-pressed={category === item.id} className={category === item.id ? 'active' : ''} key={item.id} onClick={() => setCategory(item.id)}>{item.label}{item.id === 'all' && <span>{cards.length}</span>}</button>)}</div></div>
    <section className={filtered.length ? undefined : "panel"} aria-label="卡片库">{!filtered.length ? <Empty icon={Search} title="没有匹配的卡片" description="调整搜索词或分类。" action={<button className="button" onClick={() => { setQuery(''); setCategory('all'); }}>清除筛选</button>} /> : <div className="desk-library">{filtered.map(card=><article key={card.manifest.id}>
      <CardThumbnail theme={deviceSettings.theme} id={card.manifest.id} name={card.manifest.name} width={app.device.width} height={app.device.height} revision={JSON.stringify([card.settings,card.manifest.version,app.settings.timeZone])}/>
      <div className="desk-library-identity"><h2>{card.manifest.name}</h2><p>{card.manifest.description}</p><small>{card.builtin?'内置卡片':'自定义卡片'}{app.settings.activeCardId===card.manifest.id&&card.enabled?' · 当前显示':''}</small>{card.lastError&&<small className="danger-text">{card.lastError}</small>}</div><div className="desk-library-controls"><Toggle label={`${card.enabled ? '停用' : '启用'}${card.manifest.name}`} checked={card.enabled} disabled={busy} onChange={enabled => void update('set_card_enabled', { id: card.manifest.id, enabled }, '卡片状态已保存到本机，需同步到设备。')} /></div>
      <div className="table-actions"><button className="button button-small" aria-label={`上移${card.manifest.name}`} disabled={busy || cards.indexOf(card) === 0} onClick={() => void move(card.manifest.id, -1)} title="上移"><ArrowUp size={14} /></button><button className="button button-small" aria-label={`下移${card.manifest.name}`} disabled={busy || cards.indexOf(card) === cards.length - 1} onClick={() => void move(card.manifest.id, 1)} title="下移"><ArrowDown size={14} /></button><button className="icon-button" title="卡片设置" aria-label={`配置${card.manifest.name}`} onClick={() => card.manifest.id==='notes'?navigate('notes'):configureCard(card)}><Settings2 size={16} /></button><button className="icon-button" title="编辑代码" aria-label={`编辑${card.manifest.name}`} onClick={() => editCard(card)}><FileCode2 size={16} /></button><details className="desk-library-more" onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node|null))e.currentTarget.open=false;}} onKeyDown={e=>{if(e.key==='Escape'){e.currentTarget.open=false;e.currentTarget.querySelector('summary')?.focus();}}}><summary aria-label={card.manifest.name+'更多操作'} title="更多操作"><MoreHorizontal size={17}/></summary><div onClick={e=>e.currentTarget.closest('details')?.removeAttribute('open')}><button className="icon-button" title="导出" aria-label={`导出${card.manifest.name}`} onClick={() => void exportCard(card.manifest.id)}><Upload size={15}/>导出卡片</button>{!card.builtin && <button className="icon-button danger-text" title="删除" aria-label={`删除${card.manifest.name}`} onClick={() => setDeleting(card)}><Trash2 size={15}/>删除卡片</button>}</div></details></div>
    </article>)}</div>}</section>
    {deleting && <Modal title={`删除“${deleting.manifest.name}”？`} subtitle="删除本机自定义卡片，下次同步时更新设备。" onClose={() => setDeleting(null)}><div className="form-body"><p className="muted">需要保留源码时，请先导出卡片包。</p><div className="modal-actions"><button className="button" onClick={() => void exportCard(deleting.manifest.id)}>先导出</button><button className="button" onClick={() => setDeleting(null)}>取消</button><button className="button danger-button" disabled={busy} onClick={async () => { if (await update('remove_custom_card', { id: deleting.manifest.id }, '卡片已从本机删除，需同步到设备。')) setDeleting(null); }}>删除卡片</button></div></div></Modal>}
  </div>;
}
