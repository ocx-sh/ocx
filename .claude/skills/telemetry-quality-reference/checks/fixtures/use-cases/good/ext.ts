import { spawn } from "child_process"
if (vscode.env.isTelemetryEnabled) { spawn("tool", [], { env }) }
const apiKey = process.env.INGEST
sessionId = randomUUID()
