// What the server sends. `src/web/page.rs` has the same types.

export type Look = 'plain' | 'cyber';

/** The CLI that the agents of a project, or of a task, run. */
export type AgentCli = 'claude' | 'codex' | 'opencode';

/** Each CLI, by the name that it has on the page. */
export const AGENT_CLIS: readonly { cli: AgentCli; title: string }[] = [
  { cli: 'claude', title: 'Claude Code' },
  { cli: 'codex', title: 'Codex' },
  { cli: 'opencode', title: 'opencode' },
];

export const cliTitle = (cli: AgentCli) => AGENT_CLIS.find((c) => c.cli === cli)?.title ?? cli;

export interface Page {
  error: string | null;
  /** The look that the TUI and the pages of pull requests have too. */
  look: Look;
  /** The plugins that are on, in the order of their keys. */
  plugins: Plugin[];
  projects: Project[];
  tasks: Task[];
}

/** A key that launches a task with the rules of a plugin. */
export interface Plugin {
  name: string;
  key: string;
  label: string;
  /** Its line in the key help, as `launch to grill`. */
  help: string;
}

export interface Project {
  name: string;
  prefix: string;
  agentCli: AgentCli;
  repo: string;
  claudeConfigDir: string;
  permissionMode: string;
  model: string;
  /** Zero means the default. */
  keepDoneDays: number;
  archived: boolean;
  /** Where new tasks go. */
  backend: 'files' | 'github' | 'todoist';
  /** The built-in project, whose tasks run in empty folders. Its repo cannot change. */
  builtIn: boolean;
  /** How many tasks have each status. */
  counts: Partial<Record<string, number>>;
}

export interface Task {
  id: string;
  project: string;
  title: string;
  status: string;
  created: string | null;
  done: string | null;
  description: string;
  descriptionHtml: string;
  checklist: Item[];
  comments: Comment[];
  issue: { number: number; url: string; mine: boolean } | null;
  /** The address of the task in Todoist. */
  link: string | null;
  /** The done task is inside its keep period. */
  kept: boolean;
  /** The task's own agent CLI. Null follows the project. */
  agentCli: AgentCli | null;
  /** What its agent does: `working`, `waiting`, `ready`, `stopped`, `sleeping`, `launching`… */
  agent: string | null;
  launch: Launch | null;
  can: Can;
  /** Why the actions that are not in `can` do not apply now. */
  cannot: Partial<Record<keyof Can, string>>;
  /** For each plugin that is on, by name: null when the task can launch with it now, else why
   * not. */
  plugins: Partial<Record<string, string | null>>;
}

export interface Item {
  text: string;
  done: boolean;
}

export interface Comment {
  time: string;
  author: string;
  html: string;
}

export interface Launch {
  /** The CLI that the agent runs. */
  agentCli: AgentCli;
  /** A task of the built-in project: its worktree is a folder without git, with no branch or PR. */
  temp: boolean;
  /** `maestro start` launched the task. */
  auto: boolean;
  branch: string;
  worktree: string;
  agentError: string | null;
  stopped: { worktreeMissing: boolean; changes: number } | null;
  pr: Pr | null;
  prError: string | null;
  prChecked: boolean;
  cleanup: { running: boolean; error: string | null; kept: string } | null;
}

export interface Pr {
  number: number;
  title: string;
  url: string;
  state: string;
  /** The last commit. */
  head: string;
}

export interface Can {
  start: 'launch' | 'focus' | 'resume' | null;
  /** `ask` when the agent may be in the middle of a turn. */
  sleep: 'now' | 'ask' | null;
  pr: boolean;
  merge: boolean;
  done: 'mark' | 'cleanUp' | null;
  delete: 'task' | 'worktree' | null;
  /** The projects that the task can move to. */
  move: string[];
}
