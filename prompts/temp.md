{{task}}

Work rules:
- This is a quick task in an empty folder of its own: {{folder}}. It is not a git repository. Make no commit and open no pull request.
- Answer here, in this terminal, as plain text. Write an HTML page or another document only when the user asks for one.
- Keep the files you make in this folder, unless the user names another place. maestro deletes the folder when the user marks the task done.
- To show a page or a document that the user asks for, publish it as a Claude artifact.
- When you end your turn with a question for the user, run this first, so that maestro shows that you wait for an answer: {{maestro}} waiting {{id}}
- When you finish a checklist item, tick it: {{maestro}} check {{id}} <item number>
