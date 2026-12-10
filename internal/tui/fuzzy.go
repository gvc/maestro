package tui

import (
	"cmp"
	"slices"
	"strings"

	"maestro/internal/store"
)

// matchProjects returns the indexes of the projects whose prefix or name
// matches query, best match first. An empty query matches every project,
// in config order.
//
// Matching ignores case and spaces in the query. From best to worst: the
// whole prefix or name, its start, a run of letters inside it, then its
// letters in order with gaps, fewer gaps first. Ties keep config order.
func matchProjects(query string, projects []store.Project) []int {
	q := strings.ToLower(strings.Join(strings.Fields(query), ""))
	if q == "" {
		all := make([]int, len(projects))
		for i := range all {
			all[i] = i
		}
		return all
	}
	type match struct {
		index int
		score score
	}
	var ms []match
	for i, p := range projects {
		best, ok := fuzzyScore(q, strings.ToLower(p.Prefix))
		if s, nameOK := fuzzyScore(q, strings.ToLower(p.Name)); nameOK && (!ok || s.less(best)) {
			best, ok = s, true
		}
		if ok {
			ms = append(ms, match{i, best})
		}
	}
	slices.SortStableFunc(ms, func(a, b match) int {
		return cmp.Or(cmp.Compare(a.score.tier, b.score.tier), cmp.Compare(a.score.cost, b.score.cost))
	})
	out := make([]int, len(ms))
	for i, m := range ms {
		out[i] = m.index
	}
	return out
}

// score ranks one match: lower tiers are better, and inside a tier lower
// costs are.
type score struct{ tier, cost int }

func (s score) less(o score) bool {
	return s.tier < o.tier || (s.tier == o.tier && s.cost < o.cost)
}

// fuzzyScore matches lower-case q against lower-case s.
func fuzzyScore(q, s string) (score, bool) {
	switch {
	case q == s:
		return score{0, 0}, true
	case strings.HasPrefix(s, q):
		return score{1, len(s) - len(q)}, true // shorter names first
	}
	if i := strings.Index(s, q); i >= 0 {
		return score{2, i}, true // earlier runs first
	}
	gaps, ok := subsequenceGaps(q, s)
	return score{3, gaps}, ok
}

// subsequenceGaps reports whether the runes of q appear in s in order, and
// the fewest runes of s between them in any such match.
func subsequenceGaps(q, s string) (int, bool) {
	qr, sr := []rune(q), []rune(s)
	best, found := 0, false
	for start := range sr {
		if sr[start] != qr[0] {
			continue
		}
		j, end := 1, start
		for k := start + 1; k < len(sr) && j < len(qr); k++ {
			if sr[k] == qr[j] {
				j, end = j+1, k
			}
		}
		if j < len(qr) {
			break // later starts match no more
		}
		if gaps := end - start + 1 - len(qr); !found || gaps < best {
			best, found = gaps, true
		}
	}
	return best, found
}
