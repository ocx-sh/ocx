---
paths:
  - ".github/ISSUE_TEMPLATE/**"
---

# GitHub Workflow — Issues & Pull Requests

**Never create issues or PRs without user approval.** Push triggers CI, real cost.

## Tooling: MCP first

Prefer `mcp__github__*` MCP tools (typed). `gh` = fallback when MCP lacks parity (label admin, org issue-type admin, ad-hoc JSON projections) or a parallel session uses `gh`. With `GITHUB_TOKEN` set, `gh` uses it and ignores stored creds — prefix `env -u GITHUB_TOKEN gh ...` for stored-cred scopes (e.g. `admin:org`).

| Action | MCP tool | `gh` fallback |
|--------|----------|---------------|
| Create/update issue | `mcp__github__issue_write` (supports `type:`) | `gh issue create/edit` |
| Read issue | `mcp__github__issue_read` | `gh issue view` |
| List issues | `mcp__github__list_issues` | `gh issue list` |
| List org issue types | `mcp__github__list_issue_types` | `gh api /orgs/{org}/issue-types` |
| Create PR | `mcp__github__create_pull_request` | `gh pr create` |
| Read PR | `mcp__github__pull_request_read` | `gh pr view` |
| List PRs | `mcp__github__list_pull_requests` | `gh pr list` |
| PR review | `mcp__github__pull_request_review_write` | `gh pr review` |
| Comment | `mcp__github__add_issue_comment` | `gh issue/pr comment` |
| Threaded PR reply | `mcp__github__add_reply_to_pull_request_comment` | `gh api` |

---

## Issue Types (org-level, `ocx-sh`)

Every issue MUST have a type. Types replace the old `bug` / `enhancement` / `chore` labels entirely. Types do NOT apply to PRs — use labels on PRs.

| Type | When to use |
|------|-------------|
| **Bug** | Broken behavior, unexpected output, crash, spec deviation |
| **Feature** | New user-facing capability, command, or behavior |
| **Task** | Internal work, no user-visible capability — refactor, CI, tooling, chore, AI-config maintenance |
| **Documentation** | Docs-only: website, user guide, `--help`, ADRs, man pages |
| **Performance** | Measurable throughput / latency / memory / RSS change |
| **Security** | Vulnerability, hardening, auth, credentials, secret handling |

**Ambiguous**: perf-motivated refactor = **Performance**, not Task. Bug fix adding a new flag = **Bug**. New doc site feature (beyond content) = **Feature**.

Discover types: `mcp__github__list_issue_types` (or `env -u GITHUB_TOKEN gh api /orgs/ocx-sh/issue-types`).

**Setting type.** Prefer `mcp__github__issue_write` (`type:`). `gh issue create/edit` has no `--type` flag — use GraphQL `updateIssue` with the type's node id:

```sh
# 1. fetch org type ids (one-shot)
gh api graphql -f query='query { organization(login:"ocx-sh") { issueTypes(first:20) { nodes { id name } } } }'

# 2. fetch issue node id
gh issue view <N> --json id

# 3. assign type (replace ids)
gh api graphql -f query='mutation($i:ID!,$t:ID!){ updateIssue(input:{id:$i,issueTypeId:$t}){ issue { number } } }' \
  -f i=<issue-node-id> -f t=<type-node-id>
```

Clear type: pass `issueTypeId: null` via `-F i=<id> -F t=`.

---

## Labels — Curated Taxonomy

**Do not invent labels.** Concept not covered below: propose addition to this file, get approval, then create. Three axes: subsystem routing (`area/*`), priority (`priority/*`), cross-cutting.

### Area labels — subsystem routing (mirrors the `AGENTS.md` subsystem table)

| Label | Scope |
|-------|-------|
| `area/oci` | OCI registry, index, push/pull |
| `area/package` | Package metadata, schema |
| `area/package-manager` | Install, resolve, lock |
| `area/file-structure` | Storage, CAS, symlinks |
| `area/cli` | CLI commands, API surface |
| `area/mirror` | Mirror tool, bundling |
| `area/tests` | Acceptance test infrastructure |
| `area/website` | Astro/Starlight docs site |
| `area/ci` | GitHub Actions, release pipeline |

### Priority labels — only ends of spectrum

| Label | Meaning |
|-------|---------|
| `priority/critical` | Blocks release or causes data loss |
| `priority/high` | Should land in next release |
| `priority/low` | Backlog, nice-to-have |

Untagged = normal priority. No `priority/medium` — becomes a dumping ground.

### Cross-cutting labels — on both issues AND PRs

| Label | Use |
|-------|-----|
| `performance` | PR tag for perf-impacting changes (types don't apply to PRs) |
| `security` | PR tag for security-sensitive changes |
| `breaking-change` | API or behavior change requiring version bump; surfaces in changelog |
| `regression` | Worked before, broken by recent change; elevates triage |
| `flaky-test` | CI reliability, distinct from product bugs |
| `dependencies` | Renovate and manual dep bumps (auto-applied) |

### Domain / triage labels

- `ai-config` — `.claude/` maintenance (agents, skills, rules, hooks)
- GitHub defaults (`good first issue`, `help wanted`, `duplicate`, `wontfix`) — use as GitHub documents

---

## Issues — Proposal-First Protocol

User describes future work, feature idea, or tech debt to track:

1. **Draft** — issue(s) as proposal table, ask for approval
2. **Refine** — incorporate feedback, re-present if changes significant
3. **Create** — only after explicit approval

### Proposal Format

One overview table for all proposed issues, then one body section per issue (template below), then ask "Shall I create these? Any changes?":

```
| # | Title | Type | Labels | Depends On |
|---|-------|------|--------|------------|
| 1 | short imperative title | Feature | area/cli, priority/high | — |
| 2 | another title | Bug | area/oci, regression | #1 |
```

### Issue Body Template

```markdown
## Value
Start from the user's perspective. What problem does this solve?

## Context
Why now? Link to ADRs, discussions, or other issues. Brief.

## Scope
What's included and explicitly excluded. Bullet list.

## Design
Mermaid diagrams where they clarify relationships or flows. Skip for simple issues.

## Acceptance Criteria
- [ ] Testable, observable conditions
- [ ] Written as "X can do Y" or "When X, then Y"

## Dependencies
- #issue — one-line description of why this blocks
```

**Titles**: no `feat:` / `fix:` / `chore:` prefix — type already classifies. Plain imperative outcome.

---

## Pull Requests

### PR Creation Protocol

1. **Branch ready** — all commits Conventional Commits; verification level per `workflow-git.md` § Verification Levels
2. **Draft PR body** — present title + summary to user for approval
3. **Create** — only after explicit approval; push + create in one step

### PR Body Template

```markdown
## Summary
<1-3 bullet points describing the change>

## Test plan
- [ ] `task verify` passes
- [ ] Specific acceptance test or manual verification steps

Closes #<issue>
```

### PR Conventions

- **Title**: Conventional Commit format matching primary commit (e.g. `feat: three-tier CAS`). PR titles keep `type:` prefix; issue titles don't.
- **Labels**: `area/*` for routing; add `performance`, `security`, `breaking-change`, or `regression` when relevant. Labels = only signal (types don't apply to PRs).
- **One concern per PR**
- **Link issues**: `Closes #N` in body auto-closes on merge
- **Draft PRs**: `--draft` for WIP needing early CI feedback
- **Review comments**: threaded replies via `mcp__github__add_reply_to_pull_request_comment`

---

## Shared Conventions

- **User-first framing**: Value section answers "why should anyone care?" before "how does it work?"
- **Cross-reference**: `#N` links related issues/PRs. Add "Depends on" section when order matters.
- **One concern per item**: no unrelated work combined
- **Mermaid where applicable**: architecture, data flow, state machines. Not simple lists.
- **No implementation details in titles**
