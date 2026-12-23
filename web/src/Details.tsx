import { useState, type FormEvent, type ReactNode } from 'react';

import type { Action } from './actions';
import { AgentState, Gauge } from './List';
import { post, taskPath } from './server';
import { cliTitle, type AgentCli, type Project, type Task } from './types';
import { PR_GLYPHS, STATUS_GLYPHS, statusWord } from './views';

/** Where the new tasks of a project go, by its back-end. */
const BACKENDS = { files: 'files', github: 'GitHub issues', todoist: 'Todoist' };

/** Tells the user why an action failed. */
export type Report = (error: string) => void;

interface ButtonsProps {
  actions: Action[];
  /** An action of this task runs. */
  busy: boolean;
  onRun: (action: Action) => void;
}

export function Buttons({ actions, busy, onRun }: ButtonsProps) {
  return (
    <div className="buttons" aria-busy={busy}>
      {actions.map((action) => (
        <button
          key={action.key}
          type="button"
          className={action.key === 'enter' ? 'primary' : undefined}
          disabled={busy && 'post' in action.does}
          onClick={() => onRun(action)}
        >
          {action.label} <kbd>{action.key}</kbd>
        </button>
      ))}
    </div>
  );
}

/** What a panel shows, in the line at its top. Only the cyber look has the line. */
export function Caption({ children }: { children: ReactNode }) {
  return (
    <p className="caption" aria-hidden="true">
      <span>{children}</span>
    </p>
  );
}

interface TaskDetailsProps extends ButtonsProps {
  task: Task;
  /** The CLI of the task's project. */
  projectCli: AgentCli;
  onError: Report;
}

export function TaskDetails({ task, projectCli, onError, ...buttons }: TaskDetailsProps) {
  const { issue, link, checklist, comments } = task;
  const ticked = checklist.filter((item) => item.done).length;
  // The CLI that its agent runs, else the one it would run. Claude Code goes without saying.
  const cli = task.launch?.agentCli ?? task.agentCli ?? projectCli;
  return (
    <article className="details" aria-label={task.id}>
      <Caption>{task.id}</Caption>
      <header>
        <p className="meta">
          <span className="id">{task.id}</span>
          <span>{task.project}</span>
          {cli !== 'claude' && <span>{cliTitle(cli)}</span>}
          <span>
            {STATUS_GLYPHS[task.status] ?? '?'} {statusWord(task.status)}
          </span>
          {task.created && <span>made {day(task.created)}</span>}
          {task.done && <span>done {day(task.done)}</span>}
          {issue && (
            <Link to={issue.url}>
              ⊙ issue #{issue.number}
              {!issue.mine && ' of another user'}
            </Link>
          )}
          {link && <Link to={link}>in Todoist</Link>}
        </p>
        <h1>{task.title}</h1>
      </header>
      <Buttons {...buttons} />
      <LaunchFacts task={task} />
      {task.descriptionHtml ? (
        <Html html={task.descriptionHtml} />
      ) : (
        <p className="muted">No description.</p>
      )}
      {checklist.length > 0 && (
        <section>
          <h2>
            Checklist <span className="count">{`${ticked}/${checklist.length}`}</span>{' '}
            <Gauge items={checklist} cells={8} />
          </h2>
          <ul className="checklist">
            {checklist.map((item, i) => (
              <li key={i}>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={item.done}
                    onChange={() => {
                      const tick = { item: i + 1, text: item.text, done: !item.done };
                      post(taskPath(task.id, 'check'), tick).catch((e) => onError(e.message));
                    }}
                  />
                  <span>{item.text}</span>
                </label>
              </li>
            ))}
          </ul>
        </section>
      )}
      <section>
        <h2>
          Comments <span className="count">{comments.length || ''}</span>
        </h2>
        {comments.map((comment, i) => (
          <div key={i} className="comment">
            <p className="meta">
              {comment.author && <span>{comment.author}</span>}
              <time dateTime={comment.time}>{moment(comment.time)}</time>
            </p>
            <Html html={comment.html} />
          </div>
        ))}
        <CommentForm key={task.id} id={task.id} />
      </section>
    </article>
  );
}

/** Where the work of a launched task is, and what went wrong with it. */
function LaunchFacts({ task }: { task: Task }) {
  const { launch, agent } = task;
  if (!launch) return agent ? <Facts rows={[['Agent', <AgentState agent={agent} />]]} /> : null;
  const { pr, stopped, cleanup } = launch;
  const rows: [string, ReactNode][] = [];
  if (agent) rows.push(['Agent', <AgentState agent={agent} />]);
  if (launch.auto) rows.push(['Started', 'by maestro start']);
  const place = launch.temp ? 'folder' : 'worktree';
  if (stopped?.worktreeMissing) rows.push(['', `Its ${place} is missing.`]);
  else if (stopped && stopped.changes > 0) {
    const files = stopped.changes === 1 ? '1 file' : `${stopped.changes} files`;
    rows.push(['', `It left uncommitted changes in ${files}.`]);
  }
  if (launch.agentError) rows.push(['', <Problem>{launch.agentError}</Problem>]);
  if (pr) {
    rows.push([
      'PR',
      <>
        <span className={`state ${pr.state}`}>
          {PR_GLYPHS[pr.state] ?? '?'} {pr.state}
        </span>{' '}
        <Link to={pr.url}>
          #{pr.number} {pr.title}
        </Link>
      </>,
    ]);
  } else if (launch.prChecked && !launch.prError) rows.push(['PR', 'none']);
  if (launch.prError) rows.push(['', <Problem>{launch.prError}</Problem>]);
  if (!launch.temp) rows.push(['Branch', <code>{launch.branch}</code>]);
  rows.push([launch.temp ? 'Folder' : 'Worktree', <code>{launch.worktree}</code>]);
  if (cleanup?.running) rows.push(['Cleanup', 'running']);
  else if (cleanup?.error) rows.push(['Cleanup', <Problem>{cleanup.error}</Problem>]);
  else if (cleanup?.kept) rows.push(['Cleanup', `kept the worktree: ${cleanup.kept}`]);
  return <Facts rows={rows} />;
}

function Facts({ rows }: { rows: [string, ReactNode][] }) {
  return (
    <dl className="facts">
      {rows.map(([name, value], i) => (
        <div key={i}>
          <dt>{name}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function Problem({ children }: { children: ReactNode }) {
  return <span className="problem">{children}</span>;
}

export function Link({ to, children }: { to: string; children: ReactNode }) {
  return (
    <a href={to} target="_blank" rel="noreferrer">
      {children}
    </a>
  );
}

/** HTML that the server made from Markdown. It has no HTML of the text itself. */
function Html({ html }: { html: string }) {
  return <div className="prose" dangerouslySetInnerHTML={{ __html: html }} />;
}

/** The comments that the user has not sent, by task ID. */
const drafts = new Map<string, string>();

function CommentForm({ id }: { id: string }) {
  const [text, setText] = useState(drafts.get(id) ?? '');
  const [error, setError] = useState('');
  const [sending, setSending] = useState(false);
  const change = (value: string) => {
    setText(value);
    drafts.set(id, value);
  };
  const send = async (e: FormEvent) => {
    e.preventDefault();
    if (sending || !text.trim()) return;
    setSending(true);
    setError('');
    try {
      await post(taskPath(id, 'comment'), { text });
      change('');
    } catch (err) {
      setError((err as Error).message);
    }
    setSending(false);
  };
  return (
    <form className="comment-form" onSubmit={send}>
      <textarea
        rows={3}
        value={text}
        onChange={(e) => change(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) e.currentTarget.form?.requestSubmit();
          if (e.key === 'Escape') e.currentTarget.blur();
        }}
        placeholder="Add a comment"
        aria-label="New comment"
      />
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {text.trim() && (
        <button type="submit" disabled={sending}>
          Comment <kbd>⌘ enter</kbd>
        </button>
      )}
    </form>
  );
}

interface ProjectDetailsProps {
  project: Project;
  onEdit: () => void;
  onArchive: () => void;
}

export function ProjectDetails({ project: p, onEdit, onArchive }: ProjectDetailsProps) {
  const counts = ['in-progress', 'todo', 'backlog', 'done']
    .filter((status) => p.counts[status])
    .map((status) => `${p.counts[status]} ${statusWord(status)}`);
  const rows: [string, ReactNode][] = [
    p.builtIn
      ? ['Folder', <><code>{p.repo}</code> · built-in</>]
      : ['Repo', <code>{p.repo}</code>],
    ['Prefix', <code>{p.prefix}</code>],
    ['Agent', cliTitle(p.agentCli)],
    ['Claude dir', p.claudeConfigDir ? <code>{p.claudeConfigDir}</code> : 'default'],
    ['Permissions', p.permissionMode || 'default'],
    ['Model', p.model || 'default'],
    ['Done tasks', p.keepDoneDays ? `kept ${p.keepDoneDays} days` : 'kept 7 days'],
    ['New tasks', BACKENDS[p.backend]],
    ['Tasks', counts.join(', ') || 'none'],
  ];
  return (
    <article className="details" aria-label={p.name}>
      <Caption>{p.prefix}</Caption>
      <header>
        <p className="meta">{p.archived ? '◌ archived' : '● active'}</p>
        <h1>{p.name}</h1>
      </header>
      <div className="buttons">
        <button type="button" onClick={onEdit}>
          Edit <kbd>e</kbd>
        </button>
        <button type="button" onClick={onArchive}>
          {p.archived ? 'Restore' : 'Archive'} <kbd>a</kbd>
        </button>
      </div>
      <Facts rows={rows} />
    </article>
  );
}

const DAY = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short' });
const MOMENT = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });

const day = (time: string) => DAY.format(new Date(time));
const moment = (time: string) => MOMENT.format(new Date(time));
