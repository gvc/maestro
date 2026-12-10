package store

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"go.yaml.in/yaml/v3"
)

// AddProject adds project p to config.yml, which it creates when missing,
// and returns the config read back from the new file. The entry goes at
// the end of the projects mapping, indented like the entries above it; the
// rest of the file, comments included, stays as it is.
//
// Repo and ClaudeConfigDir are written as given, so a leading "~" stays.
// Both must be absolute or start with "~/", and Repo must be a directory.
// An empty Prefix is written as DefaultPrefix of the name.
func (s *Store) AddProject(p Project) (Config, error) {
	if !projectNameRE.MatchString(p.Name) {
		return Config{}, fmt.Errorf("project name %q must match %s", p.Name, projectNameRE)
	}
	if p.Prefix == "" {
		p.Prefix = DefaultPrefix(p.Name)
	}
	if !prefixRE.MatchString(p.Prefix) {
		return Config{}, fmt.Errorf("prefix %q must match %s", p.Prefix, prefixRE)
	}
	if p.Repo == "" {
		return Config{}, errors.New("repo is required")
	}
	for _, path := range []struct{ key, value string }{{"repo", p.Repo}, {"claude_config_dir", p.ClaudeConfigDir}} {
		if path.value != "" && !absoluteOrHome(path.value) {
			return Config{}, fmt.Errorf("%s %q must be an absolute path or start with ~/", path.key, path.value)
		}
	}
	if info, err := os.Stat(expandHome(p.Repo, s.UserHome)); err != nil || !info.IsDir() {
		return Config{}, fmt.Errorf("repo %s is not a directory", p.Repo)
	}

	if err := os.MkdirAll(s.Home, 0o755); err != nil {
		return Config{}, err
	}
	unlock, err := lockDir(s.Home)
	if err != nil {
		return Config{}, err
	}
	defer unlock()

	path := filepath.Join(s.Home, ConfigFile)
	perm := fs.FileMode(0o644)
	data, err := os.ReadFile(path)
	switch {
	case errors.Is(err, fs.ErrNotExist):
	case err != nil:
		return Config{}, err
	default:
		info, err := os.Stat(path)
		if err != nil {
			return Config{}, err
		}
		perm = info.Mode().Perm()
	}
	old, err := ParseConfig(data, s.UserHome)
	if err != nil {
		return Config{}, fmt.Errorf("%s: %w", path, err)
	}
	for _, o := range old.Projects {
		if o.Name == p.Name {
			return Config{}, fmt.Errorf("project %s already exists", p.Name)
		}
		if o.Prefix == p.Prefix {
			return Config{}, fmt.Errorf("prefix %s is taken by project %s", p.Prefix, o.Name)
		}
	}

	out, err := appendProject(data, p)
	if err != nil {
		return Config{}, err
	}
	// The append assumes a block-style projects mapping that ends the
	// file. Read the result back: it must hold the old projects plus p.
	added := p
	added.Repo = expandHome(p.Repo, s.UserHome)
	added.ClaudeConfigDir = expandHome(p.ClaudeConfigDir, s.UserHome)
	want := append(slices.Clone(old.Projects), added)
	slices.SortFunc(want, func(a, b Project) int { return strings.Compare(a.Name, b.Name) })
	cfg, err := ParseConfig(out, s.UserHome)
	if err != nil || !slices.Equal(cfg.Projects, want) {
		return Config{}, fmt.Errorf("cannot append the project to %s: add it by hand", path)
	}
	if err := writeAtomic(path, out, perm); err != nil {
		return Config{}, err
	}
	return cfg, nil
}

func absoluteOrHome(path string) bool {
	return path == "~" || strings.HasPrefix(path, "~/") || filepath.IsAbs(path)
}

// appendProject returns config.yml content with p appended. Empty keys are
// left out.
func appendProject(data []byte, p Project) ([]byte, error) {
	indent, step, hasKey := configIndent(data)
	var b bytes.Buffer
	b.Write(data)
	if len(data) > 0 && data[len(data)-1] != '\n' {
		b.WriteByte('\n')
	}
	if !hasKey {
		b.WriteString("projects:\n")
	}
	name, err := yamlScalar(p.Name)
	if err != nil {
		return nil, err
	}
	fmt.Fprintf(&b, "%s%s:\n", strings.Repeat(" ", indent), name)
	keys := []struct{ key, value string }{
		{"repo", p.Repo},
		{"prefix", p.Prefix},
		{"claude_config_dir", p.ClaudeConfigDir},
		{"permission_mode", p.PermissionMode},
	}
	for _, kv := range keys {
		if kv.value == "" {
			continue
		}
		v, err := yamlScalar(kv.value)
		if err != nil {
			return nil, err
		}
		fmt.Fprintf(&b, "%s%s: %s\n", strings.Repeat(" ", indent+step), kv.key, v)
	}
	return b.Bytes(), nil
}

// configIndent reads how config.yml indents: the column of the project
// names (indent), how much deeper their keys sit (step), and whether the
// file has a projects key. Both widths default to 2.
func configIndent(data []byte) (indent, step int, hasKey bool) {
	indent, step = 2, 2
	var doc yaml.Node
	if yaml.Unmarshal(data, &doc) != nil || len(doc.Content) == 0 {
		return indent, step, false
	}
	root := doc.Content[0]
	for i := 0; i+1 < len(root.Content); i += 2 {
		if root.Content[i].Value != "projects" {
			continue
		}
		hasKey = true
		projects := root.Content[i+1]
		if projects.Kind != yaml.MappingNode || len(projects.Content) < 2 {
			break
		}
		indent = projects.Content[0].Column - 1
		if first := projects.Content[1]; first.Kind == yaml.MappingNode && len(first.Content) > 0 {
			step = max(first.Content[0].Column-1-indent, 1)
		}
	}
	return indent, step, hasKey
}
