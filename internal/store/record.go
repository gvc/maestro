package store

import (
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
)

// A record is one JSON file per task at <home>/<root>/<project>/<ID>.json:
// agent states and launch records.

func readRecord[T any](path string) (T, error) {
	var v T
	data, err := os.ReadFile(path)
	if err != nil {
		return v, err
	}
	if err := json.Unmarshal(data, &v); err != nil {
		return v, err
	}
	return v, nil
}

// writeRecord writes v as indented JSON with a final newline, through a
// temporary file and a rename.
func writeRecord(path string, v any) error {
	data, err := json.MarshalIndent(v, "", "  ")
	if err != nil {
		return err
	}
	return writeAtomic(path, append(data, '\n'), 0o644)
}

// lockRecords creates the record directory of project under root, locks it
// and returns the function that releases the lock.
func (s *Store) lockRecords(root, project string) (func(), error) {
	dir := filepath.Join(s.Home, root, project)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return nil, err
	}
	return lockDir(dir)
}

// records reads every record under root. A file that fails to parse is left
// out, and its error, prefixed with what and the task ID, is joined into the
// returned error. set gives each record its project and ID.
func records[T any](home, root, what string, set func(v *T, project, id string)) ([]T, error) {
	dir := filepath.Join(home, root)
	projects, err := os.ReadDir(dir)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	var out []T
	var errs []error
	for _, p := range projects {
		if !p.IsDir() || !projectNameRE.MatchString(p.Name()) {
			continue
		}
		entries, err := os.ReadDir(filepath.Join(dir, p.Name()))
		if err != nil {
			errs = append(errs, err)
			continue
		}
		for _, e := range entries {
			id, ok := strings.CutSuffix(e.Name(), ".json")
			if !ok || e.IsDir() || !ValidID(id) {
				continue
			}
			v, err := readRecord[T](filepath.Join(dir, p.Name(), e.Name()))
			if err != nil {
				errs = append(errs, fmt.Errorf("%s %s: %w", what, id, err))
				continue
			}
			set(&v, p.Name(), id)
			out = append(out, v)
		}
	}
	return out, errors.Join(errs...)
}
