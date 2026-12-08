// Package tui is maestro's terminal interface: the Tasks and Backlog views
// over the task store.
package tui

import (
	"io"
	"slices"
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
}

var views = []view{
	{"1", "Tasks", []store.Status{store.StatusInProgress, store.StatusTodo}},
	{"2", "Backlog", []store.Status{store.StatusBacklog}},
}

// taskKey identifies a task across projects.
type taskKey struct{ project, id string }

func keyOf(t store.Task) taskKey { return taskKey{t.Project, t.ID} }

type tickMsg struct{}

type loadedMsg struct {
	tasks []store.Task
	err   error
}

// Model is the TUI state. It reads the store on a timer and never writes.
type Model struct {
	store          *store.Store
	configProjects []string
	interval       time.Duration

	tasks   []store.Task
	loadErr error
	loaded  bool

	view     int
	filter   string // project name; empty shows every project
	selected taskKey
	selIndex int // index of the selected task in rows()
	offset   int // first list line on screen

	width, height int
}

// New returns the TUI model for the store. The project filter offers the
// projects of cfg and of every task on disk.
func New(s *store.Store, cfg store.Config) Model {
	m := Model{store: s, interval: RefreshInterval}
	for _, p := range cfg.Projects {
		m.configProjects = append(m.configProjects, p.Name)
	}
	return m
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

// Init loads the tasks.
func (m Model) Init() tea.Cmd { return loadTasks(m.store) }

func loadTasks(s *store.Store) tea.Cmd {
	return func() tea.Msg {
		tasks, err := s.List()
		return loadedMsg{tasks, err}
	}
}

func tick(d time.Duration) tea.Cmd {
	return tea.Tick(d, func(time.Time) tea.Msg { return tickMsg{} })
}

// Update handles keys, window size and store reloads.
func (m Model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	var cmd tea.Cmd
	switch msg := msg.(type) {
	case tea.WindowSizeMsg:
		m.width, m.height = msg.Width, msg.Height
	case tea.KeyPressMsg:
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
		default:
			for i, v := range views {
				if key == v.key {
					m.setView(i)
				}
			}
		}
	case tickMsg:
		return m, loadTasks(m.store)
	case loadedMsg:
		m.tasks, m.loadErr, m.loaded = msg.tasks, msg.err, true
		if !slices.Contains(m.projects(), m.filter) {
			m.filter = ""
		}
		m.reselect(m.selIndex)
		cmd = tick(m.interval)
	}
	m.clampScroll()
	return m, cmd
}

// projects returns the sorted names of the configured projects and of the
// projects that hold tasks.
func (m Model) projects() []string {
	ps := slices.Clone(m.configProjects)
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
	if m.loadErr != nil {
		h--
	}
	return max(h, minListRows)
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
