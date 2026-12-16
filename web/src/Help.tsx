import { Modal } from './Modal';

const SECTIONS: [string, [string, string][]][] = [
  [
    'List',
    [
      ['1 2 3 5', 'open a view'],
      ['/', 'filter by project'],
      ['esc', 'show all projects'],
      ['↑ ↓, k j', 'select'],
      ['n', 'new task or project'],
      ['N', 'new project'],
      ['e', 'edit the task or project'],
      ['a', 'archive or restore a project'],
      ['c', 'cyber look on or off'],
      ['?', 'show or hide the keys'],
    ],
  ],
  [
    'Task',
    [
      ['enter', 'launch, show in Rex or resume'],
      ['g, J', 'launch to grill, to plan'],
      ['p', 'read the PR, or close it'],
      ['m', 'merge the PR'],
      ['s', 'put the agent to sleep'],
      ['d', 'mark done, or clean up'],
      ['D', 'delete the task or its worktree'],
      ['b, t', 'to backlog, to todo'],
      ['P', 'move to another project'],
    ],
  ],
  [
    'Forms and questions',
    [
      ['⌘ enter', 'save the form'],
      ['ctrl enter', 'create the task and launch it'],
      ['esc', 'cancel'],
      ['y', 'yes'],
      ['any other key', 'cancel the question'],
    ],
  ],
];

export function Help({ onClose }: { onClose: () => void }) {
  return (
    <Modal title="Keys" onClose={onClose}>
      <div className="help" onKeyDown={(e) => e.key === '?' && onClose()}>
        {SECTIONS.map(([title, keys]) => (
          <section key={title}>
            <h3>{title}</h3>
            <dl>
              {keys.map(([key, does]) => (
                <div key={key}>
                  <dt>
                    <kbd>{key}</kbd>
                  </dt>
                  <dd>{does}</dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
        <button type="button" onClick={onClose} data-focus>
          Close
        </button>
      </div>
    </Modal>
  );
}
