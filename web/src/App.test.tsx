import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';

import { App } from './App';
import { aTask, anAgent, page } from './fixtures';
import type { Look, Task } from './types';

/** The server: what it sends to the page, and what the page posts. */
let send: (tasks: Task[], look?: Look) => void;
let posts: [string, unknown][];
let answer: () => Response;
/** The system does not ask for less motion. */
let moves: boolean;

class Events {
  static CLOSED = 2;
  onmessage?: (e: { data: string }) => void;
  constructor() {
    send = (tasks, look) =>
      act(() => this.onmessage?.({ data: JSON.stringify(page(tasks, look)) }));
  }
  close() {}
}

beforeEach(() => {
  posts = [];
  moves = false;
  answer = () => Response.json(null);
  vi.stubGlobal('EventSource', Events);
  vi.stubGlobal('matchMedia', (query: string) => ({
    // jsdom cannot draw the noise of the cyber look.
    matches: query.includes('reduced-motion') && !moves,
    addEventListener() {},
    removeEventListener() {},
  }));
  vi.stubGlobal('fetch', async (path: string, init?: RequestInit) => {
    if (init?.method === 'POST') posts.push([path, JSON.parse(init.body as string)]);
    return answer();
  });
  // jsdom has no modal dialogs.
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  sessionStorage.clear();
  localStorage.clear();
  render(<App />);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.useRealTimers();
  Reflect.deleteProperty(document, 'startViewTransition');
});

const press = (key: string, on: Element = document.body) => fireEvent.keyDown(on, { key });
const settle = () => act(async () => {});
const selected = () => document.querySelector('.item[aria-selected=true]')?.textContent;

const todo = (id: string) => aTask(id, { can: { start: 'launch', delete: 'task' } });

test('the keys select and launch a task', async () => {
  send([todo('A-1'), todo('A-2')]);
  expect(selected()).toContain('A-1');
  press('j');
  expect(selected()).toContain('A-2');
  press('Enter');
  await settle();
  expect(posts).toEqual([['/api/tasks/A-2/start', {}]]);
});

test('the selection stays on its task, and never moves to a new one', () => {
  send([todo('A-1'), todo('A-2'), todo('A-3')]);
  press('j');
  send([todo('A-0'), todo('A-1'), todo('A-2'), todo('A-3')]);
  expect(selected()).toContain('A-2');
  send([todo('A-0'), todo('A-1'), todo('A-3')]);
  expect(selected()).toContain('A-3');
  send([todo('A-0'), todo('A-1'), todo('A-2'), todo('A-3')]);
  expect(selected()).toContain('A-3');
});

test('a question runs its action only on y', async () => {
  send([todo('A-1')]);
  press('D');
  press('n', screen.getByText('Cancel'));
  expect(screen.queryByRole('dialog')).toBeNull();
  press('D');
  press('y', screen.getByText('Cancel'));
  await settle();
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(posts).toEqual([['/api/tasks/A-1/delete', {}]]);
});

test('a key that does not apply says why, and so does the server', async () => {
  send([todo('A-1')]);
  press('m');
  expect(screen.getByRole('status').textContent).toBe('no merge');
  answer = () => Response.json({ error: 'A-1 is launching' }, { status: 409 });
  press('Enter');
  await settle();
  expect(screen.getByRole('status').textContent).toBe('A-1 is launching');
});

test('an edit that comes too late keeps the text, and can replace the new one', async () => {
  const task = (description: string) => aTask('A-1', { description });
  send([task('Old')]);
  press('e');
  const field = screen.getByLabelText<HTMLTextAreaElement>('Description');
  fireEvent.change(field, { target: { value: 'Mine' } });
  send([task('By the agent')]);
  expect(field.value).toBe('Mine');

  answer = () => Response.json({ error: 'the description changed' }, { status: 500 });
  fireEvent.click(screen.getByText('Save'));
  await settle();
  expect(screen.getByRole('alert').textContent).toContain('the description changed');
  fireEvent.click(screen.getByLabelText('Replace it with mine'));
  answer = () => Response.json(null);
  fireEvent.click(screen.getByText('Save'));
  await settle();
  const path = '/api/tasks/A-1/edit';
  expect(posts).toEqual([
    [path, { description: { from: 'Old', to: 'Mine' } }],
    [path, { description: { from: 'By the agent', to: 'Mine' } }],
  ]);
  expect(screen.queryByRole('dialog')).toBeNull();
});

test('esc closes a form at once, or at the second press when it has changes', () => {
  send([todo('A-1')]);
  const esc = () => fireEvent(screen.getByRole('dialog'), new Event('cancel', { cancelable: true }));
  press('e');
  esc();
  expect(screen.queryByRole('dialog')).toBeNull();
  press('e');
  fireEvent.change(screen.getByLabelText('Title'), { target: { value: 'Mine' } });
  esc();
  expect(screen.getByRole('dialog').textContent).toContain('Press esc again');
  esc();
  expect(screen.queryByRole('dialog')).toBeNull();
});

test('a new task gets the selection when the server sends it', async () => {
  send([todo('A-1')]);
  press('n');
  fireEvent.change(screen.getByLabelText('Title'), { target: { value: 'Sort' } });
  answer = () => Response.json('A-2');
  fireEvent.click(screen.getByText('Create'));
  await settle();
  expect(posts[0]?.[1]).toMatchObject({ project: 'a', title: 'Sort', status: 'todo' });
  expect(selected()).toContain('A-1');
  send([todo('A-1'), todo('A-2')]);
  expect(selected()).toContain('A-2');
});

test('a new task launches at once with ctrl+enter or its button, and not with ⌘ enter', async () => {
  const title = () => screen.getByLabelText('Title');
  const ways: [() => void, boolean][] = [
    [() => fireEvent.keyDown(title(), { key: 'Enter', ctrlKey: true }), true],
    [() => fireEvent.click(screen.getByText('Create and launch')), true],
    [() => fireEvent.keyDown(title(), { key: 'Enter', metaKey: true }), false],
  ];
  send([todo('A-1')]);
  answer = () => Response.json('A-2');
  for (const [submit, launches] of ways) {
    posts = [];
    press('n');
    fireEvent.change(title(), { target: { value: 'Sort' } });
    submit();
    await settle();
    const paths = posts.map(([path]) => path);
    expect(paths).toEqual(['/api/tasks', ...(launches ? ['/api/tasks/A-2/start'] : [])]);
    expect(screen.queryByRole('dialog')).toBeNull();
  }
});

test('a launch that fails after the create says why, and the form closes', async () => {
  send([todo('A-1')]);
  press('n');
  fireEvent.change(screen.getByLabelText('Title'), { target: { value: 'Sort' } });
  answer = () =>
    posts.length === 1
      ? Response.json('A-2')
      : Response.json({ error: 'launch A-2: no rex' }, { status: 500 });
  fireEvent.click(screen.getByText('Create and launch'));
  await settle();
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(screen.getByRole('status').textContent).toBe('launch A-2: no rex');
});

test('the open PR merges at the commit that the user reads', async () => {
  const withHead = (head: string) => {
    const pr = { number: 7, title: 'Fix', url: 'u', state: 'open', head };
    const launch = { ...anAgent(), pr };
    return aTask('A-1', { status: 'in-progress', launch, can: { pr: true, merge: true } });
  };
  send([withHead('one')]);
  press('p');
  await settle();
  const frame = screen.getByTitle('PR #7');
  expect(frame.getAttribute('src')).toBe('/api/tasks/A-1/pr?look=plain&mode=dark&head=one');
  send([withHead('two')]);
  expect(screen.getByText('Show them')).toBeTruthy();
  press('m');
  press('y', screen.getByText('Cancel'));
  await settle();
  expect(posts).toEqual([['/api/tasks/A-1/merge', { head: 'one' }]]);
  press('Escape');
  expect(screen.queryByTitle('PR #7')).toBeNull();
});

test('the mode follows the system until the user switches it', () => {
  send([]);
  const { dataset } = document.documentElement;
  expect(dataset.theme).toBe('dark');
  expect(localStorage.length).toBe(0);
  fireEvent.click(screen.getByLabelText('Switch to light mode'));
  expect(dataset.theme).toBe('light');
  expect(localStorage.getItem('maestro.theme')).toBe('light');
});

test('c asks for the other look, and the page takes the one that the server sends', async () => {
  const { dataset } = document.documentElement;
  send([todo('A-1')]);
  expect(dataset.look).toBe('plain');
  press('c');
  await settle();
  expect(posts).toEqual([['/api/look', { look: 'cyber' }]]);
  expect(dataset.look).toBe('plain');
  send([todo('A-1')], 'cyber');
  expect(dataset.look).toBe('cyber');
  press('c');
  await settle();
  expect(posts[1]).toEqual(['/api/look', { look: 'plain' }]);
});

test('only the cyber look has words for a launch and for a done task', async () => {
  const strip = () => document.querySelector('.strip')?.textContent ?? '';
  const done = (look: Look) => {
    send([todo('A-1'), aTask('A-2', { status: 'in-progress' })], look);
    send([todo('A-1'), aTask('A-2', { status: 'done', kept: true })], look);
  };
  done('plain');
  press('Enter');
  await settle();
  expect(strip()).toBe('');
  done('cyber');
  expect(strip()).toMatch(/A-2 DONE$/);
  let launched = (_: Response) => {};
  vi.stubGlobal('fetch', () => new Promise((resolve) => (launched = resolve)));
  press('Enter');
  expect(strip()).toMatch(/[A-Z] ?A-1$/);
  launched(Response.json(null));
  await settle();
  expect(strip()).toMatch(/A-1 RUNNING$/);
});

test('a page that comes during the sweep to another look is the one that stays', () => {
  moves = true;
  let draw = () => {};
  document.startViewTransition = ((update: () => void) => {
    draw = update;
    return { ready: Promise.resolve() };
  }) as typeof document.startViewTransition;
  send([todo('A-1')]);
  send([todo('A-1')], 'cyber');
  send([todo('A-1'), todo('A-2')], 'cyber');
  act(() => draw());
  expect(document.querySelectorAll('.item').length).toBe(2);
  expect(document.documentElement.dataset.look).toBe('cyber');
});

test('the idle motion runs only while the page has the focus', () => {
  vi.useFakeTimers();
  moves = true;
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  const focus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const moving = () => [
    'moving' in document.documentElement.dataset,
    document.querySelector('.rain') !== null,
  ];
  send([]);
  expect(moving()).toEqual([false, false]);
  send([], 'cyber');
  expect(moving()).toEqual([true, true]);
  focus.mockReturnValue(false);
  act(() => void vi.advanceTimersByTime(1000));
  expect(moving()).toEqual([false, false]);
});
