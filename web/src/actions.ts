// What the user can do with the selected task: the buttons over its details, and the keys of the
// TUI that do the same.

import type { Can, Plugin, Task } from './types';
import { statusWord } from './views';

export type Does =
  /** Sends `body` to the address `post` of the task. */
  | { post: string; body?: object }
  /** Opens a form, or the page of the pull request. */
  | { open: 'pr' | 'edit' | 'move' };

export interface Action {
  key: string;
  label: string;
  /** The question that the user answers first, and what its yes button says. */
  ask?: { question: string; yes: string };
  does: Does;
}

const STARTS = { launch: 'Launch', focus: 'Show in Rex', resume: 'Resume' };

/** The actions that apply now, the main one first. `plugins` are those that are on. `head` is the
 * commit of the pull request that the user reads, which may have newer ones. */
export function taskActions(t: Task, plugins: Plugin[], head?: string): Action[] {
  const { can } = t;
  const actions: Action[] = [];
  const add = (key: string, label: string, does: Does, ask?: Action['ask']) =>
    actions.push({ key, label, does, ask });

  if (can.start) add('enter', STARTS[can.start], { post: 'start', body: {} });
  for (const p of plugins) {
    if (t.plugins[p.name] !== null) continue;
    add(p.key, capitalized(p.help), { post: 'start', body: { plugin: p.name } });
  }
  const pr = t.launch?.pr;
  if (can.pr) add('p', 'Read PR', { open: 'pr' });
  if (can.merge && pr) {
    add(
      'm',
      'Merge',
      { post: 'merge', body: { head: head ?? pr.head } },
      { question: `Merge PR #${pr.number} with squash?`, yes: 'Merge' },
    );
  }
  if (can.sleep) {
    const ask = { question: `${t.id} is not ready: sleep anyway?`, yes: 'Sleep' };
    const sure = can.sleep === 'ask';
    add('s', 'Sleep', { post: 'sleep', body: { sure } }, sure ? ask : undefined);
  }
  if (can.done === 'mark') {
    const tab = t.launch ? ' and close its tab' : '';
    const question = `Mark ${t.id} done${tab}?`;
    add('d', 'Mark done', { post: 'done', body: {} }, { question, yes: 'Mark done' });
  } else if (can.done === 'cleanUp') {
    add('d', 'Clean up', { post: 'cleanup', body: {} });
  }
  if (t.status === 'todo') add('b', 'To backlog', { post: 'status', body: { status: 'backlog' } });
  if (t.status === 'backlog') add('t', 'To todo', { post: 'status', body: { status: 'todo' } });
  add('e', 'Edit', { open: 'edit' });
  if (can.move.length > 0) add('P', 'Move', { open: 'move' });
  if (can.delete === 'worktree') {
    const question = `Delete the worktree of ${t.id} and its changes?`;
    add('D', 'Delete worktree', { post: 'discard', body: {} }, { question, yes: 'Delete' });
  } else if (can.delete === 'task') {
    add('D', 'Delete', { post: 'delete', body: {} }, { question: deletes(t), yes: 'Delete' });
  }
  return actions;
}

function capitalized(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function deletes({ id, issue }: Task): string {
  if (!issue) return `Delete ${id}?`;
  return issue.mine
    ? `Delete ${id} and close issue #${issue.number}?`
    : `Take ${id} off your list? Issue #${issue.number} stays open.`;
}

const KEY_NAMES: Record<string, keyof Can> = {
  enter: 'start',
  p: 'pr',
  o: 'pr',
  m: 'merge',
  s: 'sleep',
  d: 'done',
  D: 'delete',
  P: 'move',
};

/** Why `key` does nothing for the task now, or `undefined` when it is no key of a task. `plugins`
 * are those that are on. */
export function refusal(t: Task, key: string, plugins: Plugin[]): string | undefined {
  const plugin = plugins.find((p) => p.key === key);
  if (plugin) return t.plugins[plugin.name] ?? undefined;
  const name = KEY_NAMES[key];
  if (name) return t.cannot[name] ?? (name === 'move' ? `no project can take ${t.id}` : undefined);
  const status = statusWord(t.status);
  if (key === 'b') return `${t.id} is ${status}: only todo tasks move to the backlog`;
  if (key === 't') return `${t.id} is ${status}: only backlog tasks move to todo`;
  return undefined;
}
