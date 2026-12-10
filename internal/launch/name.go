package launch

import (
	"path/filepath"
	"strings"
	"unicode/utf8"
)

// WorktreesDir is the directory, inside a project repository, that holds
// the task worktrees. Claude Code's own --worktree uses it too.
const WorktreesDir = ".claude/worktrees"

// WorktreePath returns the path of the worktree of task id in repo.
func WorktreePath(repo, id string) string {
	return filepath.Join(repo, filepath.FromSlash(WorktreesDir), id)
}

// Slug lengths, in bytes of the ASCII slug.
const (
	maxTitleSlug = 40
	maxUserSlug  = 20
)

// emptyTitleSlug stands for a title with no ASCII letter or digit in a
// branch name.
const emptyTitleSlug = "task"

// BranchName returns the name a task's branch starts from: <user>/<title
// slug>, all lower case, as in dev/launch-a-task. The task ID stays out,
// because reviewers see the branch on the pull request. An empty user slug
// drops the "<user>/" part; an empty title slug becomes "task". The name
// is not unique: Launch adds -2, -3 and so on when it is taken.
func BranchName(user, title string) string {
	name := slug(title, maxTitleSlug)
	if name == "" {
		name = emptyTitleSlug
	}
	if u := slug(user, maxUserSlug); u != "" {
		name = u + "/" + name
	}
	return name
}

// foldAccents turns common accented Latin letters into plain ASCII ones.
var foldAccents = strings.NewReplacer(
	"á", "a", "à", "a", "â", "a", "ã", "a", "ä", "a", "å", "a",
	"é", "e", "è", "e", "ê", "e", "ë", "e",
	"í", "i", "ì", "i", "î", "i", "ï", "i",
	"ó", "o", "ò", "o", "ô", "o", "õ", "o", "ö", "o",
	"ú", "u", "ù", "u", "û", "u", "ü", "u",
	"ç", "c", "ñ", "n", "ß", "ss",
)

// slug returns the words of s, lower case, ASCII letters and digits only,
// joined with "-". It keeps whole words while they fit in max bytes; a first
// word longer than max is cut.
func slug(s string, max int) string {
	s = foldAccents.Replace(strings.ToLower(s))
	words := strings.FieldsFunc(s, func(r rune) bool {
		return !(r >= 'a' && r <= 'z' || r >= '0' && r <= '9')
	})
	var b strings.Builder
	for _, w := range words {
		if b.Len() == 0 {
			b.WriteString(w[:min(len(w), max)])
			continue
		}
		if b.Len()+1+len(w) > max {
			break
		}
		b.WriteString("-" + w)
	}
	return b.String()
}

// maxTabTitle is the most runes of the task title in a tab label.
const maxTabTitle = 40

// TabLabel returns the label of the Rex tab of a task: its ID and title,
// the title cut to maxTabTitle runes. Runs of spaces and control
// characters become one space.
func TabLabel(id, title string) string {
	title = strings.Join(strings.Fields(strings.Map(func(r rune) rune {
		if isControl(r) {
			return ' '
		}
		return r
	}, title)), " ")
	if utf8.RuneCountInString(title) > maxTabTitle {
		r := []rune(title)
		title = strings.TrimSpace(string(r[:maxTabTitle-1])) + "…"
	}
	if title == "" {
		return id
	}
	return id + " " + title
}

func isControl(r rune) bool {
	return r < 0x20 || r == 0x7f || (r >= 0x80 && r < 0xa0)
}
