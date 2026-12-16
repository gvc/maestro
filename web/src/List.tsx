import { useEffect, useRef, type ReactNode } from 'react';

import type { Project, Task } from './types';
import { AGENT_GLYPHS, PR_GLYPHS, type Group } from './views';

interface ListProps<T> {
  label: string;
  groups: Group<T>[];
  idOf: (row: T) => string;
  selected: string;
  onSelect: (id: string) => void;
  /** What the list shows when it has no rows. */
  empty: ReactNode;
  row: (row: T) => ReactNode;
}

/** The rows of a view under the titles of their groups. The keys of the page move the selection. */
export function List<T>({ label, groups, idOf, selected, onSelect, empty, row }: ListProps<T>) {
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current?.querySelector('[aria-selected=true]')?.scrollIntoView?.({ block: 'nearest' });
  }, [selected]);
  if (groups.length === 0) return <div className="list empty">{empty}</div>;
  return (
    <div
      ref={list}
      className="list"
      role="listbox"
      aria-label={label}
      tabIndex={0}
      aria-activedescendant={selected ? `row-${selected}` : undefined}
    >
      {groups.map(({ title, glyph, rows }) => (
        <div key={title} role="group" aria-label={title}>
          <h2 aria-hidden="true">
            {glyph} {title} <span className="count">{rows.length}</span>
          </h2>
          {rows.map((r) => {
            const id = idOf(r);
            return (
              <div
                key={id}
                id={`row-${id}`}
                role="option"
                aria-selected={id === selected}
                className="item"
                onClick={() => onSelect(id)}
              >
                {row(r)}
              </div>
            );
          })}
        </div>
      ))}
    </div>
  );
}

export function TaskRow({ task }: { task: Task }) {
  const { agent, launch } = task;
  const pr = launch?.pr;
  return (
    <>
      <span className="id">{task.id}</span>
      <span className="title">{task.title}</span>
      {pr && (
        <span className={`state ${pr.state}`}>
          {PR_GLYPHS[pr.state] ?? '?'} #{pr.number}
        </span>
      )}
      {agent && agent !== 'sleeping' && <AgentState agent={agent} />}
    </>
  );
}

export function AgentState({ agent }: { agent: string }) {
  return (
    <span className={`state ${agent}`}>
      {AGENT_GLYPHS[agent] ?? '?'} {agent}
    </span>
  );
}

export function ProjectRow({ project }: { project: Project }) {
  const open = (project.counts['in-progress'] ?? 0) + (project.counts.todo ?? 0);
  return (
    <>
      <span className="id">{project.prefix}</span>
      <span className="title">{project.name}</span>
      {open > 0 && <span className="state">{open} open</span>}
    </>
  );
}
