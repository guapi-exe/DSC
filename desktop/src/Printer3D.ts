import { createLucideIcon } from 'lucide-react';

// A front-facing FDM printer: gantry, sliding hot end, printed part and bed.
export const Printer3D = createLucideIcon('Printer3D', [
  ['path', { d: 'M4 18V4a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v14', key: 'frame' }],
  ['path', { d: 'M4 7h5m6 0h5M9 5.5h6V9l-3 2.5L9 9z', key: 'head' }],
  ['path', { d: 'M8 18v-3.5h8V18', key: 'part' }],
  ['rect', { x: '2', y: '18', width: '20', height: '4', rx: '1.4', key: 'bed' }],
]);
