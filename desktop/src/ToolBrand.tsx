import type { CSSProperties } from 'react';
import { Blocks } from 'lucide-react';

// Only the small set used by DSC is bundled. Sources and licenses accompany
// these assets; no remote image request or full icon library is needed.
const marks = import.meta.glob('./assets/brands/*.svg', { eager: true, query: '?url', import: 'default' }) as Record<string, string>;
const colorMarks = new Set(['pi', 'omp', 'hermes']);
export default function ToolBrand({ tool, size = 22 }: {tool: string; size?: number}) {
  const path = marks[`./assets/brands/${tool}.svg`];
  if (!path) return <Blocks size={size} strokeWidth={1.7} aria-hidden="true"/>;
  if (colorMarks.has(tool)) return <img className="tool-brand-image" src={path} width={size} height={size} alt="" aria-hidden="true"/>;
  return <span className="tool-brand-icon" aria-hidden="true" style={{ width:size, height:size, '--brand-mask': `url("${path}")` } as CSSProperties}/>;
}
