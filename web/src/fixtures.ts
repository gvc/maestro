// Data for the tests.

import type { Can, Launch, Look, Page, Plugin, Task } from './types';

const NOTHING: Can = {
  start: null,
  sleep: null,
  pr: false,
  merge: false,
  done: null,
  delete: null,
  move: [],
};

export function aTask(id: string, change: Partial<Omit<Task, 'can'>> & { can?: Partial<Can> }): Task {
  const cannot = Object.fromEntries(Object.keys(NOTHING).map((name) => [name, `no ${name}`]));
  return {
    id,
    project: 'a',
    title: `Title of ${id}`,
    status: 'todo',
    created: null,
    done: null,
    description: '',
    descriptionHtml: '',
    checklist: [],
    comments: [],
    issue: null,
    link: null,
    kept: false,
    agentCli: null,
    agent: null,
    launch: null,
    cannot,
    plugins: { grilling: `no grilling`, junji: `no junji`, auto: `no auto` },
    ...change,
    can: { ...NOTHING, ...change.can },
  };
}

export function anAgent(): Launch {
  return {
    agentCli: 'claude',
    temp: false,
    auto: false,
    branch: 'dev/a',
    worktree: '/w',
    agentError: null,
    stopped: null,
    pr: null,
    prError: null,
    prChecked: false,
    cleanup: null,
  };
}

/** The built-in plugins. */
export const PLUGINS: Plugin[] = [
  { name: 'grilling', key: 'g', label: 'grill', help: 'launch to grill' },
  { name: 'junji', key: 'J', label: 'junji', help: 'launch to plan' },
  { name: 'auto', key: 'A', label: 'auto', help: 'launch to work alone' },
];

export function page(tasks: Task[], look: Look = 'plain'): Page {
  const project = (name: string) => ({
    name,
    prefix: name.toUpperCase(),
    agentCli: 'claude' as const,
    repo: `~/${name}`,
    claudeConfigDir: '',
    permissionMode: '',
    model: '',
    keepDoneDays: 0,
    archived: false,
    backend: 'files' as const,
    builtIn: false,
    counts: {},
  });
  return { error: null, look, plugins: PLUGINS, projects: [project('a'), project('b')], tasks };
}
