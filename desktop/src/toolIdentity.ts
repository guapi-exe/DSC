import type { UsageSourceKind } from '../../protocol/workspace';

export const sourceNames: Record<UsageSourceKind, string> = {
  codex: 'Codex', claude: 'Claude Code', gemini: 'Gemini CLI', opencode: 'OpenCode', pi: 'Pi',
  openclaw: 'OpenClaw', omp: 'Oh My Pi', qwen: 'Qwen Code', kimi: 'Kimi Code',
  cline: 'Cline', roo: 'Roo Code', hermes: 'Hermes Agent', copilot: 'GitHub Copilot CLI',
};
export const toolNames: Record<string, string> = {
  ...sourceNames, copilot: 'GitHub Copilot', deepseek: 'DeepSeek', openrouter: 'OpenRouter', cursor: 'Cursor',
};
export const sourceDescriptions: Record<UsageSourceKind, string> = {
  codex: '本机会话记录', claude: '本地项目记录', gemini: '本机会话记录',
  opencode: '本地用量数据库', pi: '本地 Agent 会话', openclaw: 'Agent 的 JSONL 会话记录',
  omp: '本地 Agent 会话', qwen: '本地聊天记录', kimi: 'Wire 会话记录',
  cline: 'VS Code 扩展任务', roo: 'VS Code 扩展任务', hermes: '会话与模型累计用量',
  copilot: 'CLI 的持久会话计量',
};
