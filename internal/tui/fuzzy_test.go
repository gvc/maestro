package tui

import (
	"slices"
	"testing"

	"maestro/internal/store"
)

// manyProjects is a config of seven projects, in config.yml order.
var manyProjects = []store.Project{
	{Name: "dotfiles", Prefix: "DOT"},
	{Name: "extensions-platform", Prefix: "EXT"},
	{Name: "faststore-cloud", Prefix: "FAS"},
	{Name: "maestro", Prefix: "MAE"},
	{Name: "maestro-test", Prefix: "MTR"},
	{Name: "quiet", Prefix: "QUI"},
	{Name: "workbench", Prefix: "WOR"},
}

func TestMatchProjects(t *testing.T) {
	tests := []struct {
		query string
		want  []string
	}{
		{"", []string{"dotfiles", "extensions-platform", "faststore-cloud", "maestro", "maestro-test", "quiet", "workbench"}},
		{"  ", []string{"dotfiles", "extensions-platform", "faststore-cloud", "maestro", "maestro-test", "quiet", "workbench"}},
		{"ext", []string{"extensions-platform"}},                  // whole prefix
		{"MTR", []string{"maestro-test", "maestro"}},              // whole prefix, then m-t-r in maestro
		{"mae", []string{"maestro", "maestro-test"}},              // whole prefix beats the start of a name
		{"maes", []string{"maestro", "maestro-test"}},             // starts of names, shorter first
		{"maestro", []string{"maestro", "maestro-test"}},          // whole name, then its start
		{"cloud", []string{"faststore-cloud"}},                    // a run inside the name
		{"test", []string{"maestro-test", "extensions-platform"}}, // a run, then e-x-t-e-n-s-…-t
		{"fs", []string{"faststore-cloud", "dotfiles"}},           // letters in order, fewer gaps first
		{"fast cloud", []string{"faststore-cloud"}},               // spaces ignored
		{"Wb", []string{"workbench"}},                             // case ignored
		{"ep", []string{"extensions-platform"}},
		{"zzz", nil},
		{"o", []string{"dotfiles", "workbench", "faststore-cloud", "maestro", "maestro-test", "extensions-platform"}}, // earlier runs first: index 1, 6, 7
	}
	for _, tt := range tests {
		var got []string
		for _, i := range matchProjects(tt.query, manyProjects) {
			got = append(got, manyProjects[i].Name)
		}
		if !slices.Equal(got, tt.want) {
			t.Errorf("matchProjects(%q) = %q; want %q", tt.query, got, tt.want)
		}
	}
}

func TestSubsequenceGapsFindsTheTightestMatch(t *testing.T) {
	// The first m-t pair has 4 runes between, the last none.
	if gaps, ok := subsequenceGaps("mt", "maestro-mt"); !ok || gaps != 0 {
		t.Errorf("gaps = %d, %v; want 0", gaps, ok)
	}
	if _, ok := subsequenceGaps("tm", "maestro"); ok {
		t.Error("out-of-order runes matched")
	}
}
