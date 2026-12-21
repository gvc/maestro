import { Fragment, useState } from 'react';

import { FormModal } from './Modal';
import { post } from './server';
import { AGENT_CLIS, cliTitle, type AgentCli, type Project } from './types';

interface Field {
  name: 'name' | 'repo' | 'prefix' | 'claudeConfigDir' | 'permissionMode' | 'model';
  label: string;
  placeholder: string;
  required?: boolean;
  /** Only the form of a new project, or only that of an existing one, has the field. */
  only?: 'new' | 'edit';
  /** Only Claude Code reads it. */
  claude?: boolean;
}

const FIELDS: Field[] = [
  { name: 'name', label: 'Name', placeholder: 'my-app', required: true, only: 'new' },
  { name: 'repo', label: 'Repo', placeholder: '~/code/my-app', required: true },
  { name: 'prefix', label: 'Prefix of the task IDs', placeholder: 'from the name' },
  {
    name: 'claudeConfigDir',
    label: 'Claude dir',
    placeholder: 'optional, e.g. ~/.claude-work',
    claude: true,
  },
  {
    name: 'permissionMode',
    label: 'Permissions',
    placeholder: 'optional, e.g. acceptEdits',
    claude: true,
  },
  { name: 'model', label: 'Model', placeholder: 'optional, e.g. opus', only: 'edit' },
];

/** The muted text of an empty field when the project runs `agent`. */
function placeholder(field: Field, agent: AgentCli): string {
  if (agent === 'claude') return field.placeholder;
  if (field.claude) return 'unused: Claude Code reads it';
  if (field.name === 'model') return `optional, default ${cliTitle(agent)}'s`;
  return field.placeholder;
}

interface ProjectFormProps {
  /** The project to edit. Without one, the form makes a project. */
  project?: Project;
  onSaved: (name: string) => void;
  onClose: () => void;
}

export function ProjectForm({ project, onSaved, onClose }: ProjectFormProps) {
  const fields = FIELDS.filter(({ only }) => only !== (project ? 'new' : 'edit'));
  const [start] = useState(() => ({
    ...Object.fromEntries(FIELDS.map(({ name }) => [name, project?.[name] ?? ''])),
    agent: project?.agentCli ?? 'claude',
    keepDoneDays: project?.keepDoneDays ? String(project.keepDoneDays) : '',
  }) as Record<Field['name'] | 'agent' | 'keepDoneDays', string>);
  const [mine, setMine] = useState(start);
  const set = (name: string, value: string) => setMine({ ...mine, [name]: value });
  const agent = mine.agent as AgentCli;

  const changed = Object.fromEntries(
    Object.entries(mine)
      .map(([name, value]) => [name, value.trim()] as const)
      .filter(([name, value]) => value !== start[name as Field['name']])
      .map(([name, value]) => [name, name === 'keepDoneDays' ? Number(value) : value]),
  );
  const dirty = Object.keys(changed).length > 0;
  const save = async () => {
    const name = project?.name ?? mine.name.trim();
    if (!project) await post('/api/projects', { name, repo: '', ...changed });
    else if (dirty) await post(`/api/projects/${encodeURIComponent(name)}/edit`, changed);
    onSaved(name);
  };
  return (
    <FormModal
      title={project ? `Edit ${project.name}` : 'New project'}
      save={project ? 'Save' : 'Create'}
      dirty={dirty}
      onSave={save}
      onClose={onClose}
    >
      {fields.map((field, i) => (
        <Fragment key={field.name}>
          <label>
            {field.name === 'repo' && project?.builtIn ? 'Folder (built-in)' : field.label}
            <input
              value={mine[field.name]}
              onChange={(e) => set(field.name, e.target.value)}
              placeholder={placeholder(field, agent)}
              // The built-in project keeps its folder.
              readOnly={field.name === 'repo' && project?.builtIn}
              required={field.required}
              spellCheck={false}
              autoCapitalize="off"
              {...(i === 0 ? { 'data-focus': true } : {})}
            />
          </label>
          {field.name === 'prefix' && (
            <label>
              Agent
              <select value={agent} onChange={(e) => set('agent', e.target.value)}>
                {AGENT_CLIS.map(({ cli, title }) => (
                  <option key={cli} value={cli}>
                    {title}
                  </option>
                ))}
              </select>
            </label>
          )}
        </Fragment>
      ))}
      {project && (
        <label>
          Days to keep done tasks
          <input
            type="number"
            min={1}
            value={mine.keepDoneDays}
            onChange={(e) => set('keepDoneDays', e.target.value)}
            placeholder="7"
          />
        </label>
      )}
    </FormModal>
  );
}
