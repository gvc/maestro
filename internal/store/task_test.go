package store

import (
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"time"
)

func TestParseHandWritten(t *testing.T) {
	data, err := os.ReadFile(filepath.Join("testdata", "hand-written.md"))
	if err != nil {
		t.Fatal(err)
	}
	task, err := Parse("MAE-7", data)
	if err != nil {
		t.Fatal(err)
	}
	if task.ID != "MAE-7" || task.Title != "Fix: login redirect loses the query" ||
		task.Status != StatusTodo || task.Project != "maestro" {
		t.Fatalf("front matter = %+v", task)
	}
	wantCreated := time.Date(2026, 12, 1, 9, 30, 0, 0, time.FixedZone("", -3*3600))
	if !task.Created.Equal(wantCreated) {
		t.Fatalf("Created = %v; want %v", task.Created, wantCreated)
	}
	wantDesc := "The login page drops `?next=` when it redirects.\nKeep  the   spacing  of this line.\n\n```md\n## Not a heading inside a fence\n```"
	if task.Description != wantDesc {
		t.Fatalf("Description = %q", task.Description)
	}
	wantChecklist := []ChecklistItem{
		{"Reproduce with a test", false},
		{"Find the redirect handler", true},
		{"Star bullets count too", true},
	}
	if !reflect.DeepEqual(task.Checklist, wantChecklist) {
		t.Fatalf("Checklist = %+v", task.Checklist)
	}
	if len(task.Comments) != 2 {
		t.Fatalf("Comments = %+v", task.Comments)
	}
	if task.Comments[0].Text != "Started looking at `auth/redirect.go`." {
		t.Fatalf("first comment = %q", task.Comments[0].Text)
	}
	if !strings.HasSuffix(task.Comments[1].Text, "Still part of the second comment.") ||
		!strings.HasPrefix(task.Comments[1].Text, "Opened a PR.") {
		t.Fatalf("second comment = %q", task.Comments[1].Text)
	}
	if string(task.Raw) != string(data) {
		t.Fatal("Raw differs from the input")
	}
}

func TestParseErrors(t *testing.T) {
	for name, data := range map[string]string{
		"no front matter": "# Title\n",
		"unclosed":        "---\ntitle: x\n",
		"bad yaml":        "---\ntitle: [x\n---\n",
	} {
		if _, err := Parse("MAE-1", []byte(data)); err == nil {
			t.Errorf("%s: Parse succeeded", name)
		}
	}
}

func TestParseKeepsUnknownStatus(t *testing.T) {
	task, err := Parse("MAE-1", []byte("---\nstatus: started\n---\n"))
	if err != nil {
		t.Fatal(err)
	}
	if task.Status != "started" || task.Status.Valid() {
		t.Fatalf("Status = %q, valid=%v", task.Status, task.Status.Valid())
	}
}

func TestSetField(t *testing.T) {
	tests := []struct {
		name, in, key, value, want string
	}{
		{
			"replace",
			"---\ntitle: a\nstatus: todo\n---\nbody\n",
			"status", "done",
			"---\ntitle: a\nstatus: done\n---\nbody\n",
		},
		{
			"insert when absent",
			"---\ntitle: a\n---\nbody\n",
			"status", "done",
			"---\ntitle: a\nstatus: done\n---\nbody\n",
		},
		{
			"empty front matter",
			"---\n---\n",
			"status", "todo",
			"---\nstatus: todo\n---\n",
		},
		{
			"drops continuation lines",
			"---\nstatus: >\n  in\n  progress\nproject: m\n---\n",
			"status", "done",
			"---\nstatus: done\nproject: m\n---\n",
		},
		{
			"does not match a longer key",
			"---\nstatus_note: x\nstatus: todo\n---\n",
			"status", "done",
			"---\nstatus_note: x\nstatus: done\n---\n",
		},
		{
			"quotes when needed",
			"---\ntitle: a\n---\n",
			"title", "Fix: colon",
			"---\ntitle: 'Fix: colon'\n---\n",
		},
		{
			"body without trailing newline",
			"---\nstatus: todo\n---\nbody",
			"status", "done",
			"---\nstatus: done\n---\nbody",
		},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got, err := setField([]byte(tt.in), tt.key, tt.value)
			if err != nil {
				t.Fatal(err)
			}
			if string(got) != tt.want {
				t.Fatalf("got\n%q\nwant\n%q", got, tt.want)
			}
		})
	}
	if _, err := setField([]byte("---\n---\n"), "title", "two\nlines"); err == nil {
		t.Fatal("multi-line value accepted")
	}
}

func TestAppendCommentWithoutTrailingNewline(t *testing.T) {
	at := time.Date(2026, 12, 8, 12, 0, 0, 0, time.UTC)
	got, err := appendComment([]byte("---\ntitle: a\n---\nbody"), at, "hi")
	if err != nil {
		t.Fatal(err)
	}
	want := "---\ntitle: a\n---\nbody\n\n## Comments\n\n### 2026-12-08T12:00:00Z\n\nhi\n"
	if string(got) != want {
		t.Fatalf("got\n%q\nwant\n%q", got, want)
	}
}

func TestCommentsHeadingInsideFenceIsIgnored(t *testing.T) {
	in := "---\ntitle: a\n---\n```\n## Comments\n```\n"
	at := time.Date(2026, 12, 8, 12, 0, 0, 0, time.UTC)
	got, err := appendComment([]byte(in), at, "hi")
	if err != nil {
		t.Fatal(err)
	}
	if strings.Count(string(got), "## Comments") != 2 {
		t.Fatalf("expected a real heading after the fenced one:\n%s", got)
	}
	task, err := Parse("MAE-1", got)
	if err != nil {
		t.Fatal(err)
	}
	if len(task.Comments) != 1 || task.Comments[0].Text != "hi" {
		t.Fatalf("Comments = %+v", task.Comments)
	}
}
