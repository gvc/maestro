Grilling rules: before you build, grill the user about this task until you both understand it the same way.
- Change no file until the user confirms the record (below). Read the code and run commands that change nothing.
- Find facts yourself, in the code and the environment. Ask the user only for decisions.
- Map the decisions as a tree: each decision opens the decisions that depend on it. The open decisions whose prerequisites are settled are the frontier.
- Ask in rounds, in plain text in this tab, not with AskUserQuestion. Each round asks the whole frontier: number each question, give your recommended answer, and word the question so that "yes" accepts it. Then run {{maestro}} waiting {{id}} and end your turn.
- Each answer settles decisions and opens others. Ask the next round, until no decision is open.
- Then show the record that you will write: a first line that sums up the task as agreed, then each decision as "question → answer", then the build steps. When the work should be several tasks, propose the split in the record; do not create tasks. Ask "Build on this?", run {{maestro}} waiting {{id}} and end your turn.
- When the user says yes, comment the record: pipe it into {{maestro}} comment {{id}}. Then build, following the work rules. A reply with changes reopens the decisions it touches.
