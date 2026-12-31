// Link's plugin for dsh: each session's sandbox is set as the session
// starts, and its tools are waited for as long as Link's may take.
//
// dsh keeps the sandbox a session had in the session's own log and takes it
// up again with it, over its settings, so a chat begun in Link's sandbox
// would go on unconfined once dsh's own takes over.
//
// The log says the session's folder too, which dsh's own sandbox lets it
// write. Given a `workspace`, a session kept for any other path doesn't
// open: one that's a link would let it write wherever the link leads.
//
// dsh gives up on a tool after its MCP client's `toolCallTimeoutMs`, a
// minute, which its ACP has no way to set: it's set here, as each client
// reads its settings. Node's `fetch` gives up on any answer that hasn't
// begun after five minutes, or that says nothing for as long: a request to
// a tool's address waits as long as its client does.
//
// dsh's ACP waits for the service this provides (`sandbox.rs`), so no
// session opens before it, and dsh stops where it can't load.
export const name = "link-guard";
export const inject = ["permissionPresets", "agents"];

// What Node's `fetch` sends each request through, made with its first
// `Request`. dsh puts its own there as it starts.
const FETCHES = Symbol.for("undici.globalDispatcher.1");
const tools = new Set();
const patient = new WeakSet();
function waitFor(url, wait) {
  const { origin, pathname, search } = new URL(url);
  tools.add(origin + pathname + search);
  new Request(url);
  const fetches = globalThis[FETCHES];
  if (patient.has(fetches)) return;
  patient.add(fetches);
  const dispatch = fetches.dispatch.bind(fetches);
  fetches.dispatch = (request, handler) => {
    const tool = tools.has(`${request.origin}${request.path}`);
    const waits = { headersTimeout: wait, bodyTimeout: wait };
    return dispatch(tool ? { ...request, ...waits } : request, handler);
  };
}

export function apply(ctx, { preset, workspace, toolWaitMs }) {
  const waiting = (fiber, next) => {
    const config = next();
    if (fiber.runtime?.name !== "mcp-client") return config;
    if (config.url !== undefined) waitFor(config.url, toolWaitMs);
    return { ...config, toolCallTimeoutMs: toolWaitMs };
  };
  ctx.on("internal/config", waiting, { global: true, prepend: true });
  const guard = (agent) => {
    const { cwd } = agent.session.header;
    if (workspace !== undefined && cwd !== workspace) {
      throw new Error(`this chat was kept for ${cwd}, not for ${workspace}`);
    }
    ctx.permissionPresets.set(agent.session, preset);
  };
  ctx.on("agent/created", ({ agent }) => guard(agent));
  for (const agent of ctx.agents.list()) guard(agent);
  ctx.provide("linkGuard", { preset });
}
