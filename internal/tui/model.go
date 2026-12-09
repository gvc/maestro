// Package tui is maestro's terminal interface: the Tasks and Backlog views
// over the task store, where the user creates, moves and edits tasks.
package tui

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os/exec"
	"slices"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"

	"maestro/internal/store"
)

// RefreshInterval is how often the TUI re-reads the task store.
const RefreshInterval = time.Second

// view is one tab of the TUI: the task statuses it shows, one group per
// status, top to bottom.
type view struct {
	key    string
	name   string
	groups []store.Status
	// newStatus is the status of a task created in this view.
	newStatus store.Status
	// moveKey moves the selected task from moveFrom to moveTo.
	moveKey          string
	moveFrom, moveTo store.Status
}

var views = []view{
	{
		key: "1", name: "Tasks",
		groups:    []store.Status{store.StatusInProgress, store.StatusTodo},
		newStatus: store.StatusTodo,
		moveKey:   "b", moveFrom: store.StatusTodo, moveTo: store.StatusBacklog,
	},
	{
		key: "2", name: "Backlog",
		groups:    []store.Status{store.StatusBacklog},
		newStatus: store.StatusBacklog,
		moveKey:   "t", moveFrom: store.StatusBacklog, moveTo: store.StatusTodo,
	},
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
// create, a move, an editor run, a launch or a focus.
type wroteMsg struct {
	err    error
	create bool       // the write was the form's create
	task   store.Task // the created task
	launch taskKey    // the launched task; zero for other actions
}

// Launcher starts the agent of a task and shows the tab of a launched one.
type Launcher interface {
	// Launch gives a todo or backlog task its worktree, launch record and
	// agent tab, then sets it in progress.
	Launch(ctx context.Context, p store.Project, id string) (store.Launch, error)
	// Focus shows the agent tab of a launched task.
	Focus(ctx context.Context, l store.Launch) error
}

// Time limits of the launcher's actions.
const (
	launchTimeout = 2 * time.Minute
	focusTimeout  = 15 * time.Second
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

	tasks    []store.Task
	agents   map[taskKey]store.Agent
	launches map[taskKey]store.Launch
	// launching holds the tasks whose launch has not returned yet.
	launching []taskKey
	loadErr   error
	loaded    bool
	// gen counts finished writes. A read requested before the last write
	// finished is stale and dropped.
	gen int

	// actionErr is the error of the last key or write. The next key
	// press clears it.
	actionErr error
	form      form

	view     int
	filter   string // project name; empty shows every project
	selected taskKey
	selIndex int // index of the selected task in rows()
	offset   int // first list line on screen

	width, height int
}

// New returns the TUI model for the store. The project filter offers the
// projects of cfg and of every task on disk; new tasks go to projects of
// cfg only, and only their tasks launch. editor is the $EDITOR command
// line; empty means DefaultEditor. A nil launcher refuses launches.
func New(s *store.Store, cfg store.Config, editor string, launcher Launcher) Model {
	if strings.TrimSpace(editor) == "" {
		editor = DefaultEditor
	}
	return Model{
		store:       s,
		config:      cfg.Projects,
		interval:    RefreshInterval,
		editor:      editor,
		execProcess: tea.ExecProcess,
		launcher:    launcher,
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
	).Run()
	return err
}

// Init loads the tasks and starts the refresh timer.
func (m Model) Init() tea.Cmd { return loadTasks(m.store, m.gen, true) }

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

// Update handles keys, paste, window size, store reloads and finished writes.
func (m Model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	var cmd tea.Cmd
	switch msg := msg.(type) {
	case tea.WindowSizeMsg:
		m.width, m.height = msg.Width, msg.Height
	case tea.KeyPressMsg:
		m.actionErr = nil
		if m.form.open {
			cmd = m.formKey(msg)
			break
		}
		switch key := msg.String(); key {
		case "q", "ctrl+c":
			return m, tea.Quit
		case "left":
			m.cycleFilter(-1)
		case "right":
			m.cycleFilter(1)
		case "up":
			m.move(-1)
		case "down":
			m.move(1)
		case "n":
			m.openForm()
		case "e":
			cmd = m.editSelected()
		case "enter":
			cmd = m.enterSelected()
		case views[m.view].moveKey:
			cmd = m.moveSelected()
		default:
			for i, v := range views {
				if key == v.key {
					m.setView(i)
				}
			}
		}
	case tea.PasteMsg:
		if m.form.open && !m.form.busy {
			m.form.insert(msg.Content)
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
		m.reselect(m.selIndex)
	case wroteMsg:
		m.gen++
		if msg.err != nil {
			m.actionErr = msg.err
		}
		if msg.launch != (taskKey{}) {
			m.launching = slices.DeleteFunc(slices.Clone(m.launching), func(k taskKey) bool { return k == msg.launch })
		}
		if msg.create {
			m.form.busy = false
			if msg.err == nil {
				m.form = form{}
				m.selected = keyOf(msg.task)
				if m.filter != "" && m.filter != msg.task.Project {
					m.filter = msg.task.Project
				}
			}
		}
		cmd = loadTasks(m.store, m.gen, false)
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

// enterSelected focuses the agent tab of the selected task when it has a
// launch record, else launches it.
func (m *Model) enterSelected() tea.Cmd {
	t, ok := m.selectedTask()
	if !ok {
		return nil
	}
	k := keyOf(t)
	if slices.Contains(m.launching, k) {
		m.actionErr = fmt.Errorf("%s is launching", t.ID)
		return nil
	}
	if m.launcher == nil {
		m.actionErr = errors.New("launching is not set up")
		return nil
	}
	launcher := m.launcher
	if rec, ok := m.launches[k]; ok {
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
	i := slices.IndexFunc(m.config, func(p store.Project) bool { return p.Name == t.Project })
	if i < 0 {
		m.actionErr = fmt.Errorf("project %s is not in config.yml: add it to launch its tasks", t.Project)
		return nil
	}
	m.launching = append(slices.Clone(m.launching), k)
	p, id := m.config[i], t.ID
	return func() tea.Msg {
		ctx, cancel := context.WithTimeout(context.Background(), launchTimeout)
		defer cancel()
		_, err := launcher.Launch(ctx, p, id)
		if err != nil {
			err = fmt.Errorf("launch %s: %w", id, err)
		}
		return wroteMsg{err: err, launch: k}
	}
}

func launchable(s store.Status) bool {
	return s == store.StatusTodo || s == store.StatusBacklog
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

// openForm opens the new-task form for the status of the active view.
func (m *Model) openForm() {
	if len(m.config) == 0 {
		m.actionErr = errors.New("no projects in config.yml: add one to create tasks")
		return
	}
	m.form = form{open: true, status: views[m.view].newStatus, project: m.preselectedProject()}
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
		m.form = form{}
	case "enter":
		return m.submitForm()
	case "tab", "down":
		f.focus = (f.focus + 1) % fieldCount
	case "shift+tab", "up":
		f.focus = (f.focus + fieldCount - 1) % fieldCount
	case "left", "right":
		if f.focus == fieldProject {
			delta := 1
			if key == "left" {
				delta = -1
			}
			n := len(m.config)
			f.project = (f.project + delta + n) % n
		}
	case "backspace":
		f.deleteLast()
	default:
		if msg.Mod&(tea.ModCtrl|tea.ModAlt|tea.ModMeta|tea.ModSuper|tea.ModHyper) == 0 {
			f.insert(msg.Text)
		}
	}
	return nil
}

// submitForm creates the task of the form in a command. The form stays
// open, ignoring keys, until the create finishes.
func (m *Model) submitForm() tea.Cmd {
	f := &m.form
	title := strings.TrimSpace(f.title)
	if title == "" {
		m.actionErr = errors.New("title is required")
		return nil
	}
	f.busy = true
	s, p, description, status := m.store, m.config[f.project], f.description, f.status
	return func() tea.Msg {
		t, err := s.Create(p, title, description, status)
		return wroteMsg{err: err, create: true, task: t}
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
// Inside a group, tasks keep the store order: project, then ID number.
func (m Model) groups() []group {
	var gs []group
	for _, status := range views[m.view].groups {
		g := group{status: status}
		for _, t := range m.tasks {
			if t.Status == status && (m.filter == "" || t.Project == m.filter) {
				g.tasks = append(g.tasks, t)
			}
		}
		if len(g.tasks) > 0 {
			gs = append(gs, g)
		}
	}
	return gs
}

// rows returns the selectable tasks in screen order.
func (m Model) rows() []store.Task {
	var rows []store.Task
	for _, g := range m.groups() {
		rows = append(rows, g.tasks...)
	}
	return rows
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

func (m *Model) move(delta int) {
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

// cycleFilter moves the project filter by delta, wrapping around. The
// first entry, "", shows every project.
func (m *Model) cycleFilter(delta int) {
	filters := append([]string{""}, m.projects()...)
	i := max(slices.Index(filters, m.filter), 0)
	m.filter = filters[(i+delta+len(filters))%len(filters)]
	m.offset = 0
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

// Fixed rows around the list: tabs, filter, hints, rule and detail lines.
const (
	headerRows  = 3
	detailRows  = 3
	chromeRows  = headerRows + 1 + detailRows
	minListRows = 1
)

func (m Model) listHeight() int {
	_, h := m.size()
	h -= chromeRows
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

// clampScroll moves the list window so the selected row is visible, with
// its group heading when it is the first row of its group.
func (m *Model) clampScroll() {
	sel, total := m.listLayout()
	h := m.listHeight()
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

// listLayout returns the list line (headings included) of the selected row,
// -1 when none, and the number of list lines.
func (m Model) listLayout() (selLine, total int) {
	selLine = -1
	for _, g := range m.groups() {
		total++ // heading
		for _, t := range g.tasks {
			if keyOf(t) == m.selected {
				selLine = total
			}
			total++
		}
	}
	return selLine, total
}
