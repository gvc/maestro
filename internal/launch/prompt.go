package launch

import (
	"fmt"
	"strings"
	"time"

	"maestro/internal/store"
)

// Prompt returns the first prompt of a task's agent: the task, then the
// work rules. maestro is the absolute path of the maestro binary, which
// the agent runs to write back to the task.
func Prompt(t store.Task, branch, maestro string) string {
	var b strings.Builder
	fmt.Fprintf(&b, "Work on task %s of the project %s: %s\n", t.ID, t.Project, t.Title)
	if t.Description != "" {
		fmt.Fprintf(&b, "\n%s\n", t.Description)
	}
	if len(t.Checklist) > 0 {
		b.WriteString("\nChecklist:\n")
		for i, item := range t.Checklist {
			box := " "
			if item.Done {
				box = "x"
			}
			fmt.Fprintf(&b, "%d. [%s] %s\n", i+1, box, item.Text)
		}
	}
	if len(t.Comments) > 0 {
		b.WriteString("\nComments:\n")
		for _, c := range t.Comments {
			fmt.Fprintf(&b, "\n%s:\n%s\n", c.Time.Format(time.RFC3339), c.Text)
		}
	}
	cli := shellWord(maestro)
	fmt.Fprintf(&b, `
Work rules:
- Work in this worktree, on the branch %[1]s.
- Open a pull request only when you are asked for new work, such as a code or docs change. Open at most one pull request for this task.
- For a question, a review or an investigation, answer without a pull request. Write the answer as an HTML page outside this worktree and show it for review.
- To show a page, a document or another artifact for review, use scena when the scena command is available: scena open <file>. Without scena, publish it as a Claude artifact. Markdown files meant to be committed are not for review: commit them.
- To open a web page, use terminal-browser when the terminal-browser command is available: terminal-browser new-tab <url or file>. Without terminal-browser, use the default browser. With both commands, open the review with scena open --no-browser --json <file>, then open its launcher_url with terminal-browser new-tab.
- Commits and the pull request must not show that maestro tracks this work. Keep the task ID and the maestro commands out of their titles, messages, description and comments: write "Fix the login redirect", not "Fix the login redirect (%[2]s)".
- When you end your turn with a question for the user, run this first, so that maestro shows that you wait for an answer: %[3]s waiting %[2]s
- When you finish a checklist item, tick it: %[3]s check %[2]s <item number>
- When the pull request is open, comment a short summary with its link: %[3]s comment %[2]s "<summary and link>"
  (or pipe the text into %[3]s comment %[2]s)
`, branch, t.ID, cli)
	return b.String()
}

// GrillRules returns the rules, added after the launch prompt, that make
// the agent of task id grill the user about the task before it builds.
// maestro is the absolute path of the maestro binary.
func GrillRules(id, maestro string) string {
	return fmt.Sprintf(`
Grilling rules: before you build, grill the user about this task until you both understand it the same way.
- Change no file until the user confirms the record (below). Read the code and run commands that change nothing.
- Find facts yourself, in the code and the environment. Ask the user only for decisions.
- Map the decisions as a tree: each decision opens the decisions that depend on it. The open decisions whose prerequisites are settled are the frontier.
- Ask in rounds, in plain text in this tab, not with AskUserQuestion. Each round asks the whole frontier: number each question, give your recommended answer, and word the question so that "yes" accepts it. Then run %[2]s waiting %[1]s and end your turn.
- Each answer settles decisions and opens others. Ask the next round, until no decision is open.
- Then show the record that you will write: a first line that sums up the task as agreed, then each decision as "question → answer", then the build steps. When the work should be several tasks, propose the split in the record; do not create tasks. Ask "Build on this?", run %[2]s waiting %[1]s and end your turn.
- When the user says yes, comment the record: pipe it into %[2]s comment %[1]s. Then build, following the work rules. A reply with changes reopens the decisions it touches.
`, id, shellWord(maestro))
}

// shellWord returns s as one shell word: unchanged when it holds only safe
// characters, else single-quoted.
func shellWord(s string) string {
	safe := s != "" && strings.IndexFunc(s, func(r rune) bool {
		return !(r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' || strings.ContainsRune("/._-+:@", r))
	}) < 0
	if safe {
		return s
	}
	return "'" + strings.ReplaceAll(s, "'", `'\''`) + "'"
}
