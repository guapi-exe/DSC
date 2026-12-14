import { useEffect, useState } from 'react';
import { command } from '../bridge';
import { errorText } from '../ui';
import { useWindowVisible } from '../visibility';
import type { DashboardBoard, DashboardWidget, UsageAnalysis, UsageFilter } from '../../../protocol/workspace';
import { useBoardAudio } from './useBoardAudio';

export function widgetFilter(board: DashboardBoard, widget: DashboardWidget): UsageFilter {
  const binding = widget.binding;
  return {
    ...board.filter,
    from: binding.from || board.filter.from,
    to: binding.to || board.filter.to,
    tools: binding.tool ? [binding.tool] : board.filter.tools || [],
    providers: binding.provider ? [binding.provider] : board.filter.providers,
    models: binding.model ? [binding.model] : board.filter.models,
  };
}

// A prior IPC may still be returning while the user changes filters. Share the
// four slots across renders and discard queued requests for abandoned layouts.
const requests: Array<() => void> = [];
let pending = 0;
function dispatch() {
  while (pending < 4 && requests.length) requests.shift()!();
}
function queryUsage(filter: UsageFilter, signal: AbortSignal): Promise<UsageAnalysis | string> {
  return new Promise(resolve => {
    requests.push(() => {
      if (signal.aborted) { resolve(''); return; }
      pending++;
      void command<UsageAnalysis>('query_usage', { filter })
        .then(resolve, error => resolve(errorText(error)))
        .finally(() => { pending--; dispatch(); });
    });
    dispatch();
  });
}

export function useBoardData(board: DashboardBoard | undefined, refresh: number, address: string | null, collectedAt: string | null) {
  const visible = useWindowVisible();
  const filters = new Set<string>();
  for (const widget of board?.widgets || []) {
    if (widget.binding.source === 'usage') filters.add(JSON.stringify(widgetFilter(board!, widget)));
  }
  const keys = JSON.stringify([...filters].sort());
  const [results, setResults] = useState<Record<string, UsageAnalysis | string>>({});
  useEffect(() => {
    if (!visible) return;
    const controller = new AbortController();
    const entries = JSON.parse(keys) as string[];
    void Promise.all(entries.map(async key => [
      key, await queryUsage(JSON.parse(key), controller.signal),
    ] as const)).then(pairs => {
      if (!controller.signal.aborted) setResults(Object.fromEntries(pairs));
    });
    return () => controller.abort();
  }, [visible, keys, refresh, collectedAt]);

  const needsAudio = board?.widgets.some(w => w.binding.source === 'audio');
  const { status: audio } = useBoardAudio(needsAudio ? address : null, refresh);
  return { results, audio };
}
