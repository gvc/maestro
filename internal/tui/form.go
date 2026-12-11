package tui

import (
	"slices"
	"strings"

	"maestro/internal/store"
)

// formKind says which form is open, if any.
type formKind int

const (
	noForm      formKind = iota
	taskForm             // new task: title, project, description
	projectForm          // new project: one config.yml entry
	moveForm             // move a task to another project
	filterForm           // filter the views by project
)

// field is one line of a form.
type field struct {
	label, placeholder string
	// picker marks the project field of the task, move and filter forms.
	// Its text filters the projects, and ←/→ choose among the matches.
	picker bool
}

// Fields of the task form, in focus order.
const (
	taskTitle = iota
	taskProject
	taskDescription
)

// Fields of the project form, in focus order.
const (
	projectName = iota
	projectRepo
	projectPrefix
	projectClaudeDir
	projectPermissions
)

// moveProject is the one field of the move form, and filterProject the
// one field of the filter form.
const (
	moveProject   = 0
	filterProject = 0
)

var (
	taskFields = []field{
		taskTitle:       {label: "Title", placeholder: "required"},
		taskProject:     {label: "Project", picker: true},
		taskDescription: {label: "Description", placeholder: "optional"},
	}
	// The prefix placeholder shows the default prefix once a name is typed.
	projectFields = []field{
		projectName:        {label: "Name", placeholder: "required"},
		projectRepo:        {label: "Repo", placeholder: "required, e.g. ~/code/app"},
		projectPrefix:      {label: "Prefix", placeholder: "optional"},
		projectClaudeDir:   {label: "Claude dir", placeholder: "optional, e.g. ~/.claude-work"},
		projectPermissions: {label: "Permissions", placeholder: "optional, e.g. acceptEdits"},
	}
	moveFields = []field{
		moveProject: {label: "Move to", picker: true},
	}
	filterFields = []field{
		filterProject: {label: "Project", picker: true},
	}
)

// maxFields is the most fields a form has.
const maxFields = 5

func (k formKind) fields() []field {
	switch k {
	case taskForm:
		return taskFields
	case projectForm:
		return projectFields
	case moveForm:
		return moveFields
	case filterForm:
		return filterFields
	}
	return nil
}

// form is the open form, if any. It replaces the detail area while open.
// Its inputs are an array, so a copy of the model never shares them.
type form struct {
	kind formKind
	// busy is set while the create command runs.
	busy   bool
	focus  int
	inputs [maxFields]input

	// Task, move and filter forms. project is the chosen project, an index
	// into Model.config, or into options in the filter form, or -1 when no
	// project matches the filter text; unfiltered is the choice while the
	// filter text is empty.
	project    int
	unfiltered int
	// Task form only: the status of the new task.
	status store.Status
	// Move form only: the task to move. Its own project is not offered.
	task taskKey
	// Filter form only: options are the entries it offers, All first, as
	// they were when it opened; before is the project filter to restore
	// on esc.
	options []store.Project
	before  string
}

func newTaskForm(status store.Status, project int) form {
	return form{kind: taskForm, status: status, project: project, unfiltered: project}
}

func newMoveForm(task taskKey, project int) form {
	return form{kind: moveForm, task: task, project: project, unfiltered: project}
}

// newFilterForm offers All, then the projects, with All chosen. filter is
// the project filter in use, restored on esc.
func newFilterForm(projects []store.Project, filter string) form {
	options := append([]store.Project{{}}, projects...)
	return form{kind: filterForm, options: options, before: filter}
}

func (f form) open() bool { return f.kind != noForm }

// field returns the focused field.
func (f form) field() field { return f.kind.fields()[f.focus] }

// picker returns the index of the project field, or -1 when the form has
// none.
func (f form) picker() int {
	return slices.IndexFunc(f.kind.fields(), func(fd field) bool { return fd.picker })
}

// value returns the text of field i, trimmed.
func (f form) value(i int) string { return strings.TrimSpace(f.inputs[i].value) }

// moveFocus moves the focus by delta, wrapping around.
func (f *form) moveFocus(delta int) {
	n := len(f.kind.fields())
	f.focus = (f.focus + delta + n) % n
}

// newlines turns pasted line breaks into spaces: every field is one line.
var newlines = strings.NewReplacer("\r\n", " ", "\n", " ", "\r", " ")

// insert puts typed or pasted text at the cursor of the focused field.
// Control characters become spaces.
func (f *form) insert(s string) {
	f.inputs[f.focus].insert(clean(newlines.Replace(s)))
}

// erase deletes text of the focused field: backspace the grapheme before
// the cursor, alt+backspace the word before it, alt+delete the word after
// it. ctrl+w and alt+d are the word deletes of terminals that send
// Option+Delete as ^W and Option+Fn+Delete as Esc d.
func (f *form) erase(key string) {
	in := &f.inputs[f.focus]
	switch key {
	case "backspace":
		in.deleteBack()
	case "alt+backspace", "ctrl+w":
		in.deleteWordBack()
	case "alt+delete", "alt+d":
		in.deleteWordForward()
	}
}

// moveCursor moves the cursor of the focused field: left and right by one
// grapheme, alt+left and alt+right by one word, ctrl+a and ctrl+e to the
// start and the end. alt+b and alt+f are the word moves of terminals that
// send Option+arrow as Esc b and Esc f. On the project picker, left and
// right choose the project instead, so the caller sends only the others.
func (f *form) moveCursor(key string) {
	in := &f.inputs[f.focus]
	switch key {
	case "left":
		in.left()
	case "right":
		in.right()
	case "alt+left", "alt+b":
		in.wordLeft()
	case "alt+right", "alt+f":
		in.wordRight()
	case "ctrl+a":
		in.home()
	case "ctrl+e":
		in.end()
	}
}
