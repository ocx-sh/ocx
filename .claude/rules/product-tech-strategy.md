# Tech Strategy - Golden Paths

**SINGLE SOURCE OF TRUTH** for tech choices.

## Compliance

1. **Follow This File**: use listed tech
2. **No Deviations**: no alternatives unless told
3. **Latest Stable**: latest stable unless pinned

## Language Golden Paths

### Rust (Primary)

| Component | Choice |
|-----------|--------|
| Edition | Rust 2024 |
| Async | Tokio |
| Linker | Mold (dev) |

### TypeScript / JavaScript (Website)

| Component | Choice |
|-----------|--------|
| Runtime | Node 24 |
| Build | Astro 7 + Starlight 0.42 (`@ocx-sh/theme`) |
| Package Manager | pnpm 11 |

### Python (Acceptance Tests)

| Component | Choice |
|-----------|--------|
| Runtime | Python 3.14+ |
| Tooling | uv (Manager), Ruff (Linter) |
| Testing | pytest |

## Infrastructure

| Component | Choice |
|-----------|--------|
| Static/Frontend | Bunny (behind owner nginx: ocx.sh) |
| Edge/CDN | Bunny |
| Secrets | GitHub Secrets |

## CI/CD

| Component | Choice |
|-----------|--------|
| Platform | GitHub Actions |
| Auth | OIDC |
| Security | Trivy |