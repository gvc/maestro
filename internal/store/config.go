package store

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"time"

	"go.yaml.in/yaml/v3"
)

// ConfigFile is the name of the configuration file inside the maestro home.
const ConfigFile = "config.yml"

// Project is one entry of config.yml.
type Project struct {
	// Name is the key of the project in config.yml and the name of its
	// directory under projects/.
	Name string `yaml:"-"`
	// Repo is the absolute path of the project's git repository.
	Repo string `yaml:"repo"`
	// Prefix starts every task ID of the project, as in MAE-12.
	Prefix string `yaml:"prefix"`
	// ClaudeConfigDir is the CLAUDE_CONFIG_DIR given to the project's agents.
	// Empty means the agent inherits the environment unchanged.
	ClaudeConfigDir string `yaml:"claude_config_dir"`
	// PermissionMode is passed to Claude Code as --permission-mode when set.
	PermissionMode string `yaml:"permission_mode"`
	// Model is passed to Claude Code as --model. Empty means the launcher's
	// default, opus.
	Model string `yaml:"model"`
	// KeepDoneDays is how many days a done task stays in the Done view.
	// Zero means DefaultKeepDoneDays.
	KeepDoneDays int `yaml:"keep_done_days"`
}

// DefaultKeepDoneDays is how many days a done task stays in the Done view
// when its project sets no keep_done_days, or is not in config.yml.
const DefaultKeepDoneDays = 7

// KeepDone is how long a done task of the project stays in the Done view.
func (p Project) KeepDone() time.Duration {
	days := p.KeepDoneDays
	if days <= 0 {
		days = DefaultKeepDoneDays
	}
	return time.Duration(days) * 24 * time.Hour
}

// Config is the parsed config.yml.
type Config struct {
	Projects []Project
}

// Project returns the project with the given name.
func (c Config) Project(name string) (Project, bool) {
	for _, p := range c.Projects {
		if p.Name == name {
			return p, true
		}
	}
	return Project{}, false
}

var (
	projectNameRE = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9._-]*$`)
	prefixRE      = regexp.MustCompile(`^[A-Z][A-Z0-9]*$`)
)

type configFile struct {
	Projects map[string]Project `yaml:"projects"`
}

// LoadConfig reads config.yml from the maestro home. userHome replaces a
// leading "~" in paths. A missing file is an error that wraps fs.ErrNotExist.
func LoadConfig(home, userHome string) (Config, error) {
	path := filepath.Join(home, ConfigFile)
	data, err := os.ReadFile(path)
	if err != nil {
		if errors.Is(err, fs.ErrNotExist) {
			return Config{}, fmt.Errorf("no config at %s: %w", path, err)
		}
		return Config{}, err
	}
	cfg, err := ParseConfig(data, userHome)
	if err != nil {
		return Config{}, fmt.Errorf("%s: %w", path, err)
	}
	return cfg, nil
}

// ParseConfig parses config.yml content. userHome replaces a leading "~"
// in paths. Projects are returned sorted by name.
func ParseConfig(data []byte, userHome string) (Config, error) {
	var raw configFile
	dec := yaml.NewDecoder(bytes.NewReader(data))
	dec.KnownFields(true)
	if err := dec.Decode(&raw); err != nil && !errors.Is(err, io.EOF) {
		return Config{}, err
	}
	var cfg Config
	prefixes := map[string]string{}
	names := make([]string, 0, len(raw.Projects))
	for name := range raw.Projects {
		names = append(names, name)
	}
	sort.Strings(names)
	for _, name := range names {
		p := raw.Projects[name]
		if !projectNameRE.MatchString(name) {
			return Config{}, fmt.Errorf("project %q: name must match %s", name, projectNameRE)
		}
		p.Name = name
		if p.Repo == "" {
			return Config{}, fmt.Errorf("project %q: repo is required", name)
		}
		if p.KeepDoneDays < 0 {
			return Config{}, fmt.Errorf("project %q: keep_done_days must not be negative", name)
		}
		p.Repo = expandHome(p.Repo, userHome)
		p.ClaudeConfigDir = expandHome(p.ClaudeConfigDir, userHome)
		if p.Prefix == "" {
			p.Prefix = DefaultPrefix(name)
		}
		if !prefixRE.MatchString(p.Prefix) {
			return Config{}, fmt.Errorf("project %q: prefix %q must match %s", name, p.Prefix, prefixRE)
		}
		if other, ok := prefixes[p.Prefix]; ok {
			return Config{}, fmt.Errorf("projects %q and %q share the prefix %q", other, name, p.Prefix)
		}
		prefixes[p.Prefix] = name
		cfg.Projects = append(cfg.Projects, p)
	}
	return cfg, nil
}

// DefaultPrefix is the prefix of a project that sets none: the first three
// letters or digits of the name, upper-cased, skipping leading digits so the
// prefix starts with a letter. It is empty when the name has no letter.
func DefaultPrefix(name string) string {
	var b strings.Builder
	for _, r := range strings.ToUpper(name) {
		isLetter := r >= 'A' && r <= 'Z'
		isDigit := r >= '0' && r <= '9'
		if isLetter || (isDigit && b.Len() > 0) {
			b.WriteRune(r)
		}
		if b.Len() == 3 {
			break
		}
	}
	return b.String()
}

func expandHome(path, userHome string) string {
	if path == "~" {
		return userHome
	}
	if strings.HasPrefix(path, "~/") {
		return filepath.Join(userHome, path[2:])
	}
	return path
}
