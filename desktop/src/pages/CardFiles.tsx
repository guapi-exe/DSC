import { useState } from 'react';
import { FilePlus2, Trash2 } from 'lucide-react';
import ChoiceMenu from './ChoiceMenu';
import { Modal } from '../ui';
import './card-files.css';

export type LuaFiles = Record<string, string>;
export const modulePath = (name: string) => name ? `modules/${name.replaceAll('.', '/')}.lua` : 'card.lua';

export default function CardFiles({ files, selected, select, change, disabled }: {
  files: LuaFiles; selected: string; select: (name: string) => void;
  change: (files: LuaFiles) => void; disabled: boolean;
}) {
  const [dialog, setDialog] = useState<'add' | 'remove' | null>(null);
  const [name, setName] = useState('');
  const keys = Object.keys(files).sort();
  const error = name.length > 80 || !/^[a-z_][a-z0-9_]*(\.[a-z_][a-z0-9_]*){0,5}$/.test(name)
    || name.split('.').some(k => /^(con|aux|prn|nul|com[1-9]|lpt[1-9])$/.test(k))
    ? '用小写字母、数字和下划线，以点分隔目录。每段不能以数字开头。'
    : Object.hasOwn(files, name) ? '已有同名模块。' : '';
  const close = () => setDialog(null);
  return <div className="lua-files">
    <ChoiceMenu label="Lua 文件" value={selected} disabled={disabled} onChange={select}
      options={['', ...keys].map(value => ({ value, label: modulePath(value) }))} />
    <button type="button" className="icon-button" title="新建模块" aria-label="新建模块" disabled={disabled || keys.length >= 32}
      onClick={() => { setName(''); setDialog('add'); }}><FilePlus2 size={16}/></button>
    {selected && <button type="button" className="icon-button" title="移除模块" aria-label="移除模块" disabled={disabled}
      onClick={() => setDialog('remove')}><Trash2 size={16}/></button>}
    {dialog === 'add' && <Modal title="新建 Lua 模块" onClose={close}>
      <form className="form-body lua-dialog" onSubmit={event => {
        event.preventDefault(); if (error || disabled || keys.length >= 32) return;
        change({ ...files, [name]: 'local M = {}\n\nreturn M\n' }); select(name); close();
      }}>
        <label>模块名<input autoFocus value={name} placeholder="views.detail" maxLength={80} spellCheck={false} autoCapitalize="off"
          onChange={e => setName(e.currentTarget.value.trim())}/></label>
        <p aria-live="polite">{name && error ? error : <><code>{modulePath(name || 'views.detail')}</code><br/>调用方式：<code>require("{name || 'views.detail'}")</code></>}</p>
        <div className="modal-actions"><button type="button" className="button" onClick={close}>取消</button>
          <button className="button primary" disabled={!!error || disabled}>创建</button></div>
      </form>
    </Modal>}
    {dialog === 'remove' && <Modal title="移除模块？" onClose={close}><div className="form-body lua-dialog">
      <p>从草稿中移除 <code>{modulePath(selected)}</code>。保存前请检查调用它的文件。</p>
      <div className="modal-actions"><button className="button" onClick={close}>取消</button>
        <button className="button danger" disabled={disabled} onClick={() => { const next = { ...files }; delete next[selected]; change(next); select(''); close(); }}>移除</button></div>
    </div></Modal>}
  </div>;
}
