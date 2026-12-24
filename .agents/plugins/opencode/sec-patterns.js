// OpenCode plugin — runs deterministic `sec-patterns` checks after file edits.
// Zero LLM calls, offline, fail-open. Deployed workspace-locally via `kit-init` into
// .opencode/plugins/sec-patterns.js (canonical copy in .agents/plugins/opencode/sec-patterns.js).

import { execFile } from "node:child_process"
import { existsSync, statSync } from "node:fs"
import { homedir } from "node:os"
import { delimiter, join } from "node:path"

const EDIT_TOOLS = new Set([
  "edit",
  "write",
  "multiedit",
  "multi_edit",
  "patch",
  "apply_patch",
  "notebookedit",
  "notebook_edit",
])

let cachedBin = null

function resolveSecPatternsBin() {
  if (cachedBin && existsSync(cachedBin)) return cachedBin
  const candidates = [
    ...(process.env.PATH || "").split(delimiter).filter(Boolean),
    join(homedir(), ".local", "bin"),
  ]
  for (const dir of candidates) {
    const full = join(dir, "sec-patterns")
    try {
      if (existsSync(full) && !statSync(full).isDirectory()) {
        cachedBin = full
        return full
      }
    } catch {
      continue
    }
  }
  return null
}

function extractPatchPaths(patchText) {
  if (typeof patchText !== "string" || !patchText) return []
  const out = new Set()
  for (const line of patchText.split(/\r?\n/)) {
    const m1 = /^\*\*\* (?:Update|Add) File:\s+(.+?)\s*$/.exec(line)
    if (m1 && m1[1]) {
      out.add(m1[1])
      continue
    }
    const m2 = /^\+\+\+ b\/(.+?)\s*$/.exec(line)
    if (m2 && m2[1] && m2[1] !== "/dev/null") {
      out.add(m2[1])
    }
  }
  return [...out]
}

function collectEditedPaths(toolName, input) {
  const t = String(toolName || "").toLowerCase()
  if (!EDIT_TOOLS.has(t) && !t.includes("edit") && !t.includes("write") && !t.includes("patch")) {
    return []
  }
  if (!input || typeof input !== "object") return []
  const paths = new Set()
  for (const key of ["filePath", "file_path", "path"]) {
    if (typeof input[key] === "string" && input[key].trim()) {
      paths.add(input[key].trim())
    }
  }
  const patchText = input.patchText || input.patch || (t.includes("patch") ? input.input : "")
  for (const p of extractPatchPaths(patchText)) paths.add(p)
  return [...paths]
}

function runSecPatterns(bin, cwd, paths) {
  return new Promise((resolve) => {
    execFile(
      bin,
      ["--dir", cwd, "--only-new", "--json", "--files", ...paths],
      { timeout: 5000, maxBuffer: 512 * 1024 },
      (_err, stdout) => {
        if (!stdout || !stdout.trim()) return resolve(null)
        try {
          resolve(JSON.parse(stdout))
        } catch {
          resolve(null)
        }
      },
    )
  })
}

function formatFindings(data, seenForSession) {
  if (!data || typeof data !== "object") return ""
  const lines = []

  // Live keys are always reported until removed.
  for (const k of Array.isArray(data.keys) ? data.keys : []) {
    const more = k.count > 1 ? ` (+${k.count - 1} more)` : ""
    lines.push(
      `[sec-patterns CRITICAL] ${k.file}:${k.line} — ${k.kind}${more}: remove secret from code/git immediately.`,
    )
  }

  // Pattern warnings are deduplicated per (session, file, rule).
  for (const f of Array.isArray(data.patterns) ? data.patterns : []) {
    const key = `${f.file}\0${f.rule}`
    if (seenForSession.has(key)) continue
    seenForSession.add(key)
    lines.push(`[sec-patterns WARN] ${f.file} [${f.rule}]: ${f.summary}`)
  }

  if (lines.length === 0) return ""
  const text = "\n" + lines.join("\n")
  return text.length > 2500 ? text.slice(0, 2460) + "\n... [truncated by sec-patterns]" : text
}

function appendToResult(event, extra) {
  if (!extra) return
  if (event.result && typeof event.result === "object" && !Array.isArray(event.result)) {
    const content = Array.isArray(event.result.content)
      ? event.result.content
      : typeof event.result.content === "string"
        ? [{ type: "text", text: event.result.content }]
        : typeof event.result.output === "string"
          ? [{ type: "text", text: event.result.output }]
          : []
    event.result = {
      ...event.result,
      content: [...content, { type: "text", text: extra }],
    }
    return
  }
  if (typeof event.result === "string") {
    event.result = `${event.result}${extra}`
  }
}

const SecPatternsOpenCodePlugin = {
  id: "sec-patterns",

  // OpenCode 2.x
  async setup(ctx) {
    const bin = resolveSecPatternsBin()
    if (!bin) return
    const cwd = ctx?.location?.directory || ctx?.directory || process.cwd()
    const seenBySession = new Map()

    await ctx?.tool?.hook?.("execute.after", async (event) => {
      try {
        if (!event || (event.status && event.status !== "completed")) return
        const paths = collectEditedPaths(event.tool, event.input)
        if (paths.length === 0) return
        const data = await runSecPatterns(bin, cwd, paths)
        const sid = String(event.sessionID || "default")
        let seen = seenBySession.get(sid)
        if (!seen) {
          seen = new Set()
          seenBySession.set(sid, seen)
        }
        const extra = formatFindings(data, seen)
        appendToResult(event, extra)
      } catch {
        // Fail open — never break an edit turn.
      }
    })
  },

  // OpenCode 1.x fallback
  async server(ctx) {
    const bin = resolveSecPatternsBin()
    if (!bin) return {}
    const cwd = ctx?.directory || process.cwd()
    const seenBySession = new Map()

    return {
      "tool.execute.after": async (input, output) => {
        try {
          const paths = collectEditedPaths(input?.tool, input?.args || output?.args)
          if (paths.length === 0) return
          const data = await runSecPatterns(bin, cwd, paths)
          const sid = String(input?.sessionID || "default")
          let seen = seenBySession.get(sid)
          if (!seen) {
            seen = new Set()
            seenBySession.set(sid, seen)
          }
          const extra = formatFindings(data, seen)
          if (extra && output && typeof output.output === "string") {
            output.output += extra
          }
        } catch {
          // Fail open.
        }
      },
    }
  },
}

export default SecPatternsOpenCodePlugin
export { SecPatternsOpenCodePlugin }
