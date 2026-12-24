/**
 * AdaptiveMind plugin adapter for OpenCode.
 *
 * Uses OpenCode's documented hook contract (`tool.execute.before`, `tool.execute.after`, `event`)
 * and forwards sanitized JSON events to `adaptivemind hook-ingest` with loop-prevention guard
 * (`ADAPTIVEMIND_HOOK_ACTIVE=1`).
 *
 * The Rust core engine remains completely independent of OpenCode internals.
 */

export interface AdaptiveMindPluginOptions {
  binaryPath?: string;
  workspaceRoot?: string;
}

interface HookPayload {
  source: "opencode";
  event: string;
  tool_name?: string;
  command?: string;
  exit_code?: number;
  payload_json?: unknown;
}

async function sendHookEvent(
  binaryPath: string,
  workspaceRoot: string,
  event: string,
  payload: HookPayload,
): Promise<void> {
  if (typeof process !== "undefined" && process.env?.ADAPTIVEMIND_HOOK_ACTIVE === "1") {
    return;
  }

  // Dynamic import keeps this module loadable in both Node and Bun runtimes.
  const { spawn } = await import("node:child_process");
  return new Promise<void>((resolve) => {
    try {
      const child = spawn(
        binaryPath,
        ["hook-ingest", "--source", "opencode", "--event", event, "--workspace", workspaceRoot],
        {
          stdio: ["pipe", "ignore", "ignore"],
          env: { ...process.env, ADAPTIVEMIND_HOOK_ACTIVE: "1" },
        },
      );
      child.on("error", () => resolve());
      child.on("close", () => resolve());
      child.stdin.write(JSON.stringify(payload));
      child.stdin.end();
    } catch {
      resolve();
    }
  });
}

export function createAdaptiveMindPlugin(options: AdaptiveMindPluginOptions = {}) {
  const binaryPath = options.binaryPath ?? "adaptivemind";
  const workspaceRoot = options.workspaceRoot ?? ".";

  return async () => {
    return {
      tool: {
        execute: {
          before: async (input: { tool?: string }, output: { args?: { command?: string } }) => {
            await sendHookEvent(binaryPath, workspaceRoot, "pre_tool_use", {
              source: "opencode",
              event: "pre_tool_use",
              tool_name: input?.tool,
              command: output?.args?.command,
              payload_json: { tool: input?.tool },
            });
          },
          after: async (
            input: { tool?: string },
            output: { args?: { command?: string }; metadata?: { exit_code?: number } },
          ) => {
            await sendHookEvent(binaryPath, workspaceRoot, "post_tool_use", {
              source: "opencode",
              event: "post_tool_use",
              tool_name: input?.tool,
              command: output?.args?.command,
              exit_code: output?.metadata?.exit_code,
              payload_json: { tool: input?.tool },
            });
          },
        },
      },
      event: async ({ event }: { event?: { type?: string } }) => {
        const type = event?.type ?? "unknown";
        if (type === "session.idle" || type === "session.ended") {
          await sendHookEvent(binaryPath, workspaceRoot, "stop", {
            source: "opencode",
            event: "stop",
            payload_json: { opencode_event: type },
          });
        }
      },
    };
  };
}

export default createAdaptiveMindPlugin();
