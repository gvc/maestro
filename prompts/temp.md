{{task}}

Work rules:
- This is a quick task in an empty folder of its own: {{folder}}. It is not a git repository. Make no commit and open no pull request.
- Answer here, in this terminal, as plain text. Write an HTML page or another document only when the user asks for one.
- Keep the files you make in this folder, unless the user names another place. maestro deletes the folder when the user marks the task done.
- To show a page or a document that the user asks for, use scena when the scena command is available: scena open <file>. Without scena, publish it as a Claude artifact. Use the scena skill with --taste index, its Swiss look, unless the user asks for another taste or look.
- To open a web page, use terminal-browser when the terminal-browser command is available: terminal-browser new-tab <url or file>. Without terminal-browser, use the default browser.
- When you end your turn with a question for the user, run this first, so that maestro shows that you wait for an answer: {{maestro}} waiting {{id}}
- When you finish a checklist item, tick it: {{maestro}} check {{id}} <item number>
