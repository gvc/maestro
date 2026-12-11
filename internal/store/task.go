package store

import (
	"bytes"
	"errors"
	"fmt"
	"regexp"
	"strings"
	"time"

	"go.yaml.in/yaml/v3"
)

// Status is where a task is: backlog, todo, in progress or done.
type Status string

// The task statuses, as written in a task file's front matter.
const (
	StatusBacklog    Status = "backlog"
	StatusTodo       Status = "todo"
	StatusInProgress Status = "in-progress"
	StatusDone       Status = "done"
)

// Statuses lists every valid status in workflow order.
var Statuses = []Status{StatusBacklog, StatusTodo, StatusInProgress, StatusDone}

// Valid reports whether s is one of Statuses.
func (s Status) Valid() bool {
	for _, v := range Statuses {
		if s == v {
			return true
		}
	}
	return false
}

// ChecklistItem is one "- [ ]" line of a task's checklist.
type ChecklistItem struct {
	Text string
	Done bool
}

// Comment is one entry of a task's comments section.
type Comment struct {
	Time time.Time
	Text string
}

// Task is a parsed task file.
type Task struct {
	ID      string
	Title   string
	Status  Status
	Project string
	Created time.Time
	// Done is when the task became done, from the done key. For a done
	// task without that key, written before maestro kept it, the store
	// reads its file's modification time instead. Zero for other tasks.
	Done        time.Time
	Description string
	Checklist   []ChecklistItem
	Comments    []Comment
	// Raw is the file content the task was parsed from.
	Raw []byte
}

// Section headings of a task body.
const (
	checklistHeading = "## Checklist"
	commentsHeading  = "## Comments"
)

var (
	idRE        = regexp.MustCompile(`^([A-Z][A-Z0-9]*)-([1-9][0-9]*)$`)
	checkItemRE = regexp.MustCompile(`^\s*[-*] \[([ xX])\] (.*)$`)
)

// ValidID reports whether id has the form PREFIX-N, as in MAE-12.
func ValidID(id string) bool { return idRE.MatchString(id) }

type frontMatter struct {
	Title   string `yaml:"title"`
	Status  string `yaml:"status"`
	Project string `yaml:"project"`
	Created string `yaml:"created"`
	Done    string `yaml:"done"`
}

// Parse parses the content of the task file for id. The front matter holds
// title, status, project, created and, for a done task, done; other keys are
// ignored. The body holds the description, then a "## Checklist" section,
// then "## Comments", which runs to the end of the file. A status outside
// Statuses is kept as written.
func Parse(id string, data []byte) (Task, error) {
	fmStart, fmEnd, bodyStart, err := splitFrontMatter(data)
	if err != nil {
		return Task{}, fmt.Errorf("task %s: %w", id, err)
	}
	var fm frontMatter
	if err := yaml.Unmarshal(data[fmStart:fmEnd], &fm); err != nil {
		return Task{}, fmt.Errorf("task %s: front matter: %w", id, err)
	}
	t := Task{
		ID:      id,
		Title:   fm.Title,
		Status:  Status(fm.Status),
		Project: fm.Project,
		Raw:     data,
	}
	if fm.Created != "" {
		if c, err := time.Parse(time.RFC3339, fm.Created); err == nil {
			t.Created = c
		}
	}
	if fm.Done != "" && t.Status == StatusDone {
		if d, err := time.Parse(time.RFC3339, fm.Done); err == nil {
			t.Done = d
		}
	}
	parseBody(&t, string(data[bodyStart:]))
	return t, nil
}

// splitFrontMatter returns the byte offsets of the front matter content and
// of the body. The file must start with a "---" line and the front matter
// must end with another "---" line.
func splitFrontMatter(data []byte) (fmStart, fmEnd, bodyStart int, err error) {
	const delim = "---"
	if !bytes.HasPrefix(data, []byte(delim+"\n")) {
		return 0, 0, 0, errors.New("file must start with a --- line")
	}
	fmStart = len(delim) + 1
	for off := fmStart; off < len(data); {
		end := bytes.IndexByte(data[off:], '\n')
		line := data[off:]
		next := len(data)
		if end >= 0 {
			line = data[off : off+end]
			next = off + end + 1
		}
		if string(line) == delim {
			return fmStart, off, next, nil
		}
		off = next
	}
	return 0, 0, 0, errors.New("front matter has no closing --- line")
}

// bodyLines calls fn for each line of body with whether the line is outside
// a fenced code block. It stops when fn returns false.
func bodyLines(body string, fn func(line string, outsideFence bool) bool) {
	inFence := false
	for _, line := range strings.Split(body, "\n") {
		trimmed := strings.TrimLeft(line, " ")
		isFence := strings.HasPrefix(trimmed, "```") || strings.HasPrefix(trimmed, "~~~")
		if isFence {
			inFence = !inFence
		}
		if !fn(line, !inFence && !isFence) {
			return
		}
	}
}

func parseBody(t *Task, body string) {
	const (
		inDescription = iota
		inChecklist
		inOther
		inComments
	)
	section := inDescription
	var desc, text []string
	var current *Comment
	flush := func() {
		if current != nil {
			current.Text = strings.TrimSpace(strings.Join(text, "\n"))
			t.Comments = append(t.Comments, *current)
			current, text = nil, nil
		}
	}
	bodyLines(body, func(line string, outside bool) bool {
		if section == inComments {
			if c, ok := commentHeader(line, outside); ok {
				flush()
				current = &c
				return true
			}
			if current != nil {
				text = append(text, line)
			}
			return true
		}
		if outside && strings.HasPrefix(line, "## ") {
			switch strings.TrimSpace(line) {
			case commentsHeading:
				section = inComments
			case checklistHeading:
				section = inChecklist
			default:
				section = inOther
			}
			return true
		}
		switch section {
		case inDescription:
			desc = append(desc, line)
		case inChecklist:
			if m := checkItemRE.FindStringSubmatch(line); m != nil && outside {
				t.Checklist = append(t.Checklist, ChecklistItem{Text: m[2], Done: m[1] != " "})
			}
		}
		return true
	})
	flush()
	t.Description = strings.TrimSpace(strings.Join(desc, "\n"))
}

// commentHeader parses a "### <RFC3339 time>" line that starts a comment.
func commentHeader(line string, outsideFence bool) (Comment, bool) {
	if !outsideFence || !strings.HasPrefix(line, "### ") {
		return Comment{}, false
	}
	ts, err := time.Parse(time.RFC3339, strings.TrimSpace(line[4:]))
	if err != nil {
		return Comment{}, false
	}
	return Comment{Time: ts}, true
}
