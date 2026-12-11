package store

import (
	"strings"
	"testing"
)

func TestParseConfig(t *testing.T) {
	data := `projects:
  maestro:
    repo: ~/code/maestro
    claude_config_dir: ~/.claude-personal
    permission_mode: acceptEdits
    model: sonnet
  work-app:
    repo: /src/app
    prefix: APP
  9lives:
    repo: /src/9lives
`
	cfg, err := ParseConfig([]byte(data), "/Users/u")
	if err != nil {
		t.Fatal(err)
	}
	want := []Project{
		{Name: "9lives", Repo: "/src/9lives", Prefix: "LIV"},
		{Name: "maestro", Repo: "/Users/u/code/maestro", Prefix: "MAE",
			ClaudeConfigDir: "/Users/u/.claude-personal", PermissionMode: "acceptEdits", Model: "sonnet"},
		{Name: "work-app", Repo: "/src/app", Prefix: "APP"},
	}
	if len(cfg.Projects) != len(want) {
		t.Fatalf("Projects = %+v", cfg.Projects)
	}
	for i := range want {
		if cfg.Projects[i] != want[i] {
			t.Errorf("Projects[%d] = %+v; want %+v", i, cfg.Projects[i], want[i])
		}
	}
	if _, ok := cfg.Project("missing"); ok {
		t.Error("Project(missing) found")
	}
}

func TestParseConfigEmpty(t *testing.T) {
	cfg, err := ParseConfig(nil, "/Users/u")
	if err != nil || len(cfg.Projects) != 0 {
		t.Fatalf("ParseConfig(empty) = %+v, %v", cfg, err)
	}
}

func TestParseConfigErrors(t *testing.T) {
	tests := map[string]struct{ data, wantErr string }{
		"missing repo":     {"projects:\n  a:\n    prefix: A\n", "repo is required"},
		"bad prefix":       {"projects:\n  a:\n    repo: /a\n    prefix: a-b\n", "prefix"},
		"shared prefix":    {"projects:\n  alpha:\n    repo: /a\n  alps:\n    repo: /b\n", "share the prefix"},
		"unknown field":    {"projects:\n  a:\n    repo: /a\n    colour: red\n", "colour"},
		"bad project name": {"projects:\n  ../x:\n    repo: /a\n", "name must match"},
		"no letters":       {"projects:\n  \"123\":\n    repo: /a\n", "prefix"},
	}
	for name, tt := range tests {
		t.Run(name, func(t *testing.T) {
			_, err := ParseConfig([]byte(tt.data), "/Users/u")
			if err == nil || !strings.Contains(err.Error(), tt.wantErr) {
				t.Fatalf("err = %v; want one containing %q", err, tt.wantErr)
			}
		})
	}
}
