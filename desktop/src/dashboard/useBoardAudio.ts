import { useEffect, useState } from 'react';
import type { BoardAudioStatus } from '../../../protocol/workspace';
import { command } from '../bridge';
import { errorText } from '../ui';
import { useWindowVisible } from '../visibility';

export function useBoardAudio(address: string | null, revision: number) {
  const visible = useWindowVisible();
  const [status, setStatus] = useState<BoardAudioStatus | null>(null);
  const [error, setError] = useState('');
  useEffect(() => {
    if (!address) { setStatus(null); setError(''); return; }
    if (!visible) return;
    let active = true, timer: number | undefined;
    async function read() {
      try {
        const value = await command<BoardAudioStatus>('get_board_audio');
        if (!active) return;
        setStatus(value);
        setError('');
        if (value.supported) timer = window.setTimeout(read, value.capturing ? 1500 : 10000);
      } catch (cause) {
        if (!active) return;
        setStatus(null);
        setError(errorText(cause));
      }
    }
    void read();
    return () => { active = false; window.clearTimeout(timer); };
  }, [address, revision, visible]);
  return { status, error };
}
