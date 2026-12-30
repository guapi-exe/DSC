import { useEffect, useState } from 'react';
import { Activity, Check, CircleAlert, Clock3, Inbox, MessageSquare, Square } from 'lucide-react';
import ToolBrand from '../ToolBrand';
import { command, desktopRuntime } from '../bridge';
import { useWindowVisible } from '../visibility';
import './AgentTasks.css';

const labels = { input: '待处理', running: '运行中', done: '已完成', error: '遇到错误', stopped: '已停止', unknown: '待更新' };
const icons = { input: MessageSquare, running: Activity, done: Check, error: CircleAlert, stopped: Square, unknown: Clock3 };
const brands: Record<string, string> = { Codex: 'codex', 'Claude Code': 'claude', 'Copilot CLI': 'copilot', 'Gemini CLI': 'gemini', OpenCode: 'opencode' };
type Phase = keyof typeof labels;
type Task = { id: string; agent: string; title: string; phase: Phase; step: string; start: number; last: number; changed: number };
type Snapshot = { items: Task[]; sources: string[]; now?: number; age?: number; status: 'ok' | 'partial' | 'disabled' | 'unavailable' | 'demo' };
const filters = ['全部', '待处理', '运行中', '已结束'];
function matches(t: Task, i: number) {
  return i === 0 || (i === 1 ? t.phase === 'input' : i === 2 ? t.phase === 'running' : ['done', 'error', 'stopped'].includes(t.phase));
}
function elapsed(sec: number) {
  if (sec < 60) return Math.max(sec, 0) + ' 秒';
  return sec < 3600 ? Math.floor(sec / 60) + ' 分' : Math.floor(sec / 3600) + ' 时 ' + Math.floor(sec / 60 % 60) + ' 分';
}
function stamp(t: Task, now: number) {
  if (t.phase === 'input') return '等待 ' + elapsed(now - t.changed);
  if (t.phase === 'running') return elapsed(now - t.start);
  return elapsed(now - t.last) + '前';
}

export default function AgentTasks({ demo }: { demo: boolean }) {
  const open = useWindowVisible();
  const [filter, setFilter] = useState(0);
  const [data, setData] = useState<Snapshot>();
  const [failed, setFailed] = useState(false);
  const [tool, setTool] = useState('');
  useEffect(() => {
    if (!open || demo || !desktopRuntime) return;
    let stop = false, timer = 0;
    async function poll() {
      try {
        const snapshot = await command<Snapshot>('agent_tasks');
        if (!stop) { setData(snapshot); setFailed(false); }
      } catch { if (!stop) setFailed(true); }
      if (!stop) timer = window.setTimeout(poll, 2000);
    }
    void poll();
    return () => { stop = true; clearTimeout(timer); };
  }, [open, demo]);
  const snapshot = demo || !desktopRuntime ? { status: 'demo', items: [], sources: [], now: 0, age: 0 } as Snapshot : data;
  const sources = snapshot?.sources || [];
  const chosen = sources.includes(tool) ? tool : '';
  const items = (snapshot?.items || []).filter(t => !chosen || t.agent === chosen);
  const shown = items.filter(t => matches(t, filter));
  const now = (snapshot?.now || 0) + (snapshot?.age || 0);
  const missing = failed || snapshot?.status === 'unavailable';
  const message = missing ? '暂时读不到会话，将自动重试' : !snapshot ? '正在读取本机任务…' :
    snapshot.status === 'demo' ? '在 DSC 桌面客户端查看本机任务' : snapshot.status === 'disabled' ? '先在本机采集设置中启用支持的工具' :
    filter || chosen ? '没有符合筛选条件的任务' : '开始一项新任务后，进度会显示在这里';
  return <section className="agent-tasks" aria-label="本机 AI 任务">
    <div className="agent-head"><h2>本机任务</h2>
      <span role="status" className={missing || snapshot?.status === 'partial' ? 'agent-warning' : ''}>
        {missing ? '更新中断' : snapshot?.status === 'partial' ? '部分来源不可用' : sources.length ? '实时更新' : ''}
      </span>
      {sources.length > 0 && <select aria-label="筛选工具" value={chosen} onChange={e => setTool(e.target.value)}>
        <option value="">全部工具</option>{sources.map(source => <option key={source}>{source}</option>)}
      </select>}
    </div>
    <div className="agent-filters" role="group" aria-label="任务状态">
      {filters.map((f, i) => <button key={f} aria-label={f} aria-pressed={filter === i} onClick={() => setFilter(i)}>
        {f}<strong>{items.filter(t => matches(t, i)).length}</strong>
      </button>)}
    </div>
    {!shown.length ? <div className="agent-empty" role="status"><Inbox size={32} strokeWidth={1.5}/>{message}</div> :
      <ul className="agent-list">{shown.map(t => {
        const Icon = icons[t.phase] || Clock3;
        return <li key={t.id} className={'agent-phase-' + t.phase}>
          <div className="agent-tool"><ToolBrand tool={brands[t.agent]}/>{t.agent}</div>
          <div className="agent-title"><strong title={t.title}>{t.title}</strong><span>{t.step}</span></div>
          <span className="agent-phase"><Icon size={16}/>{labels[t.phase]}</span>
          <span className="agent-elapsed">{stamp(t, now)}</span>
        </li>;
      })}</ul>}
    {sources.length > 0 && <div className="agent-foot"><span>最近 24 小时 · 最多 12 项</span>
      {items.some(t => t.phase === 'input') && <span>请回到对应的工具中处理输入或确认。</span>}
    </div>}
  </section>;
}
