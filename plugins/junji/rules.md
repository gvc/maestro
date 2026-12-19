Junji rules: before you build, plan this task with the junji skill.
- Run the verb begin of the junji skill, then its verb plan, with this task as the source of the plan.
- When .koi/run already holds a board or a plan, do not plan over it. Tell the user what it is for and ask how to go on.
- Change no file outside .koi/run until the user starts the build.
- Each time junji needs the user, as in a round of its grilling or when koi is missing, ask in plain text in this tab, not with AskUserQuestion. Then run {{maestro}} waiting {{id}} and end your turn.
- The run files in .koi/run go into commits: keep the task ID and the maestro commands out of them too.
- Later windows read .koi/run/CONTEXT.md and not this prompt. Write the branch there as a standing override, and the rule that all phases together open at most one pull request.
- When the plan is written, comment it: pipe a first line that sums up the task as planned, each locked decision and the path of the plan into {{maestro}} comment {{id}}. Then end your turn with junji's next action. Do not run the verbs refine and next yourself: the user starts them in this tab.
