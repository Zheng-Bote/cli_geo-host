// OpenCode plugin — runs deterministic `doc-gate` checks after documentation edits.
// Offline, zero LLM calls, fail-open. Deployed workspace-locally via `kit-init` into
// .opencode/plugins/doc-gate.js (canonical copy in .agents/plugins/opencode/doc-gate.js).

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

function resolveDocGateBin() {
  if (cachedBin && existsSync(cachedBin)) return cachedBin
  const candidates = [
    ...(process.env.PATH || "").split(delimiter).filter(Boolean),
    join(homedir(), ".local", "bin"),
  ]
  for (const dir of candidates) {
    const full = join(dir, "doc-gate")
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

function isDocumentationPath(path) {
  if (!path) return false
  const normalized = String(path).replace(/\\/g, "/").toLowerCase()
  if (normalized.endsWith(".md") || normalized.endsWith(".markdown") || normalized.endsWith(".svg")) {
    return true
  }
  if (normalized === "llms.txt" || normalized.endsWith("/llms.txt")) {
    return true
  }
  // YAML/OpenAPI-Pfade werden an doc-gate delegiert, damit projektspezifische
  // openapi_paths aus .doc-gate.json berücksichtigt werden.
  return normalized.endsWith(".yaml") || normalized.endsWith(".yml")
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
  return [...paths].filter(isDocumentationPath)
}

function runDocGate(bin, cwd, paths) {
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
  let length = 0
  for (const f of Array.isArray(data.findings) ? data.findings : []) {
    if (!f || typeof f !== "object") continue
    const key = `${f.file}\0${f.line}\0${f.check}\0${f.summary}`
    if (seenForSession.has(key)) continue
    const line = `[doc-gate ${f.severity || "FAIL"}] ${f.file}:${f.line} [${f.check}]: ${f.summary}`
    if (length + line.length + 1 > 2460) {
      lines.push("... [truncated by doc-gate]")
      break
    }
    seenForSession.add(key)
    lines.push(line)
    length += line.length + 1
  }
  if (lines.length === 0) return ""
  const text = "\n" + lines.join("\n")
  return text.length > 2500 ? text.slice(0, 2460) + "\n... [truncated by doc-gate]" : text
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

const DocGateOpenCodePlugin = {
  id: "doc-gate",

  // OpenCode 2.x
  async setup(ctx) {
    const bin = resolveDocGateBin()
    if (!bin) return
    const cwd = ctx?.location?.directory || ctx?.directory || process.cwd()
    const seenBySession = new Map()

    await ctx?.tool?.hook?.("execute.after", async (event) => {
      try {
        if (!event || (event.status && event.status !== "completed")) return
        const paths = collectEditedPaths(event.tool, event.input)
        if (paths.length === 0) return
        const data = await runDocGate(bin, cwd, paths)
        const sid = String(event.sessionID || "default")
        let seen = seenBySession.get(sid)
        if (!seen) {
          seen = new Set()
          seenBySession.set(sid, seen)
        }
        appendToResult(event, formatFindings(data, seen))
      } catch {
        // Fail open — never break an edit turn.
      }
    })
  },

  // OpenCode 1.x fallback
  async server(ctx) {
    const bin = resolveDocGateBin()
    if (!bin) return {}
    const cwd = ctx?.directory || process.cwd()
    const seenBySession = new Map()

    return {
      "tool.execute.after": async (input, output) => {
        try {
          const paths = collectEditedPaths(input?.tool, input?.args || output?.args)
          if (paths.length === 0) return
          const data = await runDocGate(bin, cwd, paths)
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

export default DocGateOpenCodePlugin
export { DocGateOpenCodePlugin }
