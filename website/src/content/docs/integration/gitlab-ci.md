---
title: "Use OCX in GitLab CI"
description: "Export a pinned OCX toolchain, its PATH entries and variables, to a GitLab CI job, with the classic script runner or the step runner."
---
<!-- doc_type: how-to -->
<!-- doc_tier: integration -->

This page shows how to make an OCX toolchain available in a GitLab CI/CD job. It covers traditional `script:` jobs, which most pipelines use, and the experimental step runner's export file.

GitLab has two ways to give a job its tools. A `script:` job runs every line in one shell, so a single `eval` reaches the lines after it. The step runner starts a fresh process per step and reads an export file between them.

Pick the route by the runner your job uses. The two do not mix: `ocx env --ci=gitlab` writes JSON lines that a `script:` job cannot read.

## Traditional script jobs {#ci-gitlab-script}

GitLab runs `before_script` and `script` of one job in a single shell session. Environment exported on one line is visible on the next. That makes [`ocx env --shell`][cmd-env-root] the right tool, and it needs no CI-specific flag.

```yaml title=".gitlab-ci.yml"
build:
  image: ubuntu:24.04
  script:
    - curl -fsSL https://setup.ocx.sh/sh | sh
    - export PATH="$HOME/.ocx/symlinks/ocx.sh/ocx/cli/current/content/bin:$PATH"
    - ocx pull
    - eval "$(ocx env --shell=sh)"
    - node --version
    - shellcheck --version
```

[`ocx pull`][cmd-pull] reads `ocx.toml` and `ocx.lock` from the repository, so the job needs the project files and nothing else. It downloads the default group; use `ocx pull -g all` or `-g <group>` for group tools. The `eval` line puts the composed environment on the rest of the job. For a single command, [`ocx exec`][cmd-exec] runs it inside the composed environment without touching the shell:

```yaml title=".gitlab-ci.yml"
build:
  script:
    - ocx exec -- node --version
```

The environment stops at the end of the job. A later job repeats the install and the `eval`, and the cache below keeps that cheap.

### Cache downloads {#ci-gitlab-cache}

A job that downloads every package on each run is slow and depends on the registry. GitLab caches only paths inside the project directory. Put the [cache directory][guide-cache] there, and keep `OCX_HOME` outside it. Key the cache on `ocx.lock`, so it changes when the toolchain does.

```yaml title=".gitlab-ci.yml"
variables:
  OCX_HOME: /tmp/ocx-$CI_JOB_ID
  OCX_CACHE_DIR: $CI_PROJECT_DIR/.ocx-cache

cache:
  key:
    files:
      - ocx.lock
  paths:
    - .ocx-cache

build:
  image: ubuntu:24.04
  script:
    - curl -fsSL https://setup.ocx.sh/sh | sh
    - export PATH="$OCX_HOME/symlinks/ocx.sh/ocx/cli/current/content/bin:$PATH"
    - ocx pull
    - eval "$(ocx env --shell=sh)"
    - node --version
```

[`OCX_HOME`][env-ocx-home] is the data root, so the installer and every later `ocx` command use the same directory. [`OCX_CACHE_DIR`][env-cache-dir] keeps the downloaded manifests and layer archives.

Do not put the home inside the project directory. OCX makes package directories read-only. On a runner that keeps its checkout, `git clean` then fails and the next job stops.

A runner that keeps `/tmp` collects one home per job. [Remove the home][ts-remove-a-home] in `after_script`. A container job loses it with the container.

## Step runner jobs {#ci-gitlab}

`--ci=gitlab` targets the [GitLab step runner][gitlab-step-runner-docs] (`run:` keyword). It is an experimental feature, available on self-managed instances that run the step runner. It is **not** compatible with traditional `script:` jobs.

The step runner persists variables across steps within a job using an export file at `${{ export_file }}`. Each entry in that file is a JSON object on its own line:

```json title="export file"
{"name":"KEY","value":"VALUE"}
```

`ocx env --ci=gitlab` produces this exact format. It writes to `--export-file=PATH`, or to stdout when `--export-file` is omitted.

[GitLab CI/CD][gitlab-ci-docs] has no separate `PATH` channel. `ocx env --ci=gitlab` flattens all path-type entries. Package values are prepended to the current process value of `PATH`, and of any other path-type variable such as `LD_LIBRARY_PATH`. They are joined with the platform separator (`:` on Unix, `;` on Windows) and emitted as one JSON-lines entry.

A [`list`][reference-env-list]-type variable flattens the same way but folds the opposite direction. Package values are *appended* to the current process value, joined by the key's own separator, and emitted as their own entry. The step runner injects the resulting values into the environment of later steps.

:::caution[Step runner only]
`--ci=gitlab` produces JSON lines that only the [GitLab step runner][gitlab-step-runner-docs] consumes. A traditional `script:` job cannot read the format. `${{ export_file }}` persists environment to **later steps of the same job**. It does not cross jobs.

For passing variables between jobs in a traditional pipeline, GitLab offers [`artifacts: reports: dotenv`][gitlab-ci-dotenv]. That needs bare `KEY=VALUE` lines, which OCX does not emit. Repeat the `eval` in each job instead.
:::

### Project example {#ci-gitlab-toolchain}

The example needs `ocx.toml` and `ocx.lock` committed to the repository, with `nodejs/node` and `shellcheck` declared as tools. The [Pin a toolchain][guide-first-project] walkthrough creates both files.

Install OCX and set up the toolchain in two steps of the same job. A third step of the same job then uses the binaries:

```yaml title=".gitlab-ci.yml"
build:
  run:
    - name: Install OCX
      script: |
        curl -fsSL https://setup.ocx.sh/sh | sh
        export PATH="$HOME/.ocx/symlinks/ocx.sh/ocx/cli/current/content/bin:$PATH"
    - name: Set up toolchain
      script: ocx env --ci=gitlab --export-file="${{ export_file }}"
    - name: Build
      script: |
        node --version
        shellcheck --version
```

`${{ export_file }}` is a runner-provided path, not a variable you define. The runner reads the JSON lines written there and injects each entry into later steps of the same job. The Build step sees the full environment because it follows the setup step.

The JSON line freezes the `PATH` of that moment, ambient entries included. A later step on a different image sees the paths of the first one.

### Redirect to stdout {#ci-gitlab-stdout}

When `--export-file` is omitted, output goes to stdout. Redirect it to the file the step runner expects:

```yaml title=".gitlab-ci.yml"
- name: Set up toolchain
  script: ocx env --ci=gitlab >> "${{ export_file }}"
```

The `>>` append is only needed without `--export-file`. With the option, OCX opens the file in append mode itself.

### `ocx package` example {#ci-gitlab-oci}

For individual packages with the `ocx package` commands, rather than a project toolchain:

```yaml title=".gitlab-ci.yml"
test:
  run:
    - name: Install OCX
      script: |
        curl -fsSL https://setup.ocx.sh/sh | sh
        export PATH="$HOME/.ocx/symlinks/ocx.sh/ocx/cli/current/content/bin:$PATH"
    - name: Resolve package environment
      script: ocx package env --ci=gitlab --export-file="${{ export_file }}" ocx.sh/nodejs/node:24 ocx.sh/shellcheck/shellcheck:0.11
    - name: Test
      script: |
        node --version
        shellcheck --version
```

:::tip[Auto-detection]
Bare `--ci` without `=gitlab` also works inside [GitLab CI/CD][gitlab-ci-docs], because the runner sets `GITLAB_CI=true`. `--ci` cannot combine with `--shell`: clap rejects the pair with exit 64.
:::

## Go further {#ci-next}

- [Run OCX unattended in a pipeline][p-unattended-ci] lists the variables to set and the runner variables OCX reads, including the GitLab ones.
- [Host packages on GitLab][p-gitlab-registry] covers pushing OCX packages to GitLab's own container registry.
- [Authenticate to GHCR and ECR][p-registry-auth-recipes] cover private registries.
- [Use OCX in GitHub Actions][p-github-actions] covers the other provider and the shared pull flow.

<!-- external -->
[gitlab-ci-docs]: https://docs.gitlab.com/ee/ci/
[gitlab-step-runner-docs]: https://docs.gitlab.com/ci/functions/create/
[gitlab-ci-dotenv]: https://docs.gitlab.com/ee/ci/yaml/artifacts_reports.html#artifactsreportsdotenv

<!-- commands -->
[cmd-env-root]: ../reference/command-line/commands.md#env-root
[cmd-exec]: ../reference/command-line/commands.md#exec
[cmd-pull]: ../reference/command-line/commands.md#pull

<!-- environment -->
[env-cache-dir]: ../reference/environment.md#ocx-cache-dir
[env-ocx-home]: ../reference/environment.md#ocx-home

<!-- reference -->
[reference-env-list]: ../reference/metadata/env.md#env-list

<!-- pages -->
[guide-cache]: ../guides/cache-on-ci-runners.mdx
[ts-remove-a-home]: ../troubleshooting/read-only-packages.mdx#remove-a-home
[p-unattended-ci]: ./unattended-ci.mdx
[p-registry-auth-recipes]: ./registry-auth-recipes.mdx
[p-github-actions]: ./github-actions.mdx
[p-gitlab-registry]: ../publishing/gitlab-registry.mdx
[guide-first-project]: ../getting-started/first-project.mdx
