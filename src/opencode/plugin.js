// maestro's plugin for opencode 2. It reports the state of the agent of a maestro task to
// `maestro hook --agent opencode <ID>`, in the payload form of Claude Code's hooks. maestro writes
// this file, and loads it only in the agents that it starts, which have the task and the maestro
// binary in their environment.
import { spawn } from "node:child_process";

// The events of a session that tell the state. They count only for a root session: the session of
// a subagent starts and ends inside a turn of its root.
const SESSION_EVENTS = new Set([
  "session.created",
  "session.execution.started",
  "session.execution.succeeded",
  "session.execution.failed",
  "session.execution.interrupted",
]);

// The events of a request to the user. They count for any session: a subagent waits for the user
// too.
const REQUEST_EVENTS = new Set([
  "permission.asked",
  "permission.replied",
  "form.created",
  "form.replied",
  "form.cancelled",
]);

// The deepest chain of subagents that the plugin follows to its root.
const MAX_DEPTH = 32;

export default {
  id: "maestro",
  async setup(ctx) {
    const task = process.env.MAESTRO_TASK;
    const maestro = process.env.MAESTRO_BIN;
    if (!task || !maestro || typeof ctx?.event?.subscribe !== "function") {
      return async () => {};
    }

    // The parent of each session that the plugin has seen; "" for a root session.
    const parents = new Map();
    const parentOf = async (id) => {
      if (!parents.has(id)) {
        let parent = "";
        try {
          const found = await ctx.session.get({ sessionID: id });
          parent = (found?.data ?? found)?.parentID ?? "";
        } catch {
          // A session that cannot be read counts as a root.
        }
        parents.set(id, parent);
      }
      return parents.get(id);
    };
    const rootOf = async (id) => {
      for (let depth = 0; depth < MAX_DEPTH; depth++) {
        const parent = await parentOf(id);
        if (!parent) return id;
        id = parent;
      }
      return id;
    };

    // Runs maestro with the payload of one event. maestro writes nothing that the plugin reads,
    // and an error of maestro must not disturb the agent.
    const report = (event, sessionID) =>
      new Promise((resolve) => {
        const child = spawn(maestro, ["hook", "--agent", "opencode", task], {
          stdio: ["pipe", "ignore", "ignore"],
        });
        child.on("error", resolve);
        child.on("close", resolve);
        child.stdin.on("error", () => {});
        child.stdin.end(JSON.stringify({ hook_event_name: event, session_id: sessionID }));
      });

    const controller = new AbortController();
    const consume = async () => {
      for await (const event of ctx.event.subscribe({ signal: controller.signal })) {
        const type = event?.type;
        if (!SESSION_EVENTS.has(type) && !REQUEST_EVENTS.has(type)) continue;
        const data = event.data ?? {};
        const id = data.sessionID ?? data.form?.sessionID;
        if (typeof id !== "string" || !id) continue;
        if (type === "session.created") parents.set(id, data.parentID ?? "");
        const root = await rootOf(id);
        if (SESSION_EVENTS.has(type) && root !== id) continue;
        // One at a time, so that maestro writes the states in their order.
        await report(type, root);
      }
    };
    const consuming = consume().catch(() => {});
    return async () => {
      controller.abort();
      await consuming;
    };
  },
};
