import { useCallback, useEffect, useState } from 'react';
import { Clipboard, Download, FileText, FolderOpen, RefreshCw, Unplug } from 'lucide-react';
import { open, save } from '@tauri-apps/plugin-dialog';
import type { AiIntegrationCommands, AiIntegrationWorkspace, AiSkillDocument, AiSkillEntry } from '../../../protocol/ai-integration';
import { command, desktopRuntime } from '../bridge';
import { useDesk, useDirtyGuard } from '../context';
import { errorText, Modal, Toggle } from '../ui';
import PageActions from '../PageActions';

function invoke<K extends keyof AiIntegrationCommands>(name: K, args: AiIntegrationCommands[K]['args']) {
  return command<AiIntegrationCommands[K]['result']>(name, args);
}

export default function AiIntegration() {
  const { notify, holdNavigation } = useDesk();
  const [workspace, setWorkspace] = useState<AiIntegrationWorkspace | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState<{ doc: AiSkillDocument; revision: number } | null>(null);
  const [content, setContent] = useState('');
  const [editorError, setEditorError] = useState('');
  const [discard, setDiscard] = useState(false);
  const [removing, setRemoving] = useState<AiSkillEntry | null>(null);
  useDirtyGuard(!!editing && content !== editing.doc.content);
  const load = useCallback(async () => {
    setError('');
    try { setWorkspace(await invoke('get_ai_integration_workspace', {})); }
    catch (e) { setError(errorText(e)); }
  }, []);
  useEffect(() => { if (desktopRuntime) void load(); }, [load]);
  const run = async (action: () => Promise<void>, editor = false) => {
    const release = holdNavigation();
    setBusy(true); setError(''); setEditorError('');
    try { await action(); } catch (e) { (editor ? setEditorError : setError)(errorText(e)); }
    finally { setBusy(false); release(); }
  };
  const change = (action: () => Promise<void>) => void run(action);
  const importSkill = async () => {
    if (!workspace) return;
    const path = await open({ directory:true, multiple:false, title:'选择含 SKILL.md 的目录' });
    if (!path) return;
    const validation = await invoke('validate_ai_skill', { path });
    if (!validation.ok) throw new Error(validation.errors.join('、'));
    setWorkspace(await invoke('import_ai_skill', { path, expectedRevision:workspace.revision }));
    notify('Skill 已加入本机目录。', 'success');
  };
  const exportTemplate = async () => {
    const parentPath = await open({ directory:true, multiple:false, title:'选择模板导出目录' });
    if (parentPath) { const result = await invoke('export_ai_skill_template', { parentPath }); notify('模板已导出至 ' + result.path, 'success'); }
  };
  const cfg = workspace ? JSON.stringify(workspace.mcp.clientConfig, null, 2) : '';
  const closeEditor = () => {
    if (busy) return;
    if (editing && editing.doc.content !== content) setDiscard(true);
    else setEditing(null);
  };
  return <div className="device-tools">
    <PageActions><button className="button" disabled={!desktopRuntime || busy} onClick={() => change(load)}><RefreshCw size={15}/>刷新</button></PageActions>
    {error && <p role="alert" className="inline-error">{error}</p>}
    {!workspace ? <section className="device-tool-panel device-tool-state"><Unplug size={18}/><span>{!desktopRuntime ? '在桌面应用中查看本机 MCP 启动路径和 Skill 目录。' : error ? '暂时无法读取本机接入配置。' : '正在读取本机接入配置…'}</span></section> : <>
      <section className="device-tool-panel"><div className="device-tool-header"><div><h2>MCP 服务</h2><p>将启动配置添加到 AI 客户端，通过标准输入输出访问 DSC。</p></div>
        <div className="device-tool-actions"><button className="button" disabled={busy} onClick={() => change(async () => { await navigator.clipboard.writeText(cfg); notify('已复制 MCP 配置。','success'); })}><Clipboard size={15}/>复制配置</button>
          <button className="button" disabled={busy} onClick={() => change(async () => { const path = await save({ title:'导出 MCP 配置', defaultPath:'dsc-mcp.json', filters:[{name:'JSON',extensions:['json']}] }); if (path) { await invoke('export_ai_mcp_config',{path}); notify('MCP 配置已导出。','success'); } })}><Download size={15}/>导出</button></div></div>
        <details className="desk-disclosure"><summary>协议与启动配置</summary><dl className="device-tool-metadata"><div><dt>传输方式</dt><dd>{workspace.mcp.transport}</dd></div><div><dt>协议版本</dt><dd>{workspace.mcp.protocolVersion}</dd></div></dl>
        <pre className="device-tool-code">{cfg}</pre></details>
      </section>
      <section className="device-tool-panel"><div className="device-tool-header"><div><h2>本机 Skill 目录</h2><p>导入包含 SKILL.md 的文件夹，管理本机登记的说明文档。</p></div>
        <div className="device-tool-actions"><button className="button" disabled={busy} onClick={() => change(exportTemplate)}><Download size={15}/>导出模板</button>
          <button className="button primary" disabled={busy} onClick={() => change(importSkill)}><FolderOpen size={15}/>导入目录</button></div></div>
        {workspace.skills.length ? workspace.skills.map(skill => <article key={skill.id} className="device-tool-row"><div><strong>{skill.name}</strong><small>{skill.description || '本机 Skill'}</small>
          {!!skill.validation.errors.length && <small role="alert">{skill.validation.errors.join('、')}</small>}{!!skill.validation.warnings.length && <small>{skill.validation.warnings.join('、')}</small>}</div>
          <div className="device-tool-actions"><Toggle label={'启用 ' + skill.name} disabled={busy} checked={skill.enabled} onChange={enabled => change(async () => setWorkspace(await invoke('set_ai_skill_enabled',{id:skill.id,enabled,expectedRevision:workspace.revision})))}/>
            <button className="button" disabled={busy} onClick={() => change(async () => { const doc=await invoke('read_ai_skill',{id:skill.id}); setContent(doc.content); setDiscard(false);setEditing({doc,revision:workspace.revision}); })}><FileText size={14}/>查看与编辑</button>
            <button className="text-button" disabled={busy} onClick={() => setRemoving(skill)}>移除</button></div></article>) :
          <p className="device-tool-note">尚未登记 Skill。可以先导出模板，编辑后再导入。</p>}
      </section>
    </>}
    {editing && <Modal wide title={editing.doc.entry.name} subtitle={editing.doc.entry.path} onClose={closeEditor}><div className="form-body">
      <label className="field-label">SKILL.md<textarea className="device-skill-editor" value={content} disabled={busy} spellCheck={false} onChange={event => setContent(event.target.value)}/></label>
      {editorError && <p role="alert" className="inline-error">{editorError}</p>}
      {discard ? <div className="modal-actions"><span>放弃未保存的修改？</span><button className="button" onClick={() => setDiscard(false)}>继续编辑</button><button className="button" onClick={() => setEditing(null)}>放弃修改</button></div> :
        <div className="modal-actions"><button className="button" disabled={busy} onClick={closeEditor}>关闭</button><button className="button primary" disabled={busy || content===editing.doc.content} onClick={() => void run(async () => {
          setWorkspace(await invoke('save_ai_skill', {id:editing.doc.entry.id, content, expectedRevision:editing.revision, expectedSha256:editing.doc.sha256})); setEditing(null); notify('SKILL.md 已保存。','success');
        }, true)}>保存文件</button></div>}
    </div></Modal>}
    {removing && workspace && <Modal title="从本机目录移除 Skill？" subtitle={removing.name} onClose={() => {if(!busy)setRemoving(null);}}><div className="form-body"><p>源文件夹会保留在当前路径。</p>{error && <p role="alert" className="inline-error">{error}</p>}<div className="modal-actions">
      <button className="button" disabled={busy} onClick={() => setRemoving(null)}>取消</button><button className="button" disabled={busy} onClick={() => change(async () => {setWorkspace(await invoke('remove_ai_skill',{id:removing.id,expectedRevision:workspace.revision}));setRemoving(null);})}>移除登记</button></div></div></Modal>}
  </div>;
}
