import { createPortal } from 'react-dom';
import type { ReactNode } from 'react';

/** Route-specific actions live beside the page title; their state stays inside the route. */
export default function PageActions({ children }: { children: ReactNode }) {
  const host = document.getElementById('workspace-actions');
  return host ? createPortal(children, host) : <div className="toolbar-actions">{children}</div>;
}
