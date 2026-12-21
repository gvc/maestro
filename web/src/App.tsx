import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';

import { refusal, taskActions, type Action } from './actions';
import { drawChange, showLaunch, showNotice, showStarted, showView } from './cyber/effects';
import { Rain, useMoving } from './cyber/Idle';
import { Buttons, ProjectDetails, TaskDetails } from './Details';
import { Help } from './Help';
import { List, ProjectRow, TaskRow } from './List';
import { Ask } from './Modal';
import { PrPage, scrollPr } from './PrPage';
import { ProjectForm } from './ProjectForm';
import { post, taskPath, usePage } from './server';
import { EditTask, MoveTask, NewTask } from './TaskForms';
import { useTheme } from './theme';
import type { Page, Project, Task } from './types';
import { projectGroups, rowAt, taskGroups, VIEWS, viewOf, type View } from './views';

type Dialog =
  | { kind: 'help' }
  | { kind: 'ask'; question: string; yes: string; onYes: () => void }
  | { kind: 'newTask' }
  // The task stays in the dialog, so a form keeps its text when the task goes.
  | { kind: 'editTask' | 'moveTask'; task: Task }
  | { kind: 'newProject' }
  | { kind: 'editProject'; project: Project };

/** Where the user is. A reload of the page keeps it. */
interface Place {
  view: View;
  /** The project filter, or empty for all. */
  project: string;
  /** The ID of the selected task, or the name of the selected project. */
  selected: string;
}

const PLACE_KEY = 'maestro.place';
const PR_SCROLL = 80;

function usePlace(): [Place, (change: Partial<Place>) => void] {
  const [place, setPlace] = useState<Place>(() => {
    const start: Place = { view: 'tasks', project: '', selected: '' };
    try {
      return { ...start, ...JSON.parse(sessionStorage.getItem(PLACE_KEY) ?? '{}') };
    } catch {
      return start;
    }
  });
  useEffect(() => sessionStorage.setItem(PLACE_KEY, JSON.stringify(place)), [place]);
  const go = useCallback((change: Partial<Place>) => setPlace((p) => ({ ...p, ...change })), []);
  return [place, go];
}

export function App() {
  const { page, online } = usePage(drawChange);
  if (page) return <Main page={page} online={online} />;
  return <p className="loading">{online ? 'Reading the tasks…' : 'No answer from maestro web.'}</p>;
}

function Main({ page, online }: { page: Page; online: boolean }) {
  const [mode, toggleMode] = useTheme();
  const [place, go] = usePlace();
  const [dialog, setDialog] = useState<Dialog | null>(null);
  /** The open pull request: its task, and the commit that its page shows. */
  const [reading, setReading] = useState<{ id: string; head: string } | null>(null);
  const [notice, setNotice] = useState('');
  /** The tasks and projects whose action has not ended. */
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  /** The row to select when the server has sent it. */
  const [wanted, setWanted] = useState('');
  const filter = useRef<HTMLSelectElement>(null);

  const { view } = place;
  const { look } = page;
  const cyber = look === 'cyber';
  const moving = useMoving(cyber);
  useLayoutEffect(() => {
    document.documentElement.dataset.look = look;
  }, [look]);
  const lastView = useRef(view);
  useLayoutEffect(() => {
    if (lastView.current !== view) showView();
    lastView.current = view;
  }, [view]);
  useLayoutEffect(() => {
    if (notice) showNotice();
  }, [notice]);
  const active = page.projects.filter((p) => !p.archived);
  const project = active.some((p) => p.name === place.project) ? place.project : '';
  const groups = taskGroups(page, view, project);
  const tasks = groups.flatMap((g) => g.rows);
  const projects = view === 'projects' ? projectGroups(page).flatMap((g) => g.rows) : [];
  const ids = view === 'projects' ? projects.map((p) => p.name) : tasks.map((t) => t.id);

  // The selection follows its row. When the row goes, the one in its place gets the selection.
  const lastIndex = useRef(0);
  const index = rowAt(ids, place.selected, lastIndex.current);
  const selected = ids[index] ?? '';
  const isWanted = wanted !== '' && ids.includes(wanted);
  useEffect(() => {
    lastIndex.current = Math.max(0, index);
    if (isWanted) {
      go({ selected: wanted });
      setWanted('');
    } else if (selected && selected !== place.selected) go({ selected });
  }, [index, selected, place.selected, isWanted, wanted, go]);

  const task = tasks.find((t) => t.id === selected);
  const chosenProject = projects.find((p) => p.name === selected);
  const pr = task?.launch?.pr;
  const open = reading && task && pr && reading.id === task.id && task.can.pr ? reading : null;
  const actions = task ? taskActions(task, page.plugins, open?.head) : [];

  const select = (id: string) => {
    setNotice('');
    if (id !== reading?.id) setReading(null);
    go({ selected: id });
  };
  const show = (next: View) => {
    lastIndex.current = 0;
    setNotice('');
    setReading(null);
    go({ view: next, selected: '' });
  };
  const choose = (name: string) => {
    setReading(null);
    go({ project: name });
  };

  /** Runs `work` and says why it failed. */
  const attempt = async (id: string, work: () => Promise<unknown>) => {
    setNotice('');
    setBusy((old) => new Set(old).add(id));
    try {
      await work();
    } catch (e) {
      setNotice((e as Error).message);
    }
    setBusy((old) => new Set([...old].filter((other) => other !== id)));
  };

  /** Launches task `id`, or resumes its agent. */
  const start = (id: string, body: object) =>
    void attempt(id, async () => {
      showLaunch(id);
      await post(taskPath(id, 'start'), body);
      showStarted(id);
    });

  const run = ({ does, ask }: Action, t: Task) => {
    setNotice('');
    if ('open' in does) {
      if (does.open === 'edit') setDialog({ kind: 'editTask', task: t });
      else if (does.open === 'move') setDialog({ kind: 'moveTask', task: t });
      else setReading(open ? null : { id: t.id, head: t.launch?.pr?.head ?? '' });
      return;
    }
    const send = () => void attempt(t.id, () => post(taskPath(t.id, does.post), does.body));
    if (ask) setDialog({ kind: 'ask', ...ask, onYes: send });
    else if (does.post === 'start' && t.can.start !== 'focus') start(t.id, does.body ?? {});
    else send();
  };

  const switchLook = () => {
    setNotice('');
    // The server sends the page again with the new look.
    post('/api/look', { look: cyber ? 'plain' : 'cyber' }).catch((e) => setNotice(e.message));
  };

  const archive = (p: Project) =>
    void attempt(p.name, async () => {
      const path = `/api/projects/${encodeURIComponent(p.name)}/edit`;
      await post(path, { archived: !p.archived });
    });

  /** Goes to the new or moved task `id`, which the server may send a moment later. */
  const follow = (id: string, to: string, status: string) => {
    setReading(null);
    go({ view: viewOf(status), project: project && to });
    setWanted(id);
  };

  /** Does what `key` stands for, and reports whether it stands for something. */
  const press = (key: string): boolean => {
    const to = VIEWS.find((v) => v.key === key);
    if (to) show(to.view);
    else if (key === '?') setDialog({ kind: 'help' });
    else if (key === 'c') switchLook();
    else if (key === '/') filter.current?.focus();
    else if (key === 'Escape') {
      if (open) setReading(null);
      else choose('');
      setNotice('');
    } else if (key === 'j' || key === 'k' || key === 'ArrowDown' || key === 'ArrowUp') {
      const step = key === 'j' || key === 'ArrowDown' ? 1 : -1;
      const next = ids[index + step];
      if (open) scrollPr(step * PR_SCROLL);
      else if (next) select(next);
      // Enter then goes to the selected row, and not to a button that had the focus.
      if (!open) document.querySelector<HTMLElement>('.list')?.focus();
    } else if (key === 'N' || (key === 'n' && view === 'projects')) {
      setDialog({ kind: 'newProject' });
    } else if (key === 'n') {
      if (active.length > 0) setDialog({ kind: 'newTask' });
      else setNotice('Make a project first: press N.');
    } else if (chosenProject && key === 'e') {
      setDialog({ kind: 'editProject', project: chosenProject });
    } else if (chosenProject && key === 'a') archive(chosenProject);
    else if (key === 'o' && task?.can.pr && pr) window.open(pr.url, '_blank', 'noreferrer');
    else if (task) {
      const action = actions.find((a) => a.key === key);
      const why = action ? undefined : refusal(task, key, page.plugins);
      if (action) run(action, task);
      else if (why) setNotice(why);
      else return false;
    } else return false;
    return true;
  };

  const onKey = (e: KeyboardEvent) => {
    if (e.defaultPrevented || dialog || e.ctrlKey || e.metaKey || e.altKey) return;
    const on = (selector: string) => !!(e.target as Element).closest?.(selector);
    if (on('input:not([type=checkbox]), textarea, select, dialog')) return;
    // Enter on a focused button presses it.
    if (e.key === 'Enter' && (e.repeat || on('button, a, summary, input'))) return;
    if (press(e.key === 'Enter' ? 'enter' : e.key)) e.preventDefault();
  };
  // The window and the frame of a pull request keep one listener, which runs the last `onKey`.
  const latest = useRef(onKey);
  useLayoutEffect(() => {
    latest.current = onKey;
  });
  const listen = useCallback((e: KeyboardEvent) => latest.current(e), []);
  useEffect(() => {
    window.addEventListener('keydown', listen);
    return () => window.removeEventListener('keydown', listen);
  }, [listen]);

  const working = page.tasks.filter((t) => t.agent === 'working').length;
  const rain = cyber && moving && <Rain working={working} />;
  const close = () => setDialog(null);
  const buttons = {
    actions,
    busy: busy.has(selected),
    onRun: (action: Action) => task && run(action, task),
  };
  return (
    <div className="app">
      <header className="bar">
        <strong>maestro</strong>
        <nav aria-label="Views">
          {VIEWS.map((v) => (
            <button
              key={v.view}
              type="button"
              aria-current={v.view === view ? 'page' : undefined}
              onClick={() => show(v.view)}
            >
              <kbd>{v.key}</kbd> {v.title}
            </button>
          ))}
        </nav>
        {view !== 'projects' && (
          <select
            ref={filter}
            value={project}
            onChange={(e) => {
              choose(e.target.value);
              e.target.blur();
            }}
            onKeyDown={(e) => {
              if (e.key !== 'Escape') return;
              choose('');
              e.currentTarget.blur();
            }}
            aria-label="Project"
          >
            <option value="">All projects</option>
            {active.map((p) => (
              <option key={p.name}>{p.name}</option>
            ))}
          </select>
        )}
        <span className="space" />
        <button type="button" onClick={() => press('n')}>
          {view === 'projects' ? 'New project' : 'New task'} <kbd>n</kbd>
        </button>
        <button type="button" onClick={switchLook} aria-pressed={cyber}>
          Cyber <kbd>c</kbd>
        </button>
        <button
          type="button"
          onClick={toggleMode}
          aria-label={`Switch to ${mode === 'dark' ? 'light' : 'dark'} mode`}
          title={`Switch to ${mode === 'dark' ? 'light' : 'dark'} mode`}
        >
          {mode === 'dark' ? '☀' : '☾'}
        </button>
        <button type="button" onClick={() => press('?')} aria-label="Keys" title="Keys">
          ?
        </button>
      </header>
      {!online && <p className="banner">No connection to maestro web. The page tries again.</p>}
      {page.error && <p className="banner">{page.error}</p>}
      <main>
        {view === 'projects' ? (
          <List
            label="Projects"
            groups={projectGroups(page)}
            idOf={(p) => p.name}
            selected={selected}
            onSelect={select}
            empty={<p>No projects. Press n to add one.</p>}
            row={(p) => <ProjectRow project={p} />}
          >
            {rain}
          </List>
        ) : (
          <List
            label="Tasks"
            groups={groups}
            idOf={(t) => t.id}
            selected={selected}
            onSelect={select}
            empty={<p>No tasks here. Press n to make one.</p>}
            row={(t) => <TaskRow task={t} />}
          >
            {rain}
          </List>
        )}
        {open && task && pr ? (
          <PrPage
            key={task.id}
            task={task}
            pr={pr}
            head={open.head}
            look={look}
            mode={mode}
            onNewHead={(head) => setReading({ id: task.id, head })}
            onKey={listen}
            onClose={() => setReading(null)}
          >
            <Buttons {...buttons} actions={actions.filter((a) => a.key === 'm')} />
          </PrPage>
        ) : task ? (
          <TaskDetails
            key={task.id}
            task={task}
            projectCli={page.projects.find((p) => p.name === task.project)?.agentCli ?? 'claude'}
            onError={setNotice}
            {...buttons}
          />
        ) : chosenProject ? (
          <ProjectDetails
            key={chosenProject.name}
            project={chosenProject}
            onEdit={() => setDialog({ kind: 'editProject', project: chosenProject })}
            onArchive={() => archive(chosenProject)}
          />
        ) : (
          <div className="details" />
        )}
      </main>
      <div className="status" role="status">
        {notice && <p>{notice}</p>}
      </div>
      {dialog?.kind === 'help' && <Help plugins={page.plugins} onClose={close} />}
      {dialog?.kind === 'ask' && <Ask {...dialog} onClose={close} />}
      {dialog?.kind === 'newTask' && (
        <NewTask
          projects={active}
          project={project || task?.project || ''}
          status={view === 'backlog' ? 'backlog' : 'todo'}
          onMade={(id, to, status, launch) => {
            follow(id, to, status);
            if (launch) start(id, {});
          }}
          onClose={close}
        />
      )}
      {dialog?.kind === 'editTask' && (
        <EditTask
          task={page.tasks.find((t) => t.id === dialog.task.id) ?? dialog.task}
          projectCli={
            page.projects.find((p) => p.name === dialog.task.project)?.agentCli ?? 'claude'
          }
          onClose={close}
        />
      )}
      {dialog?.kind === 'moveTask' && (
        <MoveTask
          task={dialog.task}
          onMoved={(id, to) => follow(id, to, dialog.task.status)}
          onClose={close}
        />
      )}
      {(dialog?.kind === 'newProject' || dialog?.kind === 'editProject') && (
        <ProjectForm
          project={dialog.kind === 'editProject' ? dialog.project : undefined}
          onSaved={(name) => {
            if (view !== 'projects') show('projects');
            setWanted(name);
          }}
          onClose={close}
        />
      )}
    </div>
  );
}
