import { useEffect, useRef, useState, type ReactNode } from 'react';

import { Caption, Link } from './Details';
import { request, taskPath } from './server';
import type { Mode } from './theme';
import type { Look, Pr, Task } from './types';

interface PrPageProps {
  task: Task;
  pr: Pr;
  /** The commit that the page shows. */
  head: string;
  look: Look;
  mode: Mode;
  onNewHead: (head: string) => void;
  /** The keys of the page work in the frame too. It must stay the same function. */
  onKey: (e: KeyboardEvent) => void;
  onClose: () => void;
  /** The buttons. */
  children: ReactNode;
}

/** The page of the pull request, in place of the details of its task. */
export function PrPage(props: PrPageProps) {
  const { task, pr, head, look, mode, onNewHead, onKey, onClose, children } = props;
  const address = `${taskPath(task.id, 'pr')}?look=${look}&mode=${mode}&head=${head}`;
  const [ready, setReady] = useState('');
  const [error, setError] = useState('');
  const frame = useRef<HTMLIFrameElement>(null);
  useEffect(() => {
    let left = false;
    setError('');
    // The server makes the page now, and the frame gets the same one after it. A frame cannot say
    // that its address failed.
    request(address)
      .then((answer) => answer.text())
      .then(() => left || setReady(address))
      .catch((e: Error) => left || setError(e.message));
    return () => {
      left = true;
    };
  }, [address]);
  return (
    <article className="pr-page" aria-label={`Pull request of ${task.id}`}>
      <Caption>
        {task.id} · PR #{pr.number}
      </Caption>
      <header>
        <div className="buttons">
          <button type="button" onClick={onClose}>
            ← {task.id} <kbd>esc</kbd>
          </button>
          {children}
          <Link to={pr.url}>
            PR #{pr.number} on GitHub <kbd>o</kbd>
          </Link>
        </div>
        {pr.head !== head && (
          <p className="notice">
            The PR has new commits.{' '}
            <button type="button" onClick={() => onNewHead(pr.head)}>
              Show them
            </button>
          </p>
        )}
      </header>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {!error && !ready && <p className="muted">Getting the PR from GitHub…</p>}
      {ready && !error && (
        <iframe
          ref={frame}
          title={`PR #${pr.number}`}
          src={ready}
          // No scripts. The same origin lets this page listen to the keys in the frame.
          sandbox="allow-same-origin"
          onLoad={() => {
            const inside = frame.current?.contentWindow;
            inside?.addEventListener('keydown', onKey);
            inside?.focus();
          }}
        />
      )}
    </article>
  );
}

/** Scrolls the frame of the open pull request. */
export function scrollPr(by: number) {
  document.querySelector<HTMLIFrameElement>('.pr-page iframe')?.contentWindow?.scrollBy(0, by);
}
