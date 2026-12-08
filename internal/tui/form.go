package tui

import (
	"strings"

	"github.com/rivo/uniseg"

	"maestro/internal/store"
)

// field is one input of the new-task form, in focus order.
type field int

const (
	fieldTitle field = iota
	fieldProject
	fieldDescription
	fieldCount
)

// form is the new-task form. It replaces the detail area while open.
type form struct {
	open bool
	// busy is set while the create command runs.
	busy   bool
	status store.Status
	focus  field
	// project is an index into Model.config.
	project            int
	title, description string
}

// text returns the focused text field, or nil when the focus is on the
// project field.
func (f *form) text() *string {
	switch f.focus {
	case fieldTitle:
		return &f.title
	case fieldDescription:
		return &f.description
	}
	return nil
}

// newlines turns pasted line breaks into spaces: every field is one line.
var newlines = strings.NewReplacer("\r\n", " ", "\n", " ", "\r", " ")

// insert appends typed or pasted text to the focused text field. Control
// characters become spaces.
func (f *form) insert(s string) {
	if p := f.text(); p != nil {
		*p += clean(newlines.Replace(s))
	}
}

// deleteLast removes the last grapheme of the focused text field.
func (f *form) deleteLast() {
	if p := f.text(); p != nil {
		*p = dropLastGrapheme(*p)
	}
}

func dropLastGrapheme(s string) string {
	last, rest, state := 0, s, -1
	for rest != "" {
		last = len(s) - len(rest)
		_, rest, _, state = uniseg.FirstGraphemeClusterInString(rest, state)
	}
	return s[:last]
}
