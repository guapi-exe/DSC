import { useEffect, useRef, useState } from 'react';
import { Braces, Code2, Copy, Download, FileCode2, Info, LoaderCircle, Play, Plus, Save, SquareTerminal, Upload } from 'lucide-react';
import { useDesk, useDirtyGuard } from '../context';
import { command, desktopRuntime } from '../bridge';
import { customTemplate, newManifest } from '../demo';
import type { CardManifest, CardScene } from '../types';
import Scene from '../Scene';
import ChoiceMenu from './ChoiceMenu';
import CardFiles, { modulePath, type LuaFiles } from './CardFiles';
import PageActions from '../PageActions';
import {readCard,savedRevision} from '../cardRevision';
import { Empty, errorText } from '../ui';

const permissionNames = ['clock', 'clock.control', 'notes.local', 'ai.usage', 'conversations.summary', 'stocks.quote', 'audio.level', 'system.info', 'storage.state'];

function validateManifest(text: string): CardManifest {
  let parsed: Record<string, unknown>;
  try { parsed = JSON.parse(text); } catch { throw new Error('manifest.json 不是有效的 JSON，请检查逗号和引号。'); }
  if (!parsed || Array.isArray(parsed) || typeof parsed !== 'object') throw new Error('manifest.json 必须是一个对象。');
  if (parsed.schemaVersion !== 1 || parsed.entry !== 'card.lua') throw new Error('schemaVersion 必须是 1，entry 必须是 card.lua。');
  if (typeof parsed.id !== 'string' || !/^[a-z][a-z0-9-]{1,47}$/.test(parsed.id)) throw new Error('卡片 ID 需要 2～48 位小写字母、数字或短横线，并以字母开头。');
  for (const [name, max] of [['name', 48], ['version', 32], ['description', 512], ['author', 80], ['icon', 32]] as const) if (typeof parsed[name] !== 'string' || String(parsed[name]).length > max || (name === 'name' && !parsed[name])) throw new Error(`${name} 必须是${name === 'name' ? '非空' : ''}字符串，长度最多 ${max}。`);
  if (!['utility', 'ai', 'finance', 'audio', 'custom'].includes(String(parsed.category))) throw new Error('category 必须是 utility、ai、finance、audio 或 custom。');
  if (typeof parsed.accent !== 'string' || !/^#[a-fA-F0-9]{6}$/.test(parsed.accent)) throw new Error('accent 必须是六位十六进制色值，例如 #89b5ff。');
  if (!Number.isInteger(parsed.refreshMs) || Number(parsed.refreshMs) < 33 || Number(parsed.refreshMs) > 86400000) throw new Error('refreshMs 必须是 33～86400000 的整数。');
  if (!Array.isArray(parsed.permissions) || parsed.permissions.some(p => !permissionNames.includes(p)) || new Set(parsed.permissions).size !== parsed.permissions.length) throw new Error('permissions 含有无效或重复的权限。');
  if (!Array.isArray(parsed.settings) || parsed.settings.length > 32 || parsed.settings.some(s => typeof s !== 'object' || !s || typeof s.key !== 'string' || typeof s.label !== 'string' || !['string', 'number', 'boolean', 'select'].includes(s.type))) throw new Error('settings 需要有效的设置数组，最多 32 项。');
  if (parsed.surfaces!==undefined && (!Array.isArray(parsed.surfaces) || parsed.surfaces.length>2 || parsed.surfaces.some(surface=>!['preview','detail'].includes(surface)) || new Set(parsed.surfaces).size!==parsed.surfaces.length)) throw new Error('surfaces 仅支持 preview 和 detail，每项最多一次。');
  const known = ['schemaVersion', 'id', 'name', 'version', 'description', 'author', 'category', 'icon', 'accent', 'entry', 'refreshMs', 'permissions', 'settings', 'surfaces'];
  if (Object.keys(parsed).some(k => !known.includes(k))) throw new Error('manifest 包含 schema v1 不支持的字段。');
  return parsed as unknown as CardManifest;
}

export default function Workshop({ cardId }: { cardId?: string }) {
  const { app, update, busy, notify, exportCard, importCard } = useDesk();
  const [manifestText, setManifestText] = useState(JSON.stringify(newManifest(), null, 2));
  const [source, setSource] = useState(customTemplate);
  const [modules, setModules] = useState<LuaFiles>({});
  const [file, setFile] = useState('');
  const [tab, setTab] = useState<'lua' | 'manifest' | 'reference'>('lua');
  const revision = useRef({id:'',stamp:'absent'}), loadToken=useRef(0);
  const [loadedId, setLoadedId] = useState(cardId || '');
  const [lastSaved, setLastSaved] = useState('');
  const [preview, setPreview] = useState<CardScene | null>(null);
  const [previewSource, setPreviewSource] = useState('');
  const [previewError, setPreviewError] = useState('');
  const [previewing, setPreviewing] = useState(false);
  const [copyNotice, setCopyNotice] = useState('');
  const lineNumbers = useRef<HTMLPreElement>(null);
  const textarea = useRef<HTMLTextAreaElement>(null);
  const combined = JSON.stringify([manifestText, source, modules]);
  const dirty = combined !== lastSaved;
  const originalDraft=useRef(combined);
  const changed=combined!==originalDraft.current;
  useDirtyGuard(changed);
  const text = tab === 'manifest' ? manifestText : file ? modules[file] ?? '' : source;
  let displayName = '新的卡片';
  try { displayName = JSON.parse(manifestText).name || displayName; } catch { /* Keep the editor editable while the JSON is incomplete. */ }
  const loadCard = async (id: string) => {
    const request=++loadToken.current;
    if (!id) { revision.current={id:'',stamp:'absent'}; const json=JSON.stringify(newManifest(), null, 2);originalDraft.current=JSON.stringify([json,customTemplate,{}]);setModules({});setFile('');setManifestText(json); setSource(customTemplate); setLoadedId(''); setLastSaved(''); setPreview(null); setCopyNotice(''); return; }
    try {
      const result = await readCard(id);
      if(request!==loadToken.current)return;
      const original = app.cards.find(card => card.manifest.id === id);
      revision.current=original?.builtin?{id:'',stamp:'absent'}:{id,stamp:result.revision};
      let manifest = result.manifest;
      if (original?.builtin) {
        manifest = { ...manifest, id: `${manifest.id}-custom`, name: `${manifest.name} · 我的版本`, category: 'custom', author: 'Me' };
        setCopyNotice('已从内置卡片创建可编辑副本。保存后会作为新的自定义卡片安装。');
      } else setCopyNotice('');
      const json = JSON.stringify(manifest, null, 2);
      const files = result.modules ?? {};
      originalDraft.current=JSON.stringify([json,result.source,files]);
      setFile(''); setModules(files); setManifestText(json); setSource(result.source); setLoadedId(id); setLastSaved(original?.builtin ? '' : originalDraft.current); setPreview(null); setPreviewError('');
    } catch (error) { notify(errorText(error), 'error'); }
  };
  useEffect(() => { if (cardId) void loadCard(cardId); }, [cardId]);
  const save = async (): Promise<CardManifest | undefined> => {
    try {
      const manifest = validateManifest(manifestText);
      if (!source.trim()) throw new Error('card.lua 不能为空。');
      for (const [key, content] of Object.entries(modules)) if (!content.trim()) throw new Error(`${modulePath(key)} 不能为空。`);
      if (new TextEncoder().encode([source,...Object.values(modules)].join('')).length > 128 * 1024) throw new Error('Lua 文件合计不能超过 128 KiB。');
      const current=loadToken.current;
      const expectedRevision=revision.current.id===manifest.id?revision.current.stamp:'absent';
      const result = await update('save_custom_card', { manifest, source, modules, expectedRevision }, '自定义卡片已保存。同步后可在设备上独立运行。');
      if (!result) return;
      const stamp=await savedRevision(result,manifest.id,source,modules);
      if(current!==loadToken.current)return;
      revision.current={id:manifest.id,stamp};
      originalDraft.current=combined;setLastSaved(combined); setLoadedId(manifest.id); setCopyNotice('');
      return manifest;
    } catch (error) { notify(errorText(error), 'error'); return; }
  };
  const [surface, setSurface] = useState<'preview'|'detail'>('preview');
  const previewSize = (s: typeof surface) => s === 'preview'
    ? { width: 548, height: 322 }
    : { width: app.device.width || 2048, height: app.device.height || 1536 };
  const render = async (target = surface, saveFirst = true) => {
    if (previewing || busy) return;
    setPreviewError(''); setPreviewing(true);
    try {
      const id = saveFirst ? (await save())?.id : loadedId;
      if (!id) return;
      const scene = await command<CardScene>('render_card_preview', { id, surface:target, ...previewSize(target) });
      setPreview(scene); setPreviewSource(combined);
    } catch (error) { setPreviewError(errorText(error)); notify(errorText(error), 'error'); }
    finally { setPreviewing(false); }
  };
  const selectSurface = (target: typeof surface) => {
    if (surface === target || previewing || busy) return;
    setSurface(target); setPreview(null); setPreviewError('');
    // A change of view must never save a draft or overwrite a card.
    if (desktopRuntime && !dirty && loadedId) void render(target, false);
  };
  const setText = (value: string) => tab === 'manifest' ? setManifestText(value) : file ? setModules(current=>({...current,[file]:value})) : setSource(value);
  const editKey = (event: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === 'Tab') {
      event.preventDefault(); const target = event.currentTarget, start = target.selectionStart, end = target.selectionEnd;
      setText(text.slice(0, start) + '  ' + text.slice(end));
      requestAnimationFrame(() => { target.selectionStart = target.selectionEnd = start + 2; });
    }
    if ((event.ctrlKey || event.metaKey) && event.key === 's') { event.preventDefault(); void save(); }
  };
  const selectCard = (id: string) => {if(!changed||window.confirm('放弃当前源码修改？'))void loadCard(id);};
  return <div className="workshop-page"><div className="workshop-toolbar"><div className="editor-selector"><FileCode2 size={16}/><span>编辑卡片</span><ChoiceMenu disabled={busy || previewing} label="选择要编辑的卡片" value={loadedId} options={[{value:'',label:'新建自定义卡片'},...app.cards.map(c=>({value:c.manifest.id,label:c.manifest.name+(c.builtin?' · 另存为副本':'')}))]} onChange={selectCard}/></div><div className="desk-file-actions"><button className="button" disabled={previewing || busy} onClick={() => selectCard('')}><Plus size={15} />新建</button><button className="button" onClick={() => void importCard()}><Download size={15} />导入</button><button className="button" disabled={busy} onClick={async () => { const manifest = await save(); if (manifest) await exportCard(manifest.id); }}><Upload size={15} />导出</button></div></div>{copyNotice && <div className="notice"><Copy size={16} /><span>{copyNotice}</span></div>}<div className="workshop-grid"><section className="panel code-panel"><div className="code-tabs"><div><button aria-pressed={tab === 'lua'} className={tab === 'lua' ? 'active' : ''} onClick={() => setTab('lua')}><FileCode2 size={15} />Lua{dirty && <i />}</button><button aria-pressed={tab === 'manifest'} className={tab === 'manifest' ? 'active' : ''} onClick={() => setTab('manifest')}><Braces size={15} />manifest.json</button><button aria-pressed={tab === 'reference'} className={tab === 'reference' ? 'active' : ''} onClick={() => setTab('reference')}><Code2 size={15} />SDK 参考</button></div><span>Lua 5.4</span></div>
    {tab === 'lua' && <CardFiles files={modules} selected={file} select={setFile} change={setModules} disabled={busy || previewing}/>}
    {tab === 'reference' ? <SdkReference /> : <div className="code-editor"><pre aria-hidden="true" ref={lineNumbers}>{Array.from({ length: text.split('\n').length }, (_, i) => i + 1).join('\n')}</pre><textarea key={tab+file} ref={textarea} aria-label={tab === 'lua' ? file ? modulePath(file) : 'Lua 卡片源代码' : '卡片 manifest JSON'} spellCheck={false} autoCapitalize="off" autoCorrect="off" wrap="off" value={text} onChange={e => setText(e.target.value)} onKeyDown={editKey} onScroll={e => { if (lineNumbers.current) lineNumbers.current.scrollTop = e.currentTarget.scrollTop; }} /></div>}<div className="code-status"><span><span className="tiny-dot" />{dirty ? '有未保存的修改' : '已保存到本机'}</span><span>UTF-8 · {tab === 'manifest' ? 'JSON' : 'Lua'} · {new TextEncoder().encode(text).length.toLocaleString()} B</span></div></section><div className="workshop-preview-column"><section className="panel workshop-preview"><div className="panel-heading"><div><SquareTerminal size={17} /><h2>效果预览</h2></div><div className="lua-surface" role="group" aria-label="预览界面">
      {(['preview','detail'] as const).map(key => <button type="button" key={key} aria-pressed={surface===key} disabled={busy || previewing} onClick={()=>selectSurface(key)}>{key==='preview'?'小卡片':'详情'}</button>)}
    </div></div><div className="editor-preview-area" style={{ aspectRatio: `${previewSize(surface).width}/${previewSize(surface).height}` }}>{preview ? <Scene card={app.cards.find(c=>c.manifest.id===loadedId)} scene={preview} label={`${displayName}的预览`} /> : <Empty icon={FileCode2} title="尚无预览" description={desktopRuntime ? "保存代码后可运行 Lua 预览。" : "请在桌面版运行 Lua 预览。"} />}{previewing && <div className="preview-loading"><LoaderCircle size={23} className="spin" /></div>}</div><div className="editor-preview-caption"><strong>{displayName}</strong><span>{preview ? previewSource === combined ? '预览已更新' : '代码已修改，请重新预览' : '等待首次预览'}</span></div>{previewError && <div className="editor-error"><Info size={15} /><span>{previewError}</span></div>}</section></div></div><PageActions><button className="button" disabled={busy || previewing} onClick={() => void save()}><Save size={16} />保存卡片</button><button className="button primary" disabled={busy || previewing} onClick={() => void render()}>{previewing ? <LoaderCircle size={16} className="spin" /> : <Play size={16} />}保存并预览</button></PageActions></div>;
}

function SdkReference() {
  return <div className="sdk-reference"><h3>一个卡片，两个入口</h3><p><code>render(ctx)</code> 返回 CardScene：<code>{'{ width, height, background, nodes }'}</code>。坐标单位为像素，文本的 x / y 为区域左上角。</p><pre>{`return {
  render = function(ctx)
    return { width = ctx.width, height = ctx.height,
      background = "#11151c", nodes = {
        { id = "hello", type = "text", x = 24, y = 36,
          text = "Hello, DSC", fontSize = 28,
          width = ctx.width - 48, height = 44,
          color = "#ffffff" }
      } }
  end,
  on_event = function(ctx, event)
    return ctx.state
  end
}`}</pre><h3>拆分 Lua 文件</h3><p>在 Lua 标签下新建 <code>views.detail</code>，通过 <code>local detail = require("views.detail")</code> 调用。模块用 <code>return</code> 导出函数或表。每张卡片最多 32 个模块，合并后上限 128 KiB。仅支持卡包内模块，禁止循环依赖。</p><h3>可以绘制什么</h3><table><tbody>{[['text', 'text / fontSize / color / align / width / height'], ['rect', 'width / height / color / radius'], ['line', 'width / height / color / strokeWidth'], ['progress', 'width / height / value (0–1) / background'], ['sparkline', 'width / height / values / strokeWidth'], ['bars', 'width / height / values (0–1) / radius']].map(([name, props]) => <tr key={name}><td><code>{name}</code></td><td>{props}</td></tr>)}</tbody></table><h3>首页小卡与详情</h3>
    <p>在 manifest 中声明 <code>{'"surfaces": ["preview", "detail"]'}</code>。渲染时读取 <code>ctx.surface</code>，按 <code>ctx.width</code> 和 <code>ctx.height</code> 布置内容。工作台的首页小卡按 548 × 322 像素渲染，详情使用当前设备的逻辑分辨率。</p>
    <p>在场景的 <code>actions</code> 数组中返回控件热区。热区和绘制节点使用相同的像素坐标。点击后，<code>on_event</code> 收到 <code>type = "action"</code> 和对应的 <code>event.id</code>。返回首页的热区可设置 <code>navigation = "home"</code>。</p>
    <pre>{`actions = {
  { id = "period-7", label = "7 天", x = 208, y = 12, width = 71, height = 44 }
}`}</pre>
    <h3>上下文与事件</h3><p><code>ctx</code> 包含 now、epochSeconds、timeZone、width、height、theme、locale、settings、state、data 与 focused。时间使用设备配置的时区。</p><p>事件类型为 <code>rotate</code>、<code>click</code>、<code>back</code>、<code>tick</code>、<code>action</code>。滚轮增量在 <code>event.delta</code>。<code>on_event(ctx, event)</code> 必须返回新状态；返回 nil 保持原状态。</p><p>每个场景最多 256 个节点，源码上限 128 KiB。数据权限在 manifest 的 permissions 声明；空状态与缓存状态需要卡片自行呈现。</p></div>;
}
