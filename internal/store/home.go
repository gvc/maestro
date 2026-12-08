// Package store reads and writes maestro's configuration and task files
// under the maestro home directory (~/.maestro by default).
package store

import (
	"errors"
	"path/filepath"
)

// HomeEnv names the environment variable that overrides the maestro home.
const HomeEnv = "MAESTRO_HOME"

// Home returns the maestro home directory: $MAESTRO_HOME when set,
// otherwise $HOME/.maestro.
func Home(getenv func(string) string) (string, error) {
	if h := getenv(HomeEnv); h != "" {
		return filepath.Clean(h), nil
	}
	userHome := getenv("HOME")
	if userHome == "" {
		return "", errors.New("cannot find the maestro home: neither MAESTRO_HOME nor HOME is set")
	}
	return filepath.Join(userHome, ".maestro"), nil
}
