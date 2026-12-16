import { useEffect, useState } from 'react';
import { flushSync } from 'react-dom';

import type { Page } from './types';

/** Sends `body` and returns the answer. It throws an `Error` with the server's reason. */
export async function post<T>(path: string, body: object = {}): Promise<T> {
  const answer = await request(path, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  return answer.json();
}

export async function request(path: string, init?: RequestInit): Promise<Response> {
  let answer: Response;
  try {
    answer = await fetch(path, init);
  } catch {
    throw new Error('maestro web does not answer: is it running?');
  }
  if (answer.ok) return answer;
  const text = await answer.text();
  let reason = text;
  try {
    reason = JSON.parse(text).error ?? text;
  } catch {
    // The text is the reason.
  }
  throw new Error(reason || `maestro web answered ${answer.status}`);
}

/** The address of an action of task `id`. */
export function taskPath(id: string, action: string): string {
  return `/api/tasks/${encodeURIComponent(id)}/${action}`;
}

const RETRY_MS = 2000;

/** Calls `draw`, which changes the page on screen from `old` to `next`, now or a moment later. */
type DrawChange = (old: Page, next: Page, draw: () => void) => void;

/** The page as the server sends it, again at each change, and whether the connection is up. */
export function usePage(drawChange: DrawChange): { page: Page | null; online: boolean } {
  const [page, setPage] = useState<Page | null>(null);
  const [online, setOnline] = useState(true);
  useEffect(() => {
    let events: EventSource;
    let last: Page | undefined;
    let retry: ReturnType<typeof setTimeout>;
    const connect = () => {
      events = new EventSource('/api/events');
      events.onmessage = (e) => {
        const next: Page = JSON.parse(e.data);
        const old = last;
        last = next;
        setOnline(true);
        // A later page may come before this one shows.
        const draw = () => flushSync(() => setPage(last!));
        if (old) drawChange(old, next, draw);
        else draw();
      };
      events.onerror = () => {
        setOnline(false);
        // The browser connects again on its own, except after an answer that is no event stream.
        if (events.readyState === EventSource.CLOSED) retry = setTimeout(connect, RETRY_MS);
      };
    };
    connect();
    return () => {
      clearTimeout(retry);
      events.close();
    };
  }, [drawChange]);
  return { page, online };
}
