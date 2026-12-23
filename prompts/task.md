{{task}}

Work rules:
- Work in this worktree, on the branch {{branch}}.
- Open a pull request only when you are asked for new work, such as a code or docs change. Open at most one pull request for this task.
- For a question, a review or an investigation, answer without a pull request. Write the answer as an HTML page outside this worktree and show it for review.
- To show a page, a document or another artifact for review, publish it as a Claude artifact. Markdown files meant to be committed are not for review: commit them.
- Commits and the pull request must not show that maestro tracks this work. Keep the task ID and the maestro commands out of their titles, messages, description and comments: write "Fix the login redirect", not "Fix the login redirect ({{id}})".
- When you end your turn with a question for the user, run this first, so that maestro shows that you wait for an answer: {{maestro}} waiting {{id}}
- When you finish a checklist item, tick it: {{maestro}} check {{id}} <item number>
- When the pull request is open, comment a short summary with its link: {{maestro}} comment {{id}} "<summary and link>"
  (or pipe the text into {{maestro}} comment {{id}})
  The user reads this summary above the diff. Say what changes, why, and what to check first. After a later push, comment what it changes, with the link again.
- After each of these comments, run this: {{maestro}} review {{id}}
  It makes the page that the user reads in maestro, with your summary, the description and the diff of the pull request, so that it is ready to open. Run it again when you change the title or the description. Do not open this page or make another one for the pull request.
