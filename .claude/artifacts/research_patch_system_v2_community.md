# Research: Practitioner accounts for a centrally managed patch/config system (community threads, blogs, post-mortems)

## Metadata

**Date:** 2026-11-30
**Domain:** packaging
**Triggered by:** Redesign discussion on org-published configuration and "patches" adjusting third-party packages across a fleet. Companion to `patch-system-v2-prior-art.md` (documentation scan); this file collects first-hand reports only.
**Expires:** 2027-05-30

Scope: findings, `negative:` and `leads:` only. No recommendation, no ranking (per brief).

Legend. Role: **operator** = author ran the system; **outsider** = commenting, vendor, or maintainer of a different system. Verification: **V** = page fetched and read this session; **S** = search-result summary only, page not read (treat as lead-grade). `[OLD]` = older than ~18 months (before 2025-05-30). "undated" = page shows no date. Vendor docs are listed only where no first-hand account exists, and are marked as such.

---

## 1. Layered / hierarchical fleet configuration

**Worked or stayed manageable**
- DNSimple, Aaron Kalin, 2017-04-25 `[OLD]`, operator, V. https://blog.dnsimple.com/2017/04/attribute-layering/ . Chef has 15 attribute levels; the team settled on defaults in cookbooks and overrides only in run-list cookbooks, phased out `normal` attributes, planned to retire role/environment overrides, and wrote that they lacked needs justifying 15 layers.
- wcarlsen, 2025-11-01 `[OLD]` (by 1 month), operator (~10 Flux clusters sharing config), V. https://wcarlsen.github.io/2025-11-01-pathing-and-overlays-in-gitops-suck . Replaced Kustomize overlays/patches with envsubst-style placeholders plus Flux `postBuild.substitution`: "just so much simpler". Reason given: the base shows where values vary.
- Helm layering guidance (base file plus thin per-env files; maps deep-merge, arrays replace). Several tutorial sites, S, outsiders. Not first-hand; lead only.

**Hurt**
- DNSimple (same post): 15 levels "hard to get right" even after years; `normal` attributes persist in node data so values come from outside the cookbook and "you cannot easily see this happening from within your cookbook" (the "where did this value come from" failure, first-hand).
- ansible-devel thread, 2017-03-01 to 2017-05-23 `[OLD]`, V. https://groups.google.com/g/ansible-devel/c/gBMKLk33FhQ . Maintainer (James Cammarata) fixed inventory-vs-`group_vars` precedence to match the docs for 2.3; operator Szabolcs Poeta (~140 EC2 hosts): "I understand that it was a bug that we used as a feature", fix "ruined our clean setup". Maintainer-side answer: a configurable `VARIABLE_PRECEDENCE` list. Shows a precedence semantic that drifted from its docs becoming load-bearing.
- wcarlsen (same post): patch interface is "large and poorly defined", base changes silently collide with overlays, which pushes toward small bases and large overlay layers; a patched field looks like ordinary config.
- Puppet docs "Debugging Hiera", undated, vendor, V. https://puppet.com/blog/debugging-hiera-redux . Documents the silent case: a lookup returns a value without error that is not the expected one (node gets NTP servers from the wrong region); remedy is `puppet lookup --node <n> --explain/--debug`. Vendor, not an operator account.
- PUP-8405, 2018 `[OLD]`, bug tracker, S. https://groups.google.com/g/puppet-bugs/c/q9g6onDSsKg/m/HrU4w0R3CwAJ . Deep merge with knockout prefix breaks beyond 3 merged hierarchy levels; `--explain` shows each merge's inputs but not knockouts.
- Puppet-users "Roles and profiles dissent", 2019 `[OLD]`, S. https://groups.google.com/g/puppet-users/c/bqGmrbFmBc0/m/joXmn9WeEQAJ . Operators: pattern re-declares every module parameter; fine for a few hundred nodes, doubtful at hyper-scale.
- Helm: DEV Community post "Helm values staging vs prod: 3 mistakes that broke uptime", undated, S, https://dev.to/oleksandr_kuryzhev_42873f/helm-values-staging-vs-prod-3-mistakes-that-broke-uptime-2295 . Redefining a parent object in an override file drops nested inheritance; suggests diffing rendered output across environments.
- Chef wrapper cookbooks: https://discourse.chef.io/t/wrapper-cookbooks-and-attribute-logic/6663 (S, undated, operators) - attribute logic in a consumed cookbook ran before the wrapper's defaults applied.

---

## 2. Selecting rules by machine-reported facts

**Guarded / worked**
- Salt FAQ "Is Targeting using Grain Data Secure?", undated, project docs (not first-hand), V. https://docs.saltproject.io/en/latest/faq.html . Grains can be changed by anyone with access to the minion's local config; "The only grain which can be safely used is `grains['id']`"; target sensitive operations by minion ID, since an ID change forces the master admin to re-accept the key; put sensitive data in Pillar, not grains.
- Puppet trusted facts, docs (vendor), S. https://help.puppet.com/core/current/Content/PuppetCore/csr_extension_requests.htm . Plain facts are self-reported; trusted facts come from the certificate, set at signing and immutable afterwards; classification may use them (example: a private-key class included only for a certificate extension value). Guard is the signing step (policy autosign or manual CSR inspection).
- Intune filters vs groups, Microsoft contributor, 2023-11-06 `[OLD]`, vendor-side outsider, V. https://techcommunity.microsoft.com/blog/devicemanagementmicrosoft/accurate-usage-of-device-filters-in-intune-policy-assignments/3972535 . Filters evaluate at enrollment and check-in against device-reported properties; recommends a `-eq $null` guard so devices with unpopulated properties still match an exclusion.

**Hurt**
- Same Intune post: group-membership latency means an "excluded" device can receive tattooed settings before evaluation, and they "cannot be recovered by a full synchronization later". Property values can be null at enrollment and populate seconds later. A device's own state decides which policy it gets, with a timing window.
- Jamf community, user-initiated enrollment scoping extra policies/profiles not scoped to the device, undated, S, operator. https://community.jamf.com/t5/jamf-pro/user-initiated-enrollment-adding-extra-policies-and-configuration/m-p/309508 (did not occur with prestage enrollment; no root cause confirmed).
- Salt master-side integrity, adjacent not same issue: CVE-2022-22934 (2022-03 `[OLD]`, pillar not signed to the minion) and CVE-2016-9639 (`[OLD]`, same minion ID with a different key sharing cached pillar), S, advisory records. https://nvd.nist.gov/vuln/detail/CVE-2022-22934 , https://bugzilla.redhat.com/show_bug.cgi?id=1399220 .

---

## 3. Rule-matching systems that misfired silently

**Worked / what was done afterwards**
- Jetstack, Charlie Egan, 2019-09-05 `[OLD]`, operator, V. https://jetstack-website.pages.dev/blog/gke-webhook-outage . OPA validating webhook went unresponsive during a GKE control-plane upgrade; `ca-registration` PostStartHook timed out, master crash-looped, auto-repair recreated nodes. Fix: delete the webhook config. Afterwards: scoped to needed namespaces and to `Ingress`/`Service` only, added a liveness probe, alerting on API response time. Post does not state `failurePolicy`.
- Marcus Noble talk "The Wonders and Woes of Webhooks", 2023-02-16 `[OLD]`, operator (platform engineer), V. https://speaking.marcusnoble.co.uk/Hw2IXG/slides . Three incidents: Kyverno `Fail` with both replicas in one failed AZ blocked pod creation; nodes replaced 25% at a time with third-party chart webhooks and no pod schedulable; scale-to-zero cronjob plus a `Fail` webhook left no way back. Remedies: 2+ replicas with anti-affinity, exclude kube-system, do not trust cloud health checks during node cycling.
- Gatekeeper "failing closed", undated, project docs, V. https://open-policy-agent.github.io/gatekeeper/website/docs/failing-closed . Default `Ignore` with audit as the after-the-fact catch; fail-closed risks an admission deadlock; deleting the webhook config remains possible because webhook configs are not themselves admitted.
- Renovate, chris48s, 2025-01-19 `[OLD]`, operator (migrating projects from Dependabot), V. https://chris48s.github.io/blogmarks/posts/2025/moto-lambda-logs . All matching `packageRules` apply with no early exit; the later rule wins on the same option (a weekly rule placed last silently beat a monthly grouping rule). Convention: general rules first, specific last.

**Hurt (silent)**
- Infraforge incident write-up, "Jun 16" (year not shown), responder-for-hire (partly marketing), V. https://dev.to/infraforge/when-a-validating-webhook-blocks-the-configmap-that-would-fix-it-4oe9 . Crash-looping `Fail` webhook blocked the ConfigMap patch that was the fix; "The safety mechanism had become the outage." They chose to flip it to `Ignore` for the audit trail, added a `matchConditions` break-glass keyed to an on-call group, and planned a ValidatingAdmissionPolicy (no pod dependency).
- Dependabot `ignore` reports, S, mixed operators: dependabot-core discussion https://github.com/dependabot/dependabot-core/discussions/9281 (ignore appeared to have no effect; GitHub docs say alerts are configured outside `dependabot.yml`); https://gitlab.com/dependabot-gitlab/dependabot/-/issues/119 (ignore silently dropped after an upgrade). Both undated here.
- Renovate non-semver tags, S. https://docs.renovatebot.com/modules/versioning/docker ("wild west" tags; set per-package `versioning` in a rule). No first-hand report of `matchCurrentVersion` on an unparseable version found.
- Firewall shadowing: Palo Alto forum thread https://live.paloaltonetworks.com/t5/General-Topics/Shadow-Rule-Warning/m-p/273444 (S, undated). A shadowed rule never appears in logs because it is never matched (academic source, S). Zero-hit counters are the suggested signal (single blog, S).

**What users asked for afterwards:** alerting on API latency and webhook health (Jetstack, Noble), a break-glass path (Infraforge), probes and replicas, scoping selectors. An explicit request for dry-run/explain on a misfiring rule: found for Hiera (`--explain`) and Intune/Chrome (visibility of source), not for a rule engine post-mortem.

---

## 4. Central policy versus local override

**Tolerable**
- Chrome policy precedence, vendor help page, S, no first-hand. https://support.google.com/chrome/a/answer/9037717 . Order platform > machine cloud > OS-user > cloud-user, switchable; `chrome://policy` shows a Source column; list values are not merged.
- FileWave KB (vendor), S. https://kb.filewave.com/books/top-tips/page/profile-payload-planning . Give each managed setting one source when MDM profiles overlap.
- Zscaler vendor blogs, S, vendor. https://www.zscaler.com/blogs/product-insights/ssl-inspection-developer-environments-unlock-advanced-threat-protection . MDM pushes the inspection CA; many orgs skip inspection of developer traffic because tools break.

**Bypass drivers**
- npm/rfcs #748, 2023-11-10 `[OLD]`, operator (NTLM proxy re-signing HTTPS, internal registry, many projects), V. https://github.com/npm/rfcs/discussions/748 . npm honors `NODE_EXTRA_CA_CERTS` only as an env var (no `.npmrc` equivalent); poster's option list includes continuing to ignore SSL verification; maintainer: "no opposition" but expects a workaround "in the short to medium term"; unanswered.
- Daniel Stenberg, 2025-02-11 `[OLD]`, outsider (curl maintainer), V. https://daniel.haxx.se/blog/?p=26489 . GitHub search: ~140,000 repos with `CURLOPT_SSL_VERIFYPEER, FALSE` plus ~153,000 with `0`; "mostly sloppy" (informal, includes false hits).
- Olga Larionova, DEV, "Jul 10" (year not shown), outsider (analytical, no incident), V. https://dev.to/olgabyte/ssl-inspection-causes-certificate-errors-in-developer-tools-scalable-solutions-needed-to-avoid-hgf . Workarounds developers use: disable inspection, per-tool CA import, domain allowlisting ("whack-a-mole").
- Apple MDM payload conflicts, Jamf Nation threads, S, operators. https://community.jamf.com/general-discussions-2/configuration-profile-order-of-precedence-35585 . Behavior for conflicting payloads on macOS reported as undefined or "random"; "most restrictive wins" only documented for iPhone/iPad restrictions. SOTI forum describes last-deployed-wins for some payloads.
- GPO: Microsoft archived blogs on `gpresult /h` winning-GPO report, S, vendor. https://learn.microsoft.com/en-us/archive/blogs/muaddib/how-to-determine-gpo-precedence-when-using-gpmcgpresult . Documentation of the explain tool, not a first-hand frustration account.

---

## 5. Corporate CA and proxy settings in developer toolchains

**Worked**
- Adoptium containers PR #538, 2024-04-22..05-09 `[OLD]`, operators (image maintainers), V. https://github.com/adoptium/containers/pull/538 . Entrypoint adds truststore flags to `JAVA_TOOL_OPTIONS`; reviewer noted a higher layer redefining the variable drops the truststore path unless it appends; author: the entrypoint re-appends if it still runs.
- Node.js enterprise docs, undated, project docs, V. https://nodejs.org/en/learn/http/enterprise-network-configuration . `NODE_EXTRA_CA_CERTS` adds to bundled+system CAs; a per-request `ca` option replaces defaults; `--use-system-ca` from v22.19/v24.6; proxy via `NODE_USE_ENV_PROXY`; global agents do not affect `fetch()`.

**Hurt**
- Python/pip, discuss.python.org, 2026-10-21..26, maintainers plus users, V. https://discuss.python.org/t/avoiding-compromised-certificates-in-pip/109602 . pip loads vendored certifi in addition to the system store, so a distrusted CA stays trusted; `PIP_CERT` alone failed for one tester on pip 26.2.1 ("could not find a version"), needed `PIP_USE_DEPRECATED=legacy-certs`; the config-file `cert` setting does not disable the bundle; `REQUESTS_CA_BUNDLE` effect not established in-thread; Gentoo debundled certifi.
- StepSecurity, Venkata Gopi Yamparala, 2026-10-22, outsider (vendor), V. https://www.stepsecurity.io/blog/emudhra-emsign-ca-compromise-python-pip-ci-cd-update . Same incident from the fleet side: separate CA copies in certifi, pip's vendored certifi, uv, conda, Pixi, `ensurepip` seeds, base images, cached venvs and runner images; remediation is per component; `PIP_CERT`, `REQUESTS_CA_BUNDLE`, `SSL_CERT_FILE`, `SSL_CERT_DIR` to audit; "Verify rejection with the actual client, not just a browser or curl."
- Paketo libjvm #355, 2024-01-10 `[OLD]`, operator, V. https://github.com/paketo-buildpacks/libjvm/issues/355 . Java 21 image failed on a read-only root FS because the buildpack imports CA certs into the JVM `cacerts` at launch; fixed by a writable tmp dir, then a fixed builder (builder shipped an older buildpack for weeks).
- Adoptium support #303, 2021-05-06..2024 `[OLD]`, operators, V. https://github.com/adoptium/adoptium-support/issues/303 . `JDK_JAVA_OPTIONS` parsed twice on AIX (and Alpine, 2022-03), so single-use flags such as `--patch-module` fail; workaround `JAVA_TOOL_OPTIONS`; still open as a JDK bug.
- `JAVA_TOOL_OPTIONS` vs `JDK_JAVA_OPTIONS` precedence: Baeldung article and a Stack Overflow answer (AdoptOpenJDK 11), S, outsiders. https://www.baeldung.com/java-jdk_java_options-vs-java_tool_options . Reported: launcher prefers `JDK_JAVA_OPTIONS`; `javac` reads only `JAVA_TOOL_OPTIONS`; both print "Picked up". Not verified by me.
- Tools that ignore the variable, S, via search summary: Cypress post-install ignores `NODE_EXTRA_CA_CERTS`; Electron-as-Node did not honor it (https://www.github.com/electron/electron/issues/41590); a dev-containers report of no effect (https://github.com/microsoft/vscode-dev-containers/issues/1745). Not read.
- npm `ca`/`cafile` in `.npmrc` takes precedence over the env var (S, https://github.com/npm/cli/issues/7592).

---

## 6. Version metadata in OCI registries

- moby/buildkit #4888, requester Tianon 2024-04-26 (outsider to the project), maintainer response through 2026-09-14, V. https://www.github.com/moby/buildkit/issues/4888 . `docker/dockerfile` images carried no `org.opencontainers.image.version`; maintainers pointed to `--version` and provenance attestation; fixed by building through `docker/metadata-action` with `set-meta-annotations: true`; closed 2026-09-14 (images built after 2025-11 should carry it, verification requested).
- Fedora change proposal "ContainerImagesLabels", 2026-01-05..01-29, project maintainers, V. https://discussion.fedoraproject.org/t/f44-change-proposal-containerimageslabels-selfcontained/179010 . F39 had legacy `version`; F40+ added OCI labels without the Changes process; F44 drops legacy `version`; `org.opencontainers.image.version` is `"rawhide"` on rawhide while F42/F43 give numbers (value kind differs by release). Thread names no known consumer; maintainer "had not researched this".
- CentOS Stream bootc #1180, undated (reporter and date not shown), V (partial). https://gitlab.com/redhat/centos-stream/containers/bootc/-/issues/1180 . Label missing on c10s image, suspected loss in `rpm-ostree compose build-chunked-oci`; consumers and resolution not shown.
- Renovate changelog docs, S. https://docs.renovatebot.com/key-concepts/changelogs . Automation keys on `org.opencontainers.image.source` (not `version`); docs list missing labels as the common failure; Chainguard notes its label points at a private repo so lookups fail (https://edu.chainguard.dev/chainguard/chainguard-images/working-with-images/renovate/), nginx added the label for this reason (https://github.com/nginx/docker-nginx/pull/1013). Metabase thread: label added, changelogs still not per-patch (S).
- Solr SOLR-16338 (S): a local image had an empty version label; closed fixed. https://issues-test.apache.org/jira/browse/SOLR-16338 . Undated here.

---

## 7. Reproducible builds versus urgent central change

- Bazel project postmortem, 2026-01-16, project operators, V. https://blog.bazel.build/2026/01/16/ssl-cert-expiry.html . `*.bazel.build` certificate expired 2025-12-26 for ~13h after silent auto-renewal failure; most CI failed at `releases.bazel.build` (Bazelisk), then BCR and mirror. Recommended: current lockfile, primed download cache, internal mirrors for releases/BCR/archives. Cause chain: a removed DNS name blocked renewal with no alert.
- EngFlow, John Cater, 2026-01-05, vendor engineer (user-side workarounds), V. https://blog.engflow.com/2026/01/05/december-2025-bazel-central-registry-outage/ . Workarounds applied per user: `BAZELISK_BASE_URL`, `--registry`, `.bazel_downloader.cfg` rewrite with `--downloader_config`; proposed failover to alternate URLs on TLS errors (bazel issue #28158). Notes a similar incident in 2022.
- NixOS Discourse, "Flakes Blocker for Org Users", pwaller, 2024-12-30..2025-01-01 `[OLD]`, org user (operator status not stated), V. https://discourse.nixos.org/t/flakes-blocker-for-org-users-github-ratelimit-and-need-for-flake-mirroring/58058 . Lockfiles encode `github:` URLs; registry pin or `--override-input` yields different lockfiles; wanted a global host redirect like git `insteadOf` so a mirror is invisible.
- NixOS Discourse, `security.pki.certificateFiles`, 2023-02-01 and 2024-05-08 `[OLD]`, operators, V. https://discourse.nixos.org/t/help-adding-a-ca-certificate-with-security-pki-certificatefiles/25131 . Keep the CA file beside the config for reproducibility; quoted paths silently broke it (strings instead of path literals); option expects CA, not server certs. Rotation is "swap the file and rebuild" (my reading of the option, not an account).
- Jay Conrod, "How GitHub's upgrade broke Bazel builds", 2023 `[OLD]`, S. https://jayconrod.com/posts/127/how-github-s-upgrade-broke-bazel-builds . Upstream archive change broke pinned hashes widely; not read.

---

negative:
- Salt Pillar targeting at scale: no first-hand account found. Salt grain spoofing as an actual incident: none found (FAQ and CVEs only).
- Puppet trusted facts: only vendor documentation; no operator report of a node influencing its classification.
- Jamf/Intune: no documented case of a device deliberately steering its own policy by editing an extension-attribute source (plist/file); only latency and null-property cases.
- Kubernetes failurePolicy: no primary post-mortem found for Jetstack beyond the 2019 post (it omits the `failurePolicy` value). Several "post-mortem" blogs surfaced were dated or numerically implausible and were not used.
- WAF/firewall rule shadowing: no verified public post-mortem; only vendor forum threads, training pages and an academic paper.
- Renovate: no first-hand report of `matchCurrentVersion`/`allowedVersions` misbehaving on an unparseable version; Dependabot: no maintainer response or dry-run request found.
- GPO and Chrome policy conflicts: documentation only; no first-hand debugging narratives retrieved.
- Cargo and git CA/proxy configuration at fleet scale: no account found.
- A rotation of a corporate (inspection) CA reaching developer machines that pin or cache: none found. The nearest is the Oct 2026 public-CA distrust incident (pip thread, StepSecurity), which is a removal, not a rotation.
- Measurement of how often `org.opencontainers.image.version` (or `org.label-schema.version`) is present or accurate: none found. No account of a project keying automation on `version`; the one automation account found keys on `source`.
- mise: no account of an urgent fleet-wide change. Nix/Bazel fleet-wide urgent CA or endpoint moves: only user-side workarounds, not an operator rollout narrative.
- Not retrievable: https://itnext.io/before-you-use-kustomize-eaa9529cdd19 (403), https://blog.jetstack.io (expired certificate; used a mirror), AWS re:Post EKS webhook article (403), Outshift/Cisco webhook article (page body not returned).
- Many "S" items come from search summaries and were not read; do not cite them as confirmed.

leads:
- https://docs.renovatebot.com/key-concepts/changelogs and Chainguard Renovate page - the only found case of automation keyed on an OCI label; read them to see how absence is handled.
- https://github.com/renovatebot/renovate/discussions/34456 - possible non-semver/tag-selection misfire discussion (named in a forum post, not read).
- https://github.com/dependabot/dependabot-core/discussions/9281 and the linked NuGet issue - ignore rules not applied; read for maintainer replies.
- https://github.com/electron/electron/issues/41590 and https://github.com/npm/cli/issues/7592 - concrete "tool ignores NODE_EXTRA_CA_CERTS" reports.
- https://community.netskope.com/next-gen-swg-2/configuring-developer-tools-with-netskope-ssl-inspection-8493 - vendor community list of per-tool CA settings; useful for a per-tool coverage matrix.
- https://github.com/bazelbuild/bazel/issues/28158 (cited by EngFlow) - URL failover on TLS error; relevant to centrally changed endpoints.
- https://jayconrod.com/posts/127/how-github-s-upgrade-broke-bazel-builds - pinned-hash breakage from an upstream change.
- https://www.chef.io/blog/chef-11-in-depth-attributes-changes and Chef Discourse 4789 - first-hand wrapper-cookbook precedence history.
- https://learn.microsoft.com/en-us/intune/fundamentals/filters/performance-recommendations - Microsoft guidance on group-latency versus filters; also the Intune Tech Community thread on dynamic device groups (https://techcommunity.microsoft.com/t5/microsoft-intune/azure-dynamic-device-group-issues/m-p/4117884).
- https://oneuptime.com/blog/post/2026-07-25-gatekeeper-fail-open-fail-closed/view - fail-open without detection described as a silent bypass; secondary blog, check its sources.
- GitHub code search for `org.opencontainers.image.version` in Docker Official Images and the `alexbozhenko/docker-image-labels-checker` tool (https://pkg.go.dev/github.com/alexbozhenko/docker-image-labels-checker) - a way to produce the missing measurement.
