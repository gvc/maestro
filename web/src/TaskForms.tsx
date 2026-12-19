import { useRef, useState } from 'react';

import { FormModal } from './Modal';
import { post, taskPath } from './server';
import { AGENT_CLIS, cliTitle, type AgentCli, type Item, type Project, type Task } from './types';

interface Fields {
  title: string;
  description: string;
  checklist: Item[];
}

const FIELDS = ['title', 'description', 'checklist'] as const;

/** The fields as the server saves them. */
function clean({ title, description, checklist }: Fields): Fields {
  return {
    title: title.trim(),
    description: description.trim(),
    checklist: checklist
      .map(({ text, done }) => ({ text: text.trim(), done }))
      .filter((item) => item.text),
  };
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** The fields that the user changed since `start`, with what the task must still have, `from`. */
export function taskEdit(start: Fields, mine: Fields, from: Fields): Record<string, object> {
  const [a, b, c] = [clean(start), clean(mine), clean(from)];
  const changed = FIELDS.filter((name) => !same(a[name], b[name]));
  return Object.fromEntries(changed.map((name) => [name, { from: c[name], to: b[name] }]));
}

interface TaskFieldsProps {
  value: Fields;
  onChange: (value: Fields) => void;
}

function TaskFields({ value, onChange }: TaskFieldsProps) {
  return (
    <>
      <label>
        Title
        <input
          value={value.title}
          onChange={(e) => onChange({ ...value, title: e.target.value })}
          required
          data-focus
        />
      </label>
      <label>
        Description
        <textarea
          rows={9}
          value={value.description}
          onChange={(e) => onChange({ ...value, description: e.target.value })}
          placeholder="Markdown"
        />
      </label>
      <ChecklistField
        items={value.checklist}
        onChange={(checklist) => onChange({ ...value, checklist })}
      />
    </>
  );
}

interface ChecklistFieldProps {
  items: Item[];
  onChange: (items: Item[]) => void;
}

/** Enter adds an item below, and backspace in an empty item removes it. */
function ChecklistField({ items, onChange }: ChecklistFieldProps) {
  const list = useRef<HTMLUListElement>(null);
  const focus = (i: number) =>
    // The input shows up after React draws the change.
    requestAnimationFrame(() => {
      list.current?.querySelectorAll<HTMLElement>('input:not([type=checkbox])')[i]?.focus();
    });
  const add = (i: number) => {
    onChange(items.toSpliced(i, 0, { text: '', done: false }));
    focus(i);
  };
  const remove = (i: number) => {
    onChange(items.toSpliced(i, 1));
    focus(Math.max(0, i - 1));
  };
  const change = (i: number, item: Partial<Item>) =>
    onChange(items.map((old, at) => (at === i ? { ...old, ...item } : old)));
  return (
    <fieldset>
      <legend>Checklist</legend>
      <ul ref={list} className="items">
        {items.map((item, i) => (
          <li key={i}>
            <input
              type="checkbox"
              checked={item.done}
              onChange={(e) => change(i, { done: e.target.checked })}
              aria-label={`Item ${i + 1} is done`}
            />
            <input
              value={item.text}
              onChange={(e) => change(i, { text: e.target.value })}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !e.metaKey && !e.ctrlKey) {
                  e.preventDefault();
                  add(i + 1);
                } else if (e.key === 'Backspace' && !item.text) {
                  e.preventDefault();
                  remove(i);
                }
              }}
              aria-label={`Item ${i + 1}`}
            />
            <button type="button" onClick={() => remove(i)} aria-label={`Remove item ${i + 1}`}>
              ✕
            </button>
          </li>
        ))}
      </ul>
      <button type="button" onClick={() => add(items.length)}>
        Add item
      </button>
    </fieldset>
  );
}

interface AgentFieldProps {
  /** The CLI of the task's project. */
  project: AgentCli;
  value: AgentCli;
  onChange: (cli: AgentCli) => void;
  /** Why the CLI cannot change, if it cannot. */
  locked?: string;
}

/** The agent CLI of a task. The project's one says so. */
function AgentField({ project, value, onChange, locked }: AgentFieldProps) {
  return (
    <label title={locked}>
      Agent
      <select
        value={value}
        onChange={(e) => onChange(e.target.value as AgentCli)}
        disabled={!!locked}
      >
        {AGENT_CLIS.map(({ cli, title }) => (
          <option key={cli} value={cli}>
            {cli === project ? `${title} (the project's)` : title}
          </option>
        ))}
      </select>
    </label>
  );
}

interface NewTaskProps {
  /** The projects that take new tasks. */
  projects: Project[];
  project: string;
  status: 'todo' | 'backlog';
  /** `launch` is set when the new task starts at once. */
  onMade: (id: string, project: string, status: string, launch: boolean) => void;
  onClose: () => void;
}

export function NewTask({ projects, onMade, onClose, ...start }: NewTaskProps) {
  const [fields, setFields] = useState<Fields>({ title: '', description: '', checklist: [] });
  const [project, setProject] = useState(start.project || (projects[0]?.name ?? ''));
  const [status, setStatus] = useState<string>(start.status);
  // Until the user chooses one, the CLI is the project's.
  const [chosen, setChosen] = useState<AgentCli | null>(null);
  const projectCli = projects.find((p) => p.name === project)?.agentCli ?? 'claude';
  const agent = chosen ?? projectCli;
  const { title, description, checklist } = clean(fields);
  const save = async (launch: boolean) => {
    const texts = checklist.map((item) => item.text);
    // The project's CLI makes no override: the task follows its project.
    const own = agent === projectCli ? null : agent;
    const task = { project, title, description, checklist: texts, status, agent: own };
    onMade(await post<string>('/api/tasks', task), project, status, launch);
  };
  return (
    <FormModal
      title="New task"
      save="Create"
      dirty={!!title || !!description || checklist.length > 0}
      onSave={() => save(false)}
      second={{ save: 'Create and launch', onSave: () => save(true) }}
      onClose={onClose}
    >
      <TaskFields value={fields} onChange={setFields} />
      <div className="row">
        <label>
          Project
          <select value={project} onChange={(e) => setProject(e.target.value)}>
            {projects.map((p) => (
              <option key={p.name}>{p.name}</option>
            ))}
          </select>
        </label>
        <label>
          List
          <select value={status} onChange={(e) => setStatus(e.target.value)}>
            <option value="todo">Todo</option>
            <option value="backlog">Backlog</option>
          </select>
        </label>
        <AgentField project={projectCli} value={agent} onChange={setChosen} />
      </div>
    </FormModal>
  );
}

interface EditTaskProps {
  /** The task as it is now. Its agent may change it while the form is open. */
  task: Task;
  /** The CLI of the task's project. */
  projectCli: AgentCli;
  onClose: () => void;
}

/** Why the agent CLI of `task` cannot change now, if it cannot. */
function agentLocked(task: Task): string | undefined {
  if (task.launch) return `Its agent runs ${cliTitle(task.launch.agentCli)}.`;
  if (task.agent === 'launching') return 'It is launching.';
  return undefined;
}

export function EditTask({ task, projectCli, onClose }: EditTaskProps) {
  const [start] = useState<Fields & { agentCli: AgentCli | null }>(task);
  const [mine, setMine] = useState<Fields>(task);
  const [agent, setAgent] = useState<AgentCli>(task.agentCli ?? projectCli);
  const [over, setOver] = useState(false);
  const edit = taskEdit(start, mine, over ? task : start);
  // The project's CLI follows the project.
  const own = agent === projectCli ? null : agent;
  if (own !== start.agentCli) edit.agent = { from: over ? task.agentCli : start.agentCli, to: own };
  const changed = FIELDS.filter((name) => name in edit);
  const lost = changed.filter((name) => !same(clean(start)[name], clean(task)[name]));
  const dirty = Object.keys(edit).length > 0;
  const save = async () => {
    if (dirty) await post(taskPath(task.id, 'edit'), edit);
  };
  const locked = agentLocked(task);
  return (
    <FormModal
      title={`Edit ${task.id}`}
      save="Save"
      dirty={dirty}
      onSave={save}
      onClose={onClose}
      onError={
        lost.length > 0 && (
          <>
            {lost.map((name) => (
              <details key={name}>
                <summary>The {name} now</summary>
                <pre>{shown(task, name)}</pre>
              </details>
            ))}
            <label className="check">
              <input type="checkbox" checked={over} onChange={(e) => setOver(e.target.checked)} />
              Replace it with mine
            </label>
          </>
        )
      }
    >
      <TaskFields value={mine} onChange={setMine} />
      <div className="row">
        <AgentField
          project={projectCli}
          value={locked && task.launch ? task.launch.agentCli : agent}
          onChange={setAgent}
          locked={locked}
        />
      </div>
    </FormModal>
  );
}

function shown(task: Task, name: (typeof FIELDS)[number]): string {
  if (name !== 'checklist') return task[name];
  return task.checklist.map(({ text, done }) => `${done ? '✓' : '○'} ${text}`).join('\n');
}

interface MoveTaskProps {
  task: Task;
  onMoved: (id: string, project: string) => void;
  onClose: () => void;
}

export function MoveTask({ task, onMoved, onClose }: MoveTaskProps) {
  const [project, setProject] = useState(task.can.move[0] ?? '');
  const save = async () => {
    onMoved(await post<string>(taskPath(task.id, 'move'), { project }), project);
  };
  return (
    <FormModal
      title={`Move ${task.id} to another project`}
      save="Move"
      dirty={false}
      onSave={save}
      onClose={onClose}
    >
      <label>
        Project
        <select value={project} onChange={(e) => setProject(e.target.value)} data-focus>
          {task.can.move.map((name) => (
            <option key={name}>{name}</option>
          ))}
        </select>
      </label>
      <p className="muted">The task gets a new ID there.</p>
    </FormModal>
  );
}
