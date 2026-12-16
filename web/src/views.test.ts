import { expect, test } from 'vitest';

import { refusal, taskActions } from './actions';
import { changes } from './cyber/effects';
import { taskEdit } from './TaskForms';
import { aTask, anAgent, page } from './fixtures';
import { filled, rowAt, taskGroups } from './views';

const keys = (...args: Parameters<typeof taskActions>) => taskActions(...args).map((a) => a.key);

test('the Tasks view groups the tasks as the TUI does', () => {
  const tasks = [
    aTask('A-1', { status: 'todo' }),
    aTask('A-2', { status: 'in-progress', agent: 'sleeping' }),
    aTask('A-3', { status: 'in-progress', agent: 'working' }),
    aTask('A-4', { status: 'done', kept: true }),
    aTask('A-5', { status: 'done', launch: anAgent() }),
    aTask('A-6', { status: 'backlog' }),
    aTask('B-1', { status: 'todo', project: 'b' }),
  ];
  const shown = (view: Parameters<typeof taskGroups>[1], project = '') =>
    taskGroups(page(tasks), view, project).map((g) => [g.title, ...g.rows.map((t) => t.id)]);
  expect(shown('tasks')).toEqual([
    ['In progress', 'A-3'],
    ['Sleeping', 'A-2'],
    ['Todo', 'A-1', 'B-1'],
    ['Done', 'A-5'],
  ]);
  expect(shown('tasks', 'b')).toEqual([['Todo', 'B-1']]);
  expect(shown('backlog')).toEqual([['Backlog', 'A-6']]);
  expect(shown('done')).toEqual([['Done', 'A-4']]);
});

test('the Done view has the last done task first', () => {
  const done = (id: string, time: string) => aTask(id, { status: 'done', kept: true, done: time });
  const tasks = [
    done('A-1', '2026-12-01T10:00:00Z'),
    done('A-2', '2026-12-01T09:00:00-03:00'),
    done('A-3', '2026-11-30T23:00:00Z'),
  ];
  const ids = taskGroups(page(tasks), 'done', '')[0]?.rows.map((t) => t.id);
  expect(ids).toEqual(['A-2', 'A-1', 'A-3']);
});

test('a row that goes gives the selection to the one in its place', () => {
  expect(rowAt(['a', 'b', 'c'], 'c', 0)).toBe(2);
  expect(rowAt(['a', 'c'], 'b', 1)).toBe(1);
  expect(rowAt(['a'], 'b', 1)).toBe(0);
  expect(rowAt([], 'b', 1)).toBe(-1);
});

test('only the actions that apply have a button', () => {
  const todo = aTask('A-1', {
    status: 'todo',
    can: { start: 'launch', grill: true, delete: 'task', move: ['b'] },
  });
  expect(keys(todo)).toEqual(['enter', 'g', 'b', 'e', 'P', 'D']);
  expect(refusal(todo, 'm')).toBe('no merge');
  expect(refusal(todo, 't')).toBe('A-1 is todo: only backlog tasks move to todo');
  expect(refusal(todo, 'x')).toBeUndefined();
});

test('a merge names the commit that the user reads', () => {
  const pr = { number: 7, title: 'Fix', url: 'u', state: 'open', head: 'new' };
  const t = aTask('A-1', {
    status: 'in-progress',
    launch: { ...anAgent(), pr },
    can: { pr: true, merge: true },
  });
  const merge = (head?: string) => taskActions(t, head).find((a) => a.key === 'm');
  expect(merge()?.does).toEqual({ post: 'merge', body: { head: 'new' } });
  expect(merge('old')?.does).toEqual({ post: 'merge', body: { head: 'old' } });
  expect(merge()?.ask?.question).toBe('Merge PR #7 with squash?');
});

test('sleep asks only when the agent may be in a turn', () => {
  const sleep = (how: 'now' | 'ask') =>
    taskActions(aTask('A-1', { can: { sleep: how } })).find((a) => a.key === 's');
  expect(sleep('now')).toMatchObject({ ask: undefined, does: { body: { sure: false } } });
  expect(sleep('ask')).toMatchObject({ does: { body: { sure: true } } });
  expect(sleep('ask')?.ask?.question).toBe('A-1 is not ready: sleep anyway?');
});

test('an edit has only the fields that the user changed', () => {
  const start = { title: 'T', description: 'Old', checklist: [{ text: 'One', done: false }] };
  const now = { ...start, title: 'T by the agent', description: 'By the agent' };
  const mine = {
    ...start,
    description: ' Mine ',
    checklist: [...start.checklist, { text: '  ', done: false }],
  };
  expect(taskEdit(start, start, now)).toEqual({});
  expect(taskEdit(start, mine, start)).toEqual({ description: { from: 'Old', to: 'Mine' } });
  expect(taskEdit(start, mine, now)).toEqual({ description: { from: 'By the agent', to: 'Mine' } });
});

test('the changes of a page that have an effect', () => {
  const agent = (id: string, state: string | null) =>
    aTask(id, { status: 'in-progress', agent: state });
  const merged = {
    ...anAgent(),
    pr: { number: 7, title: 'Fix', url: 'u', state: 'merged', head: 'a' },
  };
  const old = [
    agent('A-1', 'working'),
    agent('A-2', 'working'),
    agent('A-3', 'ready'),
    agent('A-4', 'launching'),
    agent('A-5', null),
    agent('A-6', 'merging'),
    agent('A-7', 'ready'),
    aTask('A-8', { status: 'done' }),
  ];
  const next = [
    agent('A-1', 'waiting'),
    agent('A-2', 'ready'),
    agent('A-3', 'working'),
    // The start of an agent has an effect of its own.
    agent('A-4', 'ready'),
    agent('A-5', 'ready'),
    aTask('A-6', { status: 'done', launch: merged }),
    aTask('A-7', { status: 'done' }),
    aTask('A-8', { status: 'done' }),
    // The page shows it for the first time.
    agent('A-9', 'waiting'),
  ];
  expect(changes(page(old), page(next))).toEqual([
    { what: 'waiting', id: 'A-1' },
    { what: 'ready', id: 'A-2' },
    { what: 'done', id: 'A-6', merged: true },
    { what: 'done', id: 'A-7', merged: false },
  ]);
});

test('a gauge is full or empty only when all or none is done', () => {
  const cells = [0, 1, 5, 19, 20].map((done) => filled(done, 20, 5));
  expect(cells).toEqual([0, 1, 1, 4, 5]);
});
