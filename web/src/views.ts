// What each view lists, and how a state shows: a glyph and a word, as in the TUI.

import type { Page, Project, Task } from './types';

export type View = 'tasks' | 'backlog' | 'done' | 'projects';

/** The keys are those of the TUI, whose view 4 is Stats. */
export const VIEWS: { view: View; title: string; key: string }[] = [
  { view: 'tasks', title: 'Tasks', key: '1' },
  { view: 'backlog', title: 'Backlog', key: '2' },
  { view: 'done', title: 'Done', key: '3' },
  { view: 'projects', title: 'Projects', key: '5' },
];

export interface Group<T> {
  title: string;
  /** The title in Japanese, which the cyber look shows too. */
  japanese: string;
  glyph: string;
  rows: T[];
}

const DONE = { title: 'Done', japanese: '完了', glyph: '✓' };

/** The groups of `view` that have tasks, of `project` alone unless it is empty. */
export function taskGroups(page: Page, view: View, project: string): Group<Task>[] {
  const tasks = page.tasks.filter((t) => !project || t.project === project);
  const having = (status: string) => tasks.filter((t) => t.status === status);
  const asleep = (t: Task) => t.agent === 'sleeping';
  let groups: Group<Task>[] = [];
  if (view === 'tasks') {
    const started = having('in-progress');
    groups = [
      { title: 'In progress', japanese: '進行中', glyph: '◐', rows: started.filter((t) => !asleep(t)) },
      { title: 'Sleeping', japanese: '睡眠中', glyph: '☾', rows: started.filter(asleep) },
      { title: 'Todo', japanese: '未着手', glyph: '○', rows: having('todo') },
      // Its cleanup has not ended.
      { ...DONE, rows: having('done').filter((t) => t.launch) },
    ];
  } else if (view === 'backlog') {
    groups = [{ title: 'Backlog', japanese: '保留', glyph: '◌', rows: having('backlog') }];
  } else if (view === 'done') {
    const time = (t: Task) => Date.parse(t.done ?? '') || 0;
    const kept = having('done').filter((t) => t.kept);
    groups = [{ ...DONE, rows: kept.sort((a, b) => time(b) - time(a)) }];
  }
  return groups.filter((g) => g.rows.length > 0);
}

export function projectGroups(page: Page): Group<Project>[] {
  const having = (archived: boolean) => page.projects.filter((p) => p.archived === archived);
  return [
    { title: 'Active', japanese: '稼働中', glyph: '●', rows: having(false) },
    { title: 'Archived', japanese: '保管中', glyph: '◌', rows: having(true) },
  ].filter((g) => g.rows.length > 0);
}

/** The view that lists a task with `status`. */
export function viewOf(status: string): View {
  return status === 'backlog' || status === 'done' ? status : 'tasks';
}

export const STATUS_GLYPHS: Record<string, string> = {
  backlog: '◌',
  todo: '○',
  'in-progress': '◐',
  done: '✓',
};

export const AGENT_GLYPHS: Record<string, string> = {
  working: '●',
  waiting: '◆',
  ready: '✓',
  stopped: '■',
  sleeping: '☾',
  launching: '…',
  resuming: '…',
  merging: '…',
};

export const PR_GLYPHS: Record<string, string> = {
  open: '○',
  draft: '◌',
  merged: '✓',
  closed: '✕',
};

/** The row to show for the selected ID: its own, else the one that took its place. */
export function rowAt(ids: string[], selected: string, lastIndex: number): number {
  const i = ids.indexOf(selected);
  return i >= 0 ? i : Math.min(lastIndex, ids.length - 1);
}

export function statusWord(status: string): string {
  return status === 'in-progress' ? 'in progress' : status;
}

/** How many of `cells` a gauge fills: all of them only when everything is done, and none only when
 * nothing is. */
export function filled(done: number, all: number, cells: number): number {
  if (done === 0) return 0;
  if (done === all) return cells;
  return Math.min(Math.max(Math.round((done * cells) / all), 1), cells - 1);
}
