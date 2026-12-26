// Zero's check before OpenCode runs a shell command, as an OpenCode 2 plugin (zerod's own.rs writes it in the
// standalone's plugin folder and names it in OPENCODE_CONFIG_CONTENT's "plugins"): `zero server check` refuses a dev
// server or watcher started by hand, and the refusal, thrown, is the tool's result, with the `zero server` command to
// run instead. Its shell tool alone: an MCP tool's `command` (zero_run's, say) is no shell line to refuse.
import { spawnSync } from "node:child_process"

export default {
  id: "zero-servers",
  setup: async (ctx) => {
    if (typeof ctx?.tool?.hook !== "function") return async () => {}
    const registered = await ctx.tool.hook("execute.before", async (call) => {
      const command = call?.input?.command
      if (!["shell", "bash"].includes(call?.tool) || typeof command !== "string") return
      const hook = JSON.stringify({ tool_name: "Bash", tool_input: { command }, cwd: process.cwd() })
      const ran = spawnSync("zero", ["server", "check"], { input: hook, encoding: "utf8", timeout: 10000 })
      if (ran.status === 2) throw new Error(ran.stderr.trim())
    })
    return async () => {
      if (typeof registered === "function") await registered()
      else await registered?.dispose?.()
    }
  },
}
