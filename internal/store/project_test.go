package store

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// projectStore returns a store whose user home holds the directories
// code/app and code/other.
func projectStore(t *testing.T) *Store {
	t.Helper()
	s := New(t.TempDir())
	s.UserHome = t.TempDir()
	for _, dir := range []string{"code/app", "code/other"} {
		if err := os.MkdirAll(filepath.Join(s.UserHome, dir), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	return s
}

func writeConfig(t *testing.T, s *Store, content string, perm os.FileMode) string {
	t.Helper()
	path := filepath.Join(s.Home, ConfigFile)
	if err := os.WriteFile(path, []byte(content), perm); err != nil {
		t.Fatal(err)
	}
	return path
}

func readConfig(t *testing.T, s *Store) string {
	t.Helper()
	b, err := os.ReadFile(filepath.Join(s.Home, ConfigFile))
	if err != nil {
		t.Fatal(err)
	}
	return string(b)
}

func TestAddProjectCreatesConfig(t *testing.T) {
	s := projectStore(t)
	s.Home = filepath.Join(s.Home, "not-yet")
	cfg, err := s.AddProject(Project{Name: "app", Repo: "~/code/app"})
	if err != nil {
		t.Fatal(err)
	}
	want := "projects:\n  app:\n    repo: ~/code/app\n    prefix: APP\n"
	if got := readConfig(t, s); got != want {
		t.Errorf("config.yml =\n%s\nwant\n%s", got, want)
	}
	if len(cfg.Projects) != 1 || cfg.Projects[0] != (Project{Name: "app", Repo: filepath.Join(s.UserHome, "code/app"), Prefix: "APP"}) {
		t.Errorf("config = %+v", cfg.Projects)
	}
}

func TestAddProjectKeepsTheFile(t *testing.T) {
	s := projectStore(t)
	before := `# my projects
projects:
    zeta:   # last by name, first in the file
        repo: /src/zeta
        prefix: ZET
    alpha:
        repo: ~/code/other

# trailing comment
`
	path := writeConfig(t, s, before, 0o600)
	cfg, err := s.AddProject(Project{
		Name: "app", Repo: "~/code/app", Prefix: "APX",
		ClaudeConfigDir: "~/.claude-work", PermissionMode: "acceptEdits",
	})
	if err != nil {
		t.Fatal(err)
	}
	want := before + "    app:\n        repo: ~/code/app\n        prefix: APX\n" +
		"        claude_config_dir: ~/.claude-work\n        permission_mode: acceptEdits\n"
	if got := readConfig(t, s); got != want {
		t.Errorf("config.yml =\n%s\nwant\n%s", got, want)
	}
	if info, err := os.Stat(path); err != nil || info.Mode().Perm() != 0o600 {
		t.Errorf("permissions: %v %v", info.Mode(), err)
	}
	var names []string
	for _, p := range cfg.Projects {
		names = append(names, p.Name)
	}
	if strings.Join(names, " ") != "alpha app zeta" {
		t.Errorf("projects = %q", names)
	}
	app, _ := cfg.Project("app")
	if app.ClaudeConfigDir != filepath.Join(s.UserHome, ".claude-work") || app.PermissionMode != "acceptEdits" {
		t.Errorf("app = %+v", app)
	}
}

func TestAddProjectNoFinalNewlineAndEmptyProjects(t *testing.T) {
	tests := map[string]struct{ before, want string }{
		"no final newline": {
			"projects:\n  a:\n    repo: /a",
			"projects:\n  a:\n    repo: /a\n  app:\n    repo: /APP\n    prefix: APP\n",
		},
		"empty projects": {
			"projects:\n",
			"projects:\n  app:\n    repo: /APP\n    prefix: APP\n",
		},
		"comments only": {
			"# nothing yet\n",
			"# nothing yet\nprojects:\n  app:\n    repo: /APP\n    prefix: APP\n",
		},
	}
	for name, tt := range tests {
		t.Run(name, func(t *testing.T) {
			s := projectStore(t)
			repo := filepath.Join(s.UserHome, "code/app")
			writeConfig(t, s, tt.before, 0o644)
			if _, err := s.AddProject(Project{Name: "app", Repo: repo}); err != nil {
				t.Fatal(err)
			}
			if got, want := readConfig(t, s), strings.ReplaceAll(tt.want, "/APP", repo); got != want {
				t.Errorf("config.yml =\n%s\nwant\n%s", got, want)
			}
		})
	}
}

func TestAddProjectQuotesValues(t *testing.T) {
	s := projectStore(t)
	dir := filepath.Join(s.UserHome, "code", "a: b")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	cfg, err := s.AddProject(Project{Name: "123", Repo: dir, Prefix: "NUM"})
	if err != nil {
		t.Fatal(err)
	}
	if p, ok := cfg.Project("123"); !ok || p.Repo != dir {
		t.Errorf("config = %+v", cfg.Projects)
	}
	if got := readConfig(t, s); !strings.Contains(got, `"123":`) {
		t.Errorf("name not quoted:\n%s", got)
	}
}

func TestAddProjectErrors(t *testing.T) {
	existing := "projects:\n  app:\n    repo: ~/code/app\n"
	tests := map[string]struct {
		config  string
		p       Project
		wantErr string
	}{
		"bad name":         {"", Project{Name: "my app", Repo: "~/code/app"}, "must match"},
		"bad prefix":       {"", Project{Name: "x", Repo: "~/code/app", Prefix: "a-b"}, "prefix"},
		"no letters":       {"", Project{Name: "123", Repo: "~/code/app"}, "prefix"},
		"no repo":          {"", Project{Name: "x"}, "repo is required"},
		"relative repo":    {"", Project{Name: "x", Repo: "code/app"}, "absolute path"},
		"relative claude":  {"", Project{Name: "x", Repo: "~/code/app", ClaudeConfigDir: ".claude"}, "claude_config_dir"},
		"missing repo":     {"", Project{Name: "x", Repo: "~/code/missing"}, "not a directory"},
		"repo is a file":   {"", Project{Name: "x", Repo: "~/file"}, "not a directory"},
		"taken name":       {existing, Project{Name: "app", Repo: "~/code/other", Prefix: "OTH"}, "already exists"},
		"taken prefix":     {existing, Project{Name: "apple", Repo: "~/code/other"}, "prefix APP is taken by project app"},
		"broken config":    {"projects:\n  app:\n    colour: red\n", Project{Name: "x", Repo: "~/code/app"}, "colour"},
		"flow style":       {"projects: {a: {repo: /a}}\n", Project{Name: "x", Repo: "~/code/app"}, "add it by hand"},
		"empty flow style": {"projects: {}\n", Project{Name: "x", Repo: "~/code/app"}, "add it by hand"},
		"second document":  {"projects:\n  a:\n    repo: /a\n...\n", Project{Name: "x", Repo: "~/code/app"}, "add it by hand"},
	}
	for name, tt := range tests {
		t.Run(name, func(t *testing.T) {
			s := projectStore(t)
			if err := os.WriteFile(filepath.Join(s.UserHome, "file"), nil, 0o644); err != nil {
				t.Fatal(err)
			}
			if tt.config != "" {
				writeConfig(t, s, tt.config, 0o644)
			}
			_, err := s.AddProject(tt.p)
			if err == nil || !strings.Contains(err.Error(), tt.wantErr) {
				t.Fatalf("err = %v; want one containing %q", err, tt.wantErr)
			}
			got, readErr := os.ReadFile(filepath.Join(s.Home, ConfigFile))
			if tt.config == "" && readErr == nil {
				t.Errorf("config.yml written:\n%s", got)
			}
			if tt.config != "" && string(got) != tt.config {
				t.Errorf("config.yml changed:\n%s", got)
			}
		})
	}
}
