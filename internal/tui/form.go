package tui

import (
	"strings"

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
	title, description input
}

// text returns the focused text field, or nil when the focus is on the
// project field.
func (f *form) text() *input {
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

// insert puts typed or pasted text at the cursor of the focused text
// field. Control characters become spaces.
func (f *form) insert(s string) {
	if in := f.text(); in != nil {
		in.insert(clean(newlines.Replace(s)))
	}
}

// deleteBack removes the grapheme before the cursor of the focused text
// field.
func (f *form) deleteBack() {
	if in := f.text(); in != nil {
		in.deleteBack()
	}
}

// moveCursor moves the cursor of the focused text field: left and right
// by one grapheme, alt+left and alt+right by one word. alt+b and alt+f are
// the word moves of terminals that send Option+arrow as Esc b and Esc f.
func (f *form) moveCursor(key string) {
	in := f.text()
	if in == nil {
		return
	}
	switch key {
	case "left":
		in.left()
	case "right":
		in.right()
	case "alt+left", "alt+b":
		in.wordLeft()
	case "alt+right", "alt+f":
		in.wordRight()
	}
}
