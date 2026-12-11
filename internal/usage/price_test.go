package usage

import (
	"math"
	"testing"
)

func TestCallCost(t *testing.T) {
	tests := []struct {
		name   string
		c      call
		want   float64
		priced bool
	}{
		{
			name: "every kind of token",
			c:    call{model: "claude-sonnet-5-5", input: 1e6, output: 1e6, cacheWrite5m: 1e6, cacheWrite1h: 1e6, cacheRead: 1e6},
			want: 2 + 10 + 2.5 + 4 + 0.10, priced: true,
		},
		{
			name: "web searches",
			c:    call{model: "claude-opus-5-5", output: 1e6, webSearches: 3},
			want: 20 + 0.03, priced: true,
		},
		{
			name: "snapshot date in the model ID",
			c:    call{model: "claude-haiku-4-5-20251001", input: 1e6},
			want: 1, priced: true,
		},
		{
			name: "fast mode",
			c:    call{model: "claude-opus-5-5", speed: "fast", input: 1e6, output: 1e6},
			want: 8 + 40, priced: true,
		},
		{
			name: "Haiku 5.5 prompt up to 100K tokens",
			c:    call{model: "claude-haiku-5-5", input: 50_000, cacheRead: 50_000, output: 1e6},
			want: 0.05*0.10 + 0.05*0.01 + 0.50, priced: true,
		},
		{
			name: "Haiku 5.5 prompt over 100K tokens",
			c:    call{model: "claude-haiku-5-5", input: 50_000, cacheRead: 50_001, output: 1e6},
			want: 0.05*0.50 + 0.050001*0.05 + 2.50, priced: true,
		},
		{
			name: "unknown model: web searches only",
			c:    call{model: "claude-future-9", input: 1e6, webSearches: 2},
			want: 0.02, priced: false,
		},
	}
	for _, tt := range tests {
		got, priced := tt.c.cost()
		if math.Abs(got-tt.want) > 1e-9 || priced != tt.priced {
			t.Errorf("%s: cost = %v, %v; want %v, %v", tt.name, got, priced, tt.want, tt.priced)
		}
	}
}

// A model without a price shows in Unpriced; its tokens still count.
func TestReadListsUnpricedModels(t *testing.T) {
	cfg := t.TempDir()
	write(t, cfg, "p/s1.jsonl",
		assistant("s1", repo, "m1", "q1", "claude-future-9", tokens{in: 5}),
		assistant("s1", repo, "m2", "q2", "claude-alpha-1", tokens{in: 5}),
		assistant("s1", repo, "m3", "q3", opus, tokens{out: 1e6}),
	)
	u := read(t, &Reader{}, cfg, repo).Dirs[repo]
	if u.Input != 10 || math.Abs(u.Cost-20) > 1e-9 {
		t.Errorf("input, cost = %d, %v; want 10, 20", u.Input, u.Cost)
	}
	if want := []string{"claude-alpha-1", "claude-future-9"}; len(u.Unpriced) != 2 || u.Unpriced[0] != want[0] || u.Unpriced[1] != want[1] {
		t.Errorf("unpriced = %q, want %q", u.Unpriced, want)
	}
}
