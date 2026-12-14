// Package tui is maestro's terminal interface: the Tasks and Backlog views
// over the task store, where the user creates, moves, edits, launches and
// resumes tasks, merges their pull requests, and marks them done, the Done
// view of the tasks done lately, and the Stats view of the tokens and cost
// of each project's Claude Code sessions.
// A task moves between statuses, and, before it launches, between projects.
package tui

import (
	"cmp"
	"context"
	"errors"
	"fmt"
	"io"
	"maps"
	"os/exec"
	"slices"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"

	"maestro/internal/gh"
	"maestro/internal/launch"
	"maestro/internal/store"
)

// RefreshInterval is how often the TUI re-reads the task store.
const RefreshInterval = time.Second

// PRInterval is how often the TUI checks the pull request of each launched
// task. A task whose agent turns ready is checked at once.
const PRInterval = 30 * time.Second

// AgentInterval is how often the TUI checks that the agent of each
// launched task still runs. A task is also checked on sight and when its
// launch record names a new pane.
const AgentInterval = 5 * time.Second

// agentStopped is the agent state shown for a launched task whose agent
// pane is gone from Rex. Hooks never write it.
const agentStopped store.AgentState = "stopped"

// view is one tab of the TUI: the task statuses it shows, one group per
// status, top to bottom, or the stats.
type view struct {
	key   string
	name  string
	stats bool // the Stats view: no tasks, the token use of the projects
	// kept is the Done view: the done tasks still in their project's keep
	// period, the most recently done first.
	kept   bool
	groups []store.Status
	// newStatus is the status of a task created in this view; empty when
	// the view creates none.
	newStatus store.Status
	// moveKey moves the selected task from moveFrom to moveTo.
	moveKey          string
	moveFrom, moveTo store.Status
}

// views are the tabs. A done task shows in the Tasks view only while it
// has a launch record: its cleanup is pending, running, or stopped at a
// worktree with uncommitted work. It shows in the Done view for the keep
// period of its project, with or without a record.
var views = []view{
	{
		key: "1", name: "Tasks",
		groups:    []store.Status{store.StatusInProgress, store.StatusTodo, store.StatusDone},
		newStatus: store.StatusTodo,
		moveKey:   "b", moveFrom: store.StatusTodo, moveTo: store.StatusBacklog,
	},
	{
		key: "2", name: "Backlog",
		groups:    []store.Status{store.StatusBacklog},
		newStatus: store.StatusBacklog,
		moveKey:   "t", moveFrom: store.StatusBacklog, moveTo: store.StatusTodo,
	},
	{key: "3", name: "Done", kept: true, groups: []store.Status{store.StatusDone}},
	{key: "4", name: "Stats", stats: true},
}

// DefaultEditor opens task files when $EDITOR is empty.
const DefaultEditor = "vi"

// taskKey identifies a task across projects.
type taskKey struct{ project, id string }

func keyOf(t store.Task) taskKey { return taskKey{t.Project, t.ID} }

type tickMsg struct{}

// loadedMsg is the result of one store read: tasks, agent states and
// launch records. gen is the write generation when the read was requested;
// tick marks the reads of the refresh timer.
type loadedMsg struct {
	tasks    []store.Task
	agents   []store.Agent
	launches []store.Launch
	err      error
	gen      int
	tick     bool
}

// wroteMsg reports a finished action that may have changed the store: a
// create, a move, an editor run, a launch, a focus, a merge, a done mark
// or a cleanup.
type wroteMsg struct {
	err    error
	submit bool       // the write was the form's create or move
	task   store.Task // the created or moved task, for the task and move forms
	launch taskKey    // the launched task; zero for other actions
	resume taskKey    // the task whose resume ran; zero for other actions
	merged taskKey    // the task whose PR merge ran; zero for other actions
	// cleaned is the task whose cleanup ran, zero for other actions, and
	// cleanErr its error. It shows in the work line, not the error line.
	cleaned  taskKey
	cleanErr error
	// project is the added project and config the projects read back
	// from config.yml, for the project form.
	project string
	config  []store.Project
}

// prState is the last PR check of a launched task.
type prState struct {
	pr    gh.PR
	found bool
	err   error
	at    time.Time   // when the check started
	agent store.Agent // the task's agent state when the check started
}

// agentCheck is the last check of the agent of a launched task.
type agentCheck struct {
	check launch.Check
	err   error
	at    time.Time     // when the check started
	pane  store.RexPane // the record's pane when the check started
}

// checksMsg holds the results of one round of agent checks.
type checksMsg []checkResult

type checkResult struct {
	key   taskKey
	state agentCheck
}

// prsMsg holds the results of one round of PR checks.
type prsMsg []prResult

type prResult struct {
	key   taskKey
	state prState
}

// question is an open yes/no question about one task. y answers yes; any
// other key cancels.
type question struct {
	kind questionKind
	key  taskKey
	// mergeQuestion: the task's launch record and the PR to merge.
	rec store.Launch
	pr  gh.PR
	// doneQuestion: the task has a launch record, so its tab closes.
	launched bool
}

type questionKind int

const (
	noQuestion    questionKind = iota
	mergeQuestion              // merge the task's PR?
	doneQuestion               // mark the task done?
)

func (q question) open() bool { return q.kind != noQuestion }

// Launcher starts the agent of a task and shows the tab of a launched one.
type Launcher interface {
	// Launch gives a todo or backlog task its worktree, launch record and
	// agent tab, then sets it in progress.
	Launch(ctx context.Context, p store.Project, id string) (store.Launch, error)
	// Grill launches a todo or backlog task as Launch does, with an agent
	// that grills the user about the task before it builds.
	Grill(ctx context.Context, p store.Project, id string) (store.Launch, error)
	// Focus shows the agent tab of a launched task.
	Focus(ctx context.Context, l store.Launch) error
	// Check reports whether the agent of a launched task still runs and,
	// when it does not, what is left of its worktree.
	Check(ctx context.Context, l store.Launch) (launch.Check, error)
	// Resume gives a launched task whose agent stopped a new agent tab
	// that resumes its Claude session. It refuses while the agent runs.
	Resume(ctx context.Context, p store.Project, id string) (store.Launch, error)
	// PR returns the pull request of a launched task's branch, and false
	// when it has none.
	PR(ctx context.Context, l store.Launch) (gh.PR, bool, error)
	// OpenPR shows the pull request in a pane beside the task's agent, or
	// focuses that pane's tab when it is still open.
	OpenPR(ctx context.Context, l store.Launch, pr gh.PR) error
	// Merge merges the pull request.
	Merge(ctx context.Context, l store.Launch, pr gh.PR) error
	// Cleanup closes the tab of a done task and removes its worktree,
	// branch and launch record, as far as each is safe to remove.
	Cleanup(ctx context.Context, p store.Project, id string) error
}

// Time limits of the launcher's actions.
const (
	launchTimeout  = 2 * time.Minute
	focusTimeout   = 15 * time.Second
	checkTimeout   = 15 * time.Second
	prTimeout      = 30 * time.Second
	mergeTimeout   = time.Minute
	cleanupTimeout = 2 * time.Minute
)

// execFunc runs an interactive command while the TUI is suspended.
type execFunc func(*exec.Cmd, tea.ExecCallback) tea.Cmd

// Model is the TUI state. It reads the store on a timer. Writes run in
// commands and are followed by a fresh read.
type Model struct {
	store       *store.Store
	config      []store.Project
	interval    time.Duration
	editor      string
	execProcess execFunc
	launcher    Launcher
	// usage reads the transcripts of the Stats view; claudeDir is the
	// Claude config folder of projects that set none.
	usage         UsageReader
	claudeDir     string
	stats         statsState
	statsInterval time.Duration
	// theme is the Midori mode that matches the terminal background:
	// dark until the terminal reports a light one.
	theme theme

	tasks    []store.Task
	agents   map[taskKey]store.Agent
	launches map[taskKey]store.Launch
	// launching holds the tasks whose launch has not returned yet;
	// resuming the tasks whose resume has not returned yet.
	launching []taskKey
	resuming  []taskKey
	// spinFrame is the spinner frame those tasks show; spinTimer is set
	// while the timer of the next frame runs.
	spinFrame int
	spinTimer bool
	// checks holds the last agent check of each launched task;
	// agentChecking the tasks whose check has not returned.
	checks        map[taskKey]agentCheck
	agentChecking []taskKey
	agentInterval time.Duration
	// prs holds the last PR check of each launched task; prChecking the
	// tasks whose check has not returned; merging the tasks whose merge has
	// not returned.
	prs        map[taskKey]prState
	prChecking []taskKey
	merging    []taskKey
	// prOpened is the PR number whose pane this session opened, or tried
	// to open, on its own for each task.
	prOpened   map[taskKey]int
	prInterval time.Duration
	now        func() time.Time
	confirm    question
	// cleaning holds the done tasks whose cleanup has not returned;
	// cleanups the done tasks whose cleanup ran in this session, with its
	// error. A task in cleanups is not cleaned up again on its own: d
	// tries again.
	cleaning []taskKey
	cleanups map[taskKey]error
	loadErr  error
	loaded   bool
	// gen counts finished writes. A read requested before the last write
	// finished is stale and dropped.
	gen int

	// actionErr is the error of the last key or write. The next key
	// press clears it.
	actionErr error
	form      form
	// help is open while the key help replaces the list; helpTop is its
	// first line on screen.
	help    bool
	helpTop int
	// flights are the badges on their way to a tab or a row; lights the
	// tabs and rows lit after a landing; created the task the form
	// created, until a read shows it and its flight starts.
	flights []flight
	lights  []light
	created creation

	view     int
	filter   string // project name; empty shows every project
	selected taskKey
	selIndex int // index of the selected task in rows()
	offset   int // first list line on screen

	width, height int
}

// New returns the TUI model for the store. The project filter offers the
// projects of cfg and of every task on disk; new tasks go to projects of
// cfg or added with N, and only their tasks launch. editor is the $EDITOR
// command line; empty means DefaultEditor. A nil launcher refuses launches.
func New(s *store.Store, cfg store.Config, editor string, launcher Launcher) Model {
	if strings.TrimSpace(editor) == "" {
		editor = DefaultEditor
	}
	return Model{
		store:         s,
		config:        cfg.Projects,
		interval:      RefreshInterval,
		editor:        editor,
		execProcess:   tea.ExecProcess,
		launcher:      launcher,
		theme:         newTheme(true),
		prInterval:    PRInterval,
		agentInterval: AgentInterval,
		statsInterval: StatsInterval,
		now:           time.Now,
	}
}

// Default screen size, used until the terminal reports its size and when
// the output is not a terminal.
const (
	defaultWidth  = 80
	defaultHeight = 24
)

// Run starts the TUI on the given input and output and blocks until the
// user quits.
func Run(m Model, in io.Reader, out io.Writer) error {
	_, err := tea.NewProgram(m,
		tea.WithInput(in),
		tea.WithOutput(out),
		tea.WithWindowSize(defaultWidth, defaultHeight), // a terminal output overrides it
		tea.WithFPS(fps),
	).Run()
	return err
}

// Init loads the tasks, starts the refresh timer and asks the terminal for
// its background color, which picks the theme mode.
func (m Model) Init() tea.Cmd {
	return tea.Batch(loadTasks(m.store, m.gen, true), tea.RequestBackgroundColor)
}

func loadTasks(s *store.Store, gen int, tick bool) tea.Cmd {
	return func() tea.Msg {
		tasks, err := s.List()
		agents, agentErr := s.Agents()
		launches, launchErr := s.Launches()
		return loadedMsg{tasks, agents, launches, errors.Join(err, agentErr, launchErr), gen, tick}
	}
}

func tick(d time.Duration) tea.Cmd {
	return tea.Tick(d, func(time.Time) tea.Msg { return tickMsg{} })
}

// Update handles keys, paste, window size, terminal colors and focus, store
// reloads and finished writes.
func (m Model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	var cmd tea.Cmd
	switch msg := msg.(type) {
	case tea.WindowSizeMsg:
		m.width, m.height = msg.Width, msg.Height
	case tea.BackgroundColorMsg:
		m.theme = newTheme(msg.IsDark())
	case tea.FocusMsg:
		// The terminal may have switched between dark and light while
		// another window had focus.
		cmd = tea.RequestBackgroundColor
	case tea.KeyPressMsg:
		m.actionErr = nil
		if m.form.open() {
			cmd = m.formKey(msg)
			m.scrollForm()
			break
		}
		if m.confirm.open() {
			q := m.confirm
			m.confirm = question{}
			switch msg.String() {
			case "ctrl+c":
				return m, tea.Quit
			case "y":
				cmd = m.answer(q)
			}
			break
		}
		if m.help {
			switch msg.String() {
			case "ctrl+c":
				return m, tea.Quit
			case "?", "esc", "q":
				m.help = false
			case "up", "k":
				m.helpTop--
			case "down", "j":
				m.helpTop++
			}
			break
		}
		switch key := msg.String(); key {
		case "q", "ctrl+c":
			return m, tea.Quit
		case "?":
			m.help, m.helpTop = true, 0
		case "/":
			m.openFilterForm()
		case "esc":
			m.setFilter("")
		case "up", "k":
			m.move(-1)
		case "down", "j":
			m.move(1)
		case "n":
			m.openForm()
		case "N":
			m.form = form{kind: projectForm}
		case "P":
			m.openMoveForm()
		case "e":
			cmd = m.editSelected()
		case "enter":
			cmd = tea.Batch(m.enterSelected(), m.spin())
		case "g":
			cmd = tea.Batch(m.grillSelected(), m.spin())
		case "p":
			cmd = m.openPRSelected()
		case "m":
			m.askMerge()
		case "d":
			cmd = m.doneSelected()
		case views[m.view].moveKey:
			cmd = m.moveSelected()
		default:
			for i, v := range views {
				if key == v.key {
					m.setView(i)
				}
			}
			cmd = m.readStats()
		}
	case tea.PasteMsg:
		if m.form.open() && !m.form.busy {
			m.form.insert(msg.Content)
			m.refilter()
			m.scrollForm()
		}
	case tickMsg:
		return m, loadTasks(m.store, m.gen, true)
	case loadedMsg:
		if msg.tick {
			cmd = tick(m.interval)
		}
		if msg.gen < m.gen {
			break // read before the last write finished
		}
		anim := m.animate(msg.tasks)
		m.tasks, m.loadErr, m.loaded = msg.tasks, msg.err, true
		m.agents = make(map[taskKey]store.Agent, len(msg.agents))
		for _, a := range msg.agents {
			m.agents[taskKey{a.Project, a.ID}] = a
		}
		m.launches = make(map[taskKey]store.Launch, len(msg.launches))
		for _, l := range msg.launches {
			m.launches[taskKey{l.Project, l.ID}] = l
		}
		if !slices.Contains(m.projects(), m.filter) {
			m.filter = ""
		}
		m.cleanups = maps.Clone(m.cleanups)
		maps.DeleteFunc(m.cleanups, func(k taskKey, _ error) bool {
			_, launched := m.launches[k]
			return !launched // cleaned up: a new record starts afresh
		})
		m.reselect(m.selIndex)
		cmd = tea.Batch(cmd, m.checkPRs(), m.checkAgents(), m.startCleanups(), m.readStats(), anim)
	case frameMsg:
		cmd = m.advance()
	case spinMsg:
		cmd = m.turn()
	case statsMsg:
		m.stats.reports, m.stats.err = msg.reports, msg.err
		m.stats.reading, m.stats.read = false, true
	case checksMsg:
		checks := maps.Clone(m.checks)
		if checks == nil {
			checks = map[taskKey]agentCheck{}
		}
		for _, r := range msg {
			m.agentChecking = without(m.agentChecking, r.key)
			checks[r.key] = r.state
		}
		m.checks = checks
		// The PR check may have come first: its pane opens now.
		var cmds []tea.Cmd
		for _, r := range msg {
			cmds = append(cmds, m.autoOpenPR(r.key))
		}
		cmd = tea.Batch(cmds...)
	case prsMsg:
		prs := maps.Clone(m.prs)
		if prs == nil {
			prs = map[taskKey]prState{}
		}
		for _, r := range msg {
			m.prChecking = without(m.prChecking, r.key)
			prs[r.key] = r.state
		}
		m.prs = prs
		var cmds []tea.Cmd
		for _, r := range msg {
			t, ok := m.task(r.key)
			switch {
			case !ok || t.Status == store.StatusDone:
			case r.state.found && r.state.pr.State == gh.StateMerged:
				cmds = append(cmds, m.markDone(r.key))
			default:
				cmds = append(cmds, m.autoOpenPR(r.key))
			}
		}
		cmd = tea.Batch(cmds...)
	case wroteMsg:
		var anim tea.Cmd
		m.gen++
		if msg.err != nil {
			m.actionErr = msg.err
		}
		if msg.launch != (taskKey{}) {
			m.launching = without(m.launching, msg.launch)
		}
		if k := msg.resume; k != (taskKey{}) {
			// Check the agent again, and let its PR pane open again in
			// the new tab.
			m.resuming = without(m.resuming, k)
			m.checks = maps.Clone(m.checks)
			delete(m.checks, k)
			m.prOpened = maps.Clone(m.prOpened)
			delete(m.prOpened, k)
		}
		if msg.merged != (taskKey{}) {
			m.merging = without(m.merging, msg.merged)
			m.prs = maps.Clone(m.prs)
			delete(m.prs, msg.merged) // check it again
		}
		if msg.cleaned != (taskKey{}) {
			m.cleaning = without(m.cleaning, msg.cleaned)
			m.setCleanup(msg.cleaned, msg.cleanErr)
		}
		if msg.submit {
			m.form.busy = false
			switch {
			case msg.err != nil:
			case msg.project != "":
				// Show the new project: it has no tasks yet, and n now
				// preselects it. Its stats are read at the next refresh.
				m.form = form{}
				m.config = msg.config
				m.filter = msg.project
				m.offset = 0
				m.stats.at = time.Time{}
			default:
				if m.form.kind == taskForm {
					// The badge leaves the form's title line once a read
					// shows the task. A refresh read may have shown it
					// already.
					m.created = creation{key: keyOf(msg.task), from: m.formLine()}
					anim = m.animate(m.tasks)
				}
				m.form = form{}
				m.selected = keyOf(msg.task)
				if m.filter != "" && m.filter != msg.task.Project {
					m.filter = msg.task.Project
				}
			}
		}
		cmd = tea.Batch(loadTasks(m.store, m.gen, false), anim)
	}
	m.clampScroll()
	return m, cmd
}

// moveSelected moves the selected task with the active view's move key.
func (m *Model) moveSelected() tea.Cmd {
	t, ok := m.selectedTask()
	if !ok {
		return nil
	}
	v := views[m.view]
	if t.Status != v.moveFrom {
		m.actionErr = fmt.Errorf("%s is %s: only %s tasks move to %s",
			t.ID, lookOf(t.Status).word, lookOf(v.moveFrom).word, lookOf(v.moveTo).word)
		return nil
	}
	s, id, to := m.store, t.ID, v.moveTo
	return func() tea.Msg { return wroteMsg{err: s.SetStatus(id, to)} }
}

// openMoveForm opens the form that moves the selected task to another
// project.
func (m *Model) openMoveForm() {
	t, ok := m.selectedTask()
	if !ok {
		return
	}
	if err := m.moveRefusal(t); err != nil {
		m.actionErr = err
		return
	}
	i := slices.IndexFunc(m.config, func(p store.Project) bool { return p.Name != t.Project })
	m.form = newMoveForm(keyOf(t), i)
}

// moveRefusal says why task t cannot move to another project, or returns
// nil when it can: it is todo or backlog, not launched, and another
// project is configured. A launched task's worktree, branch and agent
// belong to its ID, which the move changes.
func (m Model) moveRefusal(t store.Task) error {
	k := keyOf(t)
	_, launched := m.launches[k]
	switch {
	case !launchable(t.Status):
		return fmt.Errorf("%s is %s: only todo and backlog tasks change project", t.ID, lookOf(t.Status).word)
	case slices.Contains(m.launching, k):
		return fmt.Errorf("%s is launching", t.ID)
	case launched:
		return fmt.Errorf("%s is launched: only tasks not launched change project", t.ID)
	case !slices.ContainsFunc(m.config, func(p store.Project) bool { return p.Name != t.Project }):
		return errors.New("no other project in config.yml: N adds one")
	}
	return nil
}

// enterSelected focuses the agent tab of the selected task when it has a
// launch record, resumes its agent when the agent stopped, and launches a
// task that has no record.
func (m *Model) enterSelected() tea.Cmd { return m.startSelected(false) }

// grillSelected launches the selected task, which has no launch record,
// with an agent that grills the user before it builds.
func (m *Model) grillSelected() tea.Cmd { return m.startSelected(true) }

// startSelected does what enter does, or with grill what g does.
func (m *Model) startSelected(grill bool) tea.Cmd {
	t, ok := m.selectedTask()
	if !ok {
		return nil
	}
	k := keyOf(t)
	if slices.Contains(m.launching, k) {
		m.actionErr = fmt.Errorf("%s is launching", t.ID)
		return nil
	}
	if slices.Contains(m.resuming, k) {
		m.actionErr = fmt.Errorf("%s is resuming", t.ID)
		return nil
	}
	if t.Status == store.StatusDone {
		m.actionErr = fmt.Errorf("%s is done", t.ID)
		return nil
	}
	if m.launcher == nil {
		m.actionErr = errors.New("launching is not set up")
		return nil
	}
	launcher := m.launcher
	if rec, ok := m.launches[k]; ok {
		if grill {
			m.actionErr = fmt.Errorf("%s is launched: g grills only at launch; ask its agent in its tab", t.ID)
			return nil
		}
		if c, stopped := m.stopped(k); stopped {
			if c.WorktreeMissing {
				m.actionErr = fmt.Errorf("%s: its worktree is missing: %s", t.ID, rec.Worktree)
				return nil
			}
			return m.resume(t)
		}
		return func() tea.Msg {
			ctx, cancel := context.WithTimeout(context.Background(), focusTimeout)
			defer cancel()
			if err := launcher.Focus(ctx, rec); err != nil {
				return wroteMsg{err: fmt.Errorf("focus %s: %w", rec.ID, err)}
			}
			return wroteMsg{}
		}
	}
	if !launchable(t.Status) {
		m.actionErr = fmt.Errorf("%s is %s: only todo and backlog tasks launch", t.ID, lookOf(t.Status).word)
		return nil
	}
	p, ok := m.project(t.Project)
	if !ok {
		m.actionErr = fmt.Errorf("project %s is not in config.yml: add it to launch its tasks", t.Project)
		return nil
	}
	m.launching = with(m.launching, k)
	id := t.ID
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), launchTimeout)
		defer cancel()
		start, verb := launcher.Launch, "launch"
		if grill {
			start, verb = launcher.Grill, "grill"
		}
		_, err := start(ctx, p, id)
		if err != nil {
			err = fmt.Errorf("%s %s: %w", verb, id, err)
		}
		return wroteMsg{err: err, launch: k}
	}
}

// resume gives the stopped task t a new agent in a command.
func (m *Model) resume(t store.Task) tea.Cmd {
	p, ok := m.project(t.Project)
	if !ok {
		m.actionErr = fmt.Errorf("project %s is not in config.yml: add it to resume its tasks", t.Project)
		return nil
	}
	k := keyOf(t)
	m.resuming = with(m.resuming, k)
	launcher := m.launcher
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), launchTimeout)
		defer cancel()
		_, err := launcher.Resume(ctx, p, k.id)
		if err != nil {
			err = fmt.Errorf("resume %s: %w", k.id, err)
		}
		return wroteMsg{err: err, resume: k}
	}
}

// project returns the configured project named name.
func (m Model) project(name string) (store.Project, bool) {
	i := slices.IndexFunc(m.config, func(p store.Project) bool { return p.Name == name })
	if i < 0 {
		return store.Project{}, false
	}
	return m.config[i], true
}

func launchable(s store.Status) bool {
	return s == store.StatusTodo || s == store.StatusBacklog
}

// with returns keys plus k, without changing keys.
func with(keys []taskKey, k taskKey) []taskKey {
	return append(slices.Clone(keys), k)
}

// without returns keys less k, without changing keys.
func without(keys []taskKey, k taskKey) []taskKey {
	return slices.DeleteFunc(slices.Clone(keys), func(x taskKey) bool { return x == k })
}

// checkPRs starts a PR check for each launched task that is due: never
// checked, checked prInterval ago or more, or whose agent turned ready
// since its last check. A task whose check or merge is running is skipped,
// and so is a done task.
func (m *Model) checkPRs() tea.Cmd {
	if m.launcher == nil {
		return nil
	}
	done := map[taskKey]bool{}
	for _, t := range m.tasks {
		done[keyOf(t)] = t.Status == store.StatusDone
	}
	now := m.now()
	var due []prResult
	for k := range m.launches {
		if done[k] || slices.Contains(m.prChecking, k) || slices.Contains(m.merging, k) {
			continue
		}
		last, checked := m.prs[k]
		a, ok := m.agents[k]
		turnedReady := ok && a.State == store.AgentReady && !sameAgent(a, last.agent)
		if !checked || now.Sub(last.at) >= m.prInterval || turnedReady {
			due = append(due, prResult{key: k, state: prState{at: now, agent: a}})
		}
	}
	if len(due) == 0 {
		return nil
	}
	slices.SortFunc(due, func(a, b prResult) int { return compareKeys(a.key, b.key) })
	recs := make([]store.Launch, len(due))
	for i, r := range due {
		recs[i] = m.launches[r.key]
		m.prChecking = with(m.prChecking, r.key)
	}
	launcher := m.launcher
	return func() tea.Msg {
		for i, rec := range recs {
			ctx, cancel := context.WithTimeout(context.Background(), prTimeout)
			s := &due[i].state
			s.pr, s.found, s.err = launcher.PR(ctx, rec)
			cancel()
		}
		return prsMsg(due)
	}
}

// compareKeys orders tasks by project, then ID.
func compareKeys(a, b taskKey) int {
	return cmp.Or(strings.Compare(a.project, b.project), strings.Compare(a.id, b.id))
}

// checkAgents starts a check of the agent of each launched task that is
// due: never checked, checked for another pane than its record's, or
// checked agentInterval ago or more. Done tasks, and tasks whose launch,
// resume or check is running, are skipped.
func (m *Model) checkAgents() tea.Cmd {
	if m.launcher == nil {
		return nil
	}
	now := m.now()
	var due []checkResult
	for k, rec := range m.launches {
		t, ok := m.task(k)
		if !ok || t.Status == store.StatusDone || slices.Contains(m.launching, k) ||
			slices.Contains(m.resuming, k) || slices.Contains(m.agentChecking, k) {
			continue
		}
		last, checked := m.checks[k]
		if !checked || last.pane != rec.Rex || now.Sub(last.at) >= m.agentInterval {
			due = append(due, checkResult{key: k, state: agentCheck{at: now, pane: rec.Rex}})
		}
	}
	if len(due) == 0 {
		return nil
	}
	slices.SortFunc(due, func(a, b checkResult) int { return compareKeys(a.key, b.key) })
	recs := make([]store.Launch, len(due))
	for i, r := range due {
		recs[i] = m.launches[r.key]
		m.agentChecking = with(m.agentChecking, r.key)
	}
	launcher := m.launcher
	return func() tea.Msg {
		for i, rec := range recs {
			ctx, cancel := context.WithTimeout(context.Background(), checkTimeout)
			s := &due[i].state
			s.check, s.err = launcher.Check(ctx, rec)
			cancel()
		}
		return checksMsg(due)
	}
}

// stopped returns the last check of task k when it says that the agent
// of the task's current launch record does not run.
func (m Model) stopped(k taskKey) (launch.Check, bool) {
	c, checked := m.checks[k]
	rec, launched := m.launches[k]
	if !checked || !launched || c.err != nil || c.pane != rec.Rex || c.check.Running {
		return launch.Check{}, false
	}
	return c.check, true
}

// running reports whether the last check of task k says that the agent
// of the task's current launch record runs.
func (m Model) running(k taskKey) bool {
	c, checked := m.checks[k]
	rec, launched := m.launches[k]
	return checked && launched && c.err == nil && c.pane == rec.Rex && c.check.Running
}

// agentState is the agent state shown for task k: stopped when its last
// check says so, else what its hooks wrote, if anything.
func (m Model) agentState(k taskKey) store.AgentState {
	if _, stopped := m.stopped(k); stopped {
		return agentStopped
	}
	return m.agents[k].State
}

// sameAgent reports whether a and b are the same agent state record.
// Times parsed from separate reads differ under ==, so Since uses Equal.
func sameAgent(a, b store.Agent) bool {
	return a.State == b.State && a.Event == b.Event && a.SessionID == b.SessionID && a.Since.Equal(b.Since)
}

// autoOpenPR opens the PR pane of task k once per PR: when its agent runs
// and is ready, its PR is open, and neither the record nor this session
// opened a pane for that PR. Done tasks get none.
func (m *Model) autoOpenPR(k taskKey) tea.Cmd {
	st, checked := m.prs[k]
	rec, launched := m.launches[k]
	if !checked || !launched || !st.found || st.pr.State != gh.StateOpen || m.agents[k].State != store.AgentReady {
		return nil
	}
	if t, ok := m.task(k); !ok || t.Status == store.StatusDone || !m.running(k) {
		return nil
	}
	if rec.PR.Number == st.pr.Number || m.prOpened[k] == st.pr.Number {
		return nil
	}
	m.prOpened = maps.Clone(m.prOpened)
	if m.prOpened == nil {
		m.prOpened = map[taskKey]int{}
	}
	m.prOpened[k] = st.pr.Number
	return m.openPR(rec, st.pr)
}

func (m Model) openPR(rec store.Launch, pr gh.PR) tea.Cmd {
	launcher := m.launcher
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), focusTimeout)
		defer cancel()
		if err := launcher.OpenPR(ctx, rec, pr); err != nil {
			return wroteMsg{err: fmt.Errorf("PR pane %s: %w", rec.ID, err)}
		}
		return wroteMsg{}
	}
}

// selectedPR returns the selected task's launch record and PR, or sets
// the action error and returns false.
func (m *Model) selectedPR() (store.Launch, gh.PR, bool) {
	t, ok := m.selectedTask()
	if !ok {
		return store.Launch{}, gh.PR{}, false
	}
	k := keyOf(t)
	rec, launched := m.launches[k]
	st, checked := m.prs[k]
	switch {
	case t.Status == store.StatusDone:
		m.actionErr = fmt.Errorf("%s is done", t.ID)
	case !launched:
		m.actionErr = fmt.Errorf("%s is not launched", t.ID)
	case !checked:
		m.actionErr = fmt.Errorf("%s: its PR is not checked yet", t.ID)
	case !st.found:
		m.actionErr = fmt.Errorf("%s has no PR", t.ID)
	default:
		return rec, st.pr, true
	}
	return store.Launch{}, gh.PR{}, false
}

// openPRSelected opens, or focuses, the PR pane of the selected task.
func (m *Model) openPRSelected() tea.Cmd {
	if m.launcher == nil {
		return nil
	}
	rec, pr, ok := m.selectedPR()
	if !ok {
		return nil
	}
	if _, stopped := m.stopped(taskKey{rec.Project, rec.ID}); stopped {
		m.actionErr = fmt.Errorf("%s: its agent is stopped: enter resumes it", rec.ID)
		return nil
	}
	return m.openPR(rec, pr)
}

// askMerge opens the merge question for the selected task's open PR.
func (m *Model) askMerge() {
	if m.launcher == nil {
		return
	}
	rec, pr, ok := m.selectedPR()
	if !ok {
		return
	}
	k := taskKey{rec.Project, rec.ID}
	switch {
	case slices.Contains(m.merging, k):
		m.actionErr = fmt.Errorf("%s: PR #%d is merging", rec.ID, pr.Number)
	case pr.State != gh.StateOpen:
		m.actionErr = fmt.Errorf("%s: PR #%d is %s", rec.ID, pr.Number, prLook(pr).word)
	case pr.IsDraft:
		m.actionErr = fmt.Errorf("%s: PR #%d is a draft", rec.ID, pr.Number)
	default:
		m.confirm = question{kind: mergeQuestion, key: k, rec: rec, pr: pr}
	}
}

// answer runs the action of a question answered yes.
func (m *Model) answer(q question) tea.Cmd {
	switch q.kind {
	case mergeQuestion:
		return m.merge(q)
	case doneQuestion:
		return m.markDone(q.key)
	}
	return nil
}

// merge merges the PR of an answered merge question.
func (m *Model) merge(c question) tea.Cmd {
	m.merging = with(m.merging, c.key)
	launcher := m.launcher
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), mergeTimeout)
		defer cancel()
		err := launcher.Merge(ctx, c.rec, c.pr)
		if err != nil {
			err = fmt.Errorf("merge %s: %w", c.rec.ID, err)
		}
		return wroteMsg{err: err, merged: c.key}
	}
}

// doneSelected asks to mark the selected in-progress task done. On a done
// task that still has a launch record, it runs the cleanup again.
func (m *Model) doneSelected() tea.Cmd {
	t, ok := m.selectedTask()
	if !ok {
		return nil
	}
	k := keyOf(t)
	_, launched := m.launches[k]
	switch {
	case t.Status == store.StatusDone && launched:
		if slices.Contains(m.cleaning, k) {
			m.actionErr = fmt.Errorf("%s is cleaning up", t.ID)
			return nil
		}
		return m.cleanUp(t)
	case t.Status != store.StatusInProgress:
		m.actionErr = fmt.Errorf("%s is %s: only in progress tasks are marked done", t.ID, lookOf(t.Status).word)
	case slices.Contains(m.launching, k):
		m.actionErr = fmt.Errorf("%s is launching", t.ID)
	case slices.Contains(m.resuming, k):
		m.actionErr = fmt.Errorf("%s is resuming", t.ID)
	default:
		m.confirm = question{kind: doneQuestion, key: k, launched: launched}
	}
	return nil
}

// markDone sets task k done. The read after the write starts its cleanup.
func (m Model) markDone(k taskKey) tea.Cmd {
	s := m.store
	return func() tea.Msg {
		if err := s.SetStatus(k.id, store.StatusDone); err != nil {
			return wroteMsg{err: fmt.Errorf("done %s: %w", k.id, err)}
		}
		return wroteMsg{}
	}
}

// startCleanups cleans up each done task that has a launch record and
// that this session has not cleaned up yet. A cleanup that failed, or that
// kept a worktree, waits for d.
func (m *Model) startCleanups() tea.Cmd {
	if m.launcher == nil {
		return nil
	}
	var cmds []tea.Cmd
	for _, t := range m.tasks {
		k := keyOf(t)
		_, launched := m.launches[k]
		_, tried := m.cleanups[k]
		if t.Status == store.StatusDone && launched && !tried && !slices.Contains(m.cleaning, k) {
			cmds = append(cmds, m.cleanUp(t))
		}
	}
	return tea.Batch(cmds...)
}

// cleanUp runs the cleanup of done task t in a command.
func (m *Model) cleanUp(t store.Task) tea.Cmd {
	k := keyOf(t)
	if m.launcher == nil {
		m.actionErr = errors.New("cleaning up is not set up")
		return nil
	}
	p, ok := m.project(t.Project)
	if !ok {
		m.setCleanup(k, fmt.Errorf("project %s is not in config.yml: add it to clean up its tasks", t.Project))
		return nil
	}
	m.cleaning = with(m.cleaning, k)
	launcher := m.launcher
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), cleanupTimeout)
		defer cancel()
		return wroteMsg{cleaned: k, cleanErr: launcher.Cleanup(ctx, p, k.id)}
	}
}

// setCleanup records that the cleanup of task k ran, with its error.
func (m *Model) setCleanup(k taskKey, err error) {
	m.cleanups = maps.Clone(m.cleanups)
	if m.cleanups == nil {
		m.cleanups = map[taskKey]error{}
	}
	m.cleanups[k] = err
}

// editSelected opens the selected task's file in the editor. The TUI
// suspends until the editor exits, then reads the store again.
func (m Model) editSelected() tea.Cmd {
	t, ok := m.selectedTask()
	if !ok {
		return nil
	}
	return m.execProcess(editorCommand(m.editor, m.store.TaskPath(t.Project, t.ID)), func(err error) tea.Msg {
		if err != nil {
			err = fmt.Errorf("editor: %w", err)
		}
		return wroteMsg{err: err}
	})
}

// editorCommand runs the editor command line through sh, so it may carry
// arguments, with path as its last argument.
func editorCommand(editor, path string) *exec.Cmd {
	return exec.Command("sh", "-c", editor+` "$1"`, "sh", path)
}

// openForm opens the new-task form for the status of the active view. The
// Done and Stats views have none.
func (m *Model) openForm() {
	if views[m.view].newStatus == "" {
		return
	}
	if len(m.config) == 0 {
		m.actionErr = errors.New("no projects in config.yml: N adds one")
		return
	}
	m.form = newTaskForm(views[m.view].newStatus, m.preselectedProject())
}

// preselectedProject returns the index in m.config of the filter's
// project, else of the selected task's project, else 0.
func (m Model) preselectedProject() int {
	names := []string{m.filter}
	if t, ok := m.selectedTask(); ok {
		names = append(names, t.Project)
	}
	for _, name := range names {
		i := slices.IndexFunc(m.config, func(p store.Project) bool { return p.Name == name })
		if i >= 0 {
			return i
		}
	}
	return 0
}

// formKey handles a key while the form is open.
func (m *Model) formKey(msg tea.KeyPressMsg) tea.Cmd {
	f := &m.form
	key := msg.String()
	if key == "ctrl+c" {
		return tea.Quit
	}
	if f.busy {
		return nil
	}
	switch key {
	case "esc":
		if f.kind == filterForm {
			m.setFilter(f.before)
		}
		m.form = form{}
	case "enter":
		return m.submitForm()
	case "tab", "down":
		f.moveFocus(1)
	case "shift+tab", "up":
		f.moveFocus(-1)
	case "left", "right":
		if !f.field().picker {
			f.moveCursor(key)
			break
		}
		delta := 1
		if key == "left" {
			delta = -1
		}
		m.cycleProject(delta)
	case "alt+left", "alt+right", "alt+b", "alt+f", "ctrl+a", "ctrl+e":
		f.moveCursor(key)
	case "backspace", "alt+backspace", "ctrl+w", "alt+delete", "alt+d":
		f.erase(key)
		m.refilter()
	default:
		if msg.Mod&(tea.ModCtrl|tea.ModAlt|tea.ModMeta|tea.ModSuper|tea.ModHyper) == 0 {
			f.insert(msg.Text)
			m.refilter()
		}
	}
	return nil
}

// scrollForm stores where each field of the form starts on screen, so the
// next screen scrolls from there.
func (m *Model) scrollForm() {
	width, _ := m.size()
	rows := m.formRows()
	for i, fd := range m.form.kind.fields() {
		in := &m.form.inputs[i]
		if fd.picker {
			_, _, in.start = in.layout(fieldWidth(fd, width))
			continue
		}
		_, _, _, in.top = in.box(fieldWidth(fd, width), rows[i])
	}
}

// maxFieldRows is the most lines a text field of the form takes. A longer
// field scrolls with its cursor.
const maxFieldRows = 6

// formRows returns the number of lines each field of the open form takes:
// one per wrapped line of a text field, up to maxFieldRows, and one for
// the project picker. When the form does not fit above the list's last
// row, the other fields give up lines first, the longest first, then the
// focused one, down to one line each. With no form open, it returns nil.
func (m Model) formRows() []int {
	f := m.form
	if !f.open() {
		return nil
	}
	width, height := m.size()
	fields := f.kind.fields()
	rows := make([]int, len(fields))
	total := 0
	for i, fd := range fields {
		rows[i] = 1
		if !fd.picker {
			w := fieldWidth(fd, width)
			rows[i] = min(len(wrap(f.inputs[i].value, graphemes(f.inputs[i].value), w)), maxFieldRows)
		}
		total += rows[i]
	}
	room := height - headerRows - 1 - minListRows
	if m.errText() != "" {
		room--
	}
	for ; total > room; total-- {
		j := -1
		for i, r := range rows {
			if i != f.focus && r > 1 && (j < 0 || r > rows[j]) {
				j = i
			}
		}
		if j < 0 {
			if rows[f.focus] <= 1 {
				break
			}
			j = f.focus
		}
		rows[j]--
	}
	return rows
}

// refilter chooses the form's project again after its filter text
// changed: the best match, or, with no filter, the unfiltered choice.
func (m *Model) refilter() {
	f := &m.form
	if !f.field().picker {
		return
	}
	if f.value(f.picker()) == "" {
		f.project = f.unfiltered
		m.previewFilter()
		return
	}
	f.project = -1
	if matches := m.pickerMatches(); len(matches) > 0 {
		f.project = matches[0]
	}
	m.previewFilter()
}

// cycleProject moves the form's project choice by delta among the
// projects that match its filter, wrapping around.
func (m *Model) cycleProject(delta int) {
	f := &m.form
	matches := m.pickerMatches()
	if len(matches) == 0 {
		return
	}
	i := max(slices.Index(matches, f.project), 0)
	f.project = matches[(i+delta+len(matches))%len(matches)]
	if f.value(f.picker()) == "" {
		f.unfiltered = f.project
	}
	m.previewFilter()
}

// pickerOptions returns the projects the form's project field offers: the
// filter form's options, or the configured projects.
func (m Model) pickerOptions() []store.Project {
	if m.form.kind == filterForm {
		return m.form.options
	}
	return m.config
}

// pickerMatches returns the indexes in pickerOptions of the projects that
// match the filter text of the form's project field, best first. The move
// form leaves out the task's own project.
func (m Model) pickerMatches() []int {
	f := m.form
	matches := matchProjects(f.inputs[f.picker()].value, m.pickerOptions())
	if f.kind != moveForm {
		return matches
	}
	return slices.DeleteFunc(matches, func(i int) bool { return m.config[i].Name == f.task.project })
}

// openFilterForm opens the form that filters the views by project. It
// offers every project of the filter, the configured ones and those with
// tasks on disk, and starts on All.
func (m *Model) openFilterForm() {
	var ps []store.Project
	for _, name := range m.projects() {
		p, ok := m.project(name)
		if !ok {
			p = store.Project{Name: name} // tasks on disk, no config: no prefix
		}
		ps = append(ps, p)
	}
	m.form = newFilterForm(ps, m.filter)
	m.previewFilter()
}

// previewFilter shows the filter form's choice in the views while the
// form is open. With no match, the views keep the last choice.
func (m *Model) previewFilter() {
	if f := m.form; f.kind == filterForm && f.project >= 0 {
		m.setFilter(f.options[f.project].Name)
	}
}

// submitForm creates the task or project of the form, or moves its task,
// in a command. The form stays open, ignoring keys, until the write
// finishes.
func (m *Model) submitForm() tea.Cmd {
	switch m.form.kind {
	case projectForm:
		return m.submitProject()
	case moveForm:
		return m.submitMove()
	case filterForm:
		if m.form.project < 0 {
			m.actionErr = fmt.Errorf("no project matches %q", m.form.value(filterProject))
			return nil
		}
		m.form = form{} // the preview already set the filter
		return nil
	}
	f := &m.form
	title := f.value(taskTitle)
	if title == "" {
		m.actionErr = errors.New("title is required")
		return nil
	}
	if f.project < 0 {
		m.actionErr = fmt.Errorf("no project matches %q", f.value(taskProject))
		return nil
	}
	f.busy = true
	s, p, description, status := m.store, m.config[f.project], f.inputs[taskDescription].value, f.status
	return func() tea.Msg {
		t, err := s.Create(p, title, description, status)
		return wroteMsg{err: err, submit: true, task: t}
	}
}

// submitMove moves the task of the move form to the chosen project in a
// command. The task gets the ID of its new project.
func (m *Model) submitMove() tea.Cmd {
	f := &m.form
	if f.project < 0 {
		m.actionErr = fmt.Errorf("no project matches %q", f.value(moveProject))
		return nil
	}
	f.busy = true
	s, k, to := m.store, f.task, m.config[f.project]
	return func() tea.Msg {
		t, err := s.Move(k.project, k.id, to)
		if err != nil {
			err = fmt.Errorf("move %s: %w", k.id, err)
		}
		return wroteMsg{err: err, submit: true, task: t}
	}
}

// submitProject adds the project of the form to config.yml in a command.
func (m *Model) submitProject() tea.Cmd {
	f := &m.form
	p := store.Project{
		Name:            f.value(projectName),
		Repo:            f.value(projectRepo),
		Prefix:          strings.ToUpper(f.value(projectPrefix)),
		ClaudeConfigDir: f.value(projectClaudeDir),
		PermissionMode:  f.value(projectPermissions),
	}
	switch {
	case p.Name == "":
		m.actionErr = errors.New("name is required")
		return nil
	case p.Repo == "":
		m.actionErr = errors.New("repo is required")
		return nil
	}
	f.busy = true
	s := m.store
	return func() tea.Msg {
		cfg, err := s.AddProject(p)
		if err != nil {
			return wroteMsg{err: fmt.Errorf("add project %s: %w", p.Name, err), submit: true}
		}
		return wroteMsg{submit: true, project: p.Name, config: cfg.Projects}
	}
}

// projects returns the sorted names of the configured projects and of the
// projects that hold tasks.
func (m Model) projects() []string {
	var ps []string
	for _, p := range m.config {
		ps = append(ps, p.Name)
	}
	for _, t := range m.tasks {
		ps = append(ps, t.Project)
	}
	slices.Sort(ps)
	return slices.Compact(ps)
}

// group is the tasks of one status in the current view and filter.
type group struct {
	status store.Status
	tasks  []store.Task
}

// groups returns the non-empty groups of the current view, in view order.
// Inside a group, tasks keep the store order: project, then ID number. The
// Done view lists the most recently done first.
func (m Model) groups() []group {
	v := views[m.view]
	var gs []group
	for _, status := range v.groups {
		g := group{status: status}
		for _, t := range m.tasks {
			if t.Status != status || (m.filter != "" && t.Project != m.filter) {
				continue
			}
			if status == store.StatusDone && !m.listsDone(t) {
				continue
			}
			g.tasks = append(g.tasks, t)
		}
		if v.kept {
			slices.SortStableFunc(g.tasks, func(a, b store.Task) int { return b.Done.Compare(a.Done) })
		}
		if len(g.tasks) > 0 {
			gs = append(gs, g)
		}
	}
	return gs
}

// listsDone reports whether the current view lists done task t: the Done
// view while t is kept, the Tasks view while t has a launch record.
func (m Model) listsDone(t store.Task) bool {
	if views[m.view].kept {
		return m.kept(t)
	}
	_, launched := m.launches[keyOf(t)]
	return launched
}

// kept reports whether done task t is inside its project's keep period. A
// project missing from config.yml keeps its tasks for the default period.
func (m Model) kept(t store.Task) bool {
	p, _ := m.project(t.Project)
	return m.now().Sub(t.Done) < p.KeepDone()
}

// rows returns the selectable tasks in screen order.
func (m Model) rows() []store.Task {
	var rows []store.Task
	for _, g := range m.groups() {
		rows = append(rows, g.tasks...)
	}
	return rows
}

// task returns the loaded task k, if any.
func (m Model) task(k taskKey) (store.Task, bool) {
	i := slices.IndexFunc(m.tasks, func(t store.Task) bool { return keyOf(t) == k })
	if i < 0 {
		return store.Task{}, false
	}
	return m.tasks[i], true
}

// selectedTask returns the selected task, if any.
func (m Model) selectedTask() (store.Task, bool) {
	for _, t := range m.rows() {
		if keyOf(t) == m.selected {
			return t, true
		}
	}
	return store.Task{}, false
}

// reselect keeps the selected task when it is still listed. Otherwise it
// selects the row at index fallback, clamped to the list.
func (m *Model) reselect(fallback int) {
	rows := m.rows()
	if len(rows) == 0 {
		m.selected, m.selIndex = taskKey{}, 0
		return
	}
	for i, t := range rows {
		if keyOf(t) == m.selected {
			m.selIndex = i
			return
		}
	}
	i := min(max(fallback, 0), len(rows)-1)
	m.selected, m.selIndex = keyOf(rows[i]), i
}

// move moves the selection by delta rows, or, in the Stats view, scrolls
// the table by delta lines.
func (m *Model) move(delta int) {
	if views[m.view].stats {
		m.offset += delta
		return
	}
	m.reselect(m.selIndex)
	rows := m.rows()
	if len(rows) == 0 {
		return
	}
	i := min(max(m.selIndex+delta, 0), len(rows)-1)
	m.selected, m.selIndex = keyOf(rows[i]), i
}

func (m *Model) setView(i int) {
	if i == m.view {
		return
	}
	m.view, m.offset = i, 0
	m.reselect(0)
}

// setFilter shows the tasks of project name only, or of every project when
// name is empty. A change of filter scrolls to the top.
func (m *Model) setFilter(name string) {
	if name == m.filter {
		return
	}
	m.filter, m.offset = name, 0
	m.reselect(0)
}

func (m Model) size() (width, height int) {
	width, height = m.width, m.height
	if width <= 0 {
		width = defaultWidth
	}
	if height <= 0 {
		height = defaultHeight
	}
	return width, height
}

// Fixed rows around the list: tabs, hints, rule and detail lines. An open
// form takes the detail lines, and more when its fields take more lines.
const (
	headerRows  = 2
	detailRows  = 4
	minListRows = 1
)

// bottomRows is the number of lines below the rule: the detail lines or
// the open form.
func (m Model) bottomRows() int {
	n := 0
	for _, r := range m.formRows() {
		n += r
	}
	return max(detailRows, n)
}

func (m Model) listHeight() int {
	_, h := m.size()
	h -= headerRows + 1 + m.bottomRows()
	if m.errText() != "" {
		h--
	}
	return max(h, minListRows)
}

// errText is the action error and the load error on one line, or "".
func (m Model) errText() string {
	var parts []string
	for _, err := range []error{m.actionErr, m.loadErr} {
		if err != nil {
			parts = append(parts, err.Error())
		}
	}
	return strings.ReplaceAll(strings.Join(parts, "\n"), "\n", "; ")
}

// helpRows is the number of lines the key help gets: the screen less the
// header rows and the error line.
func (m Model) helpRows() int {
	_, h := m.size()
	h -= headerRows
	if m.errText() != "" {
		h--
	}
	return max(h, 1)
}

// clampScroll moves the list window so the selected row is visible, with
// its group heading when it is the first row of its group. In the Stats
// view, it keeps the window inside the table. The key help scrolls no
// further than its last line.
func (m *Model) clampScroll() {
	if m.help {
		width, _ := m.size()
		m.helpTop = max(min(m.helpTop, len(m.theme.helpLines(width))-m.helpRows()), 0)
	}
	h := m.listHeight()
	if views[m.view].stats {
		width, _ := m.size()
		m.offset = max(min(m.offset, len(m.statsLines(width))-h), 0)
		return
	}
	sel, total := m.listLine(m.selected)
	if sel >= 0 {
		top := sel
		if sel > 0 && m.isFirstInGroup() {
			top = sel - 1
		}
		if top < m.offset {
			m.offset = top
		}
		if sel >= m.offset+h {
			m.offset = sel - h + 1
		}
	}
	m.offset = max(min(m.offset, total-h), 0)
}

func (m Model) isFirstInGroup() bool {
	for _, g := range m.groups() {
		if len(g.tasks) > 0 && keyOf(g.tasks[0]) == m.selected {
			return true
		}
	}
	return false
}

// listLine returns the list line (headings included) of task k's row, -1
// when none, and the number of list lines.
func (m Model) listLine(k taskKey) (line, total int) {
	line = -1
	for _, g := range m.groups() {
		total++ // heading
		for _, t := range g.tasks {
			if keyOf(t) == k {
				line = total
			}
			total++
		}
	}
	return line, total
}
