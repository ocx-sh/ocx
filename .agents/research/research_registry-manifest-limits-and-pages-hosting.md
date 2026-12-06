# Research: Registry limits for a manifest-as-catalog index, and Pages as a static index host

## Metadata

**Date:** 2026-12-05
**Domain:** packaging
**Triggered by:** discussion `.agents/discussions/index-as-oci-artifact.md` — whether a layout that publishes the index catalog as one OCI manifest (one layer descriptor per package root) is viable across registries, and what a static-host alternative costs an organisation on GitLab
**Expires:** 2027-06-05

Lane: disputed-fact spawn (hex-discuss). Findings only, no recommendation. Cell provenance:
"doc" = documented, "src" = from source, "rep" = from an issue or report, "nf" = not found.

## Direct Answer

- **Registries.** The 4 MiB manifest ceiling is real and enforced at three of the four
  registries that could be verified. One layer descriptor with a package-name annotation is
  about 215 bytes, so 4 MiB holds about 19,500 packages. GitLab.com's production limit is
  256 KB, which holds about 1,200. No registry documents a per-manifest layer cap. One real
  crash at 2,000+ layers was found (Quay). No real-world manifest with thousands of layers that
  ran fine was found.
- **Pages.** GitLab Pages and GitHub Pages both fit a small static JSON host. Neither documents
  a request-rate guarantee or API use. GitLab Pages supports token auth for non-browser
  clients; GitHub Pages does not. Neither source states whether a deploy swaps atomically.

### Descriptor size

Hand-computed by the researcher, with no shell available; recount before relying on it. A
compact-JSON descriptor (`mediaType` of 40 characters, a `sha256` digest, `size`, one title
annotation with a 12-character name) comes to about 215 bytes plus a comma.

- 4 MiB / 216 B ≈ 19,400 packages.
- Pretty-printed, about 330 B gives ≈ 12,700.
- At 256 KB (GitLab.com) ≈ 1,200 packages.

## Key Findings

### Registries

| Registry | Manifest cap | Layer cap | artifactType / referrers | Other |
|---|---|---|---|---|
| distribution | 4 MiB (src) | nf | nf | Referrers status nf |
| zot | 4 MiB, returns 413 (src) | nf | Referrers handler returns 200 with an empty list (src) | |
| Harbor | 4 MiB, added 2026-07 (rep) | nf | Referrers nf; docs only show artifact examples | Limit merged on main only; release version nf |
| Azure Container Registry | 4 MiB, all SKUs (doc) | no hard cap found; docs advise 5–10 layers | ListReferrers is metered: 500 requests/min Basic and Standard, 2,000 Premium (doc) | Untagged retention is Premium only. HEAD counts as DataplaneRead (10,000 requests/min per registry) |
| GitLab.com / self-managed | **256 KB** through `validation.manifests.payloadsizelimit` (production value; runbook dated 2026-03-12) | nf | `subject` accepted. "Does not fully implement" Referrers (doc). A conformance log from 2024-02 shows 404 (rep) | Metadata database generally available in 17.3. Online garbage collection deletes untagged or unreferenced items after 24 h by default (doc) |
| Quay | nf | Worker crashed on a 2,000+ layer push (PROJQUAY-7603, marked Done, no threshold) | Referrers announced on quay.io (blog title only) | Fix details not retrievable |
| AWS ECR / ECR Public | nf | nf | OCI 1.1 supported since 2024-06 (doc). Open 405 bug when `subject.platform` is set (2026-03, rep) | 100,000 images per repository; 1,000 tags per image (doc); `BatchGetImage` 2,000/s (doc) |
| GHCR | nf | nf (a 127-layer cap is unverified) | nf | 10 GB per layer, 10 min upload timeout; public images pullable anonymously; no untagged-retention docs (doc) |
| Docker Hub | nf | nf | Artifacts through the `config` property; Referrers not covered (doc) | HEAD does not count against pull limits, GET does. 100 anonymous pulls per 6 h per IPv4 or IPv6 /64, 200 authenticated (doc) |
| Google Artifact Registry | nf | nf | Referrers unconfirmed | 60,000 requests/min per project, 18,000 writes/min (doc) |
| JFrog Artifactory | nf | nf | Referrers from 7.90.1 (doc) | |

- Not found for any registry: nested-index acceptance, anonymous-flow request counts, blob
  redirect behaviour, and default garbage-collection settings for distribution, Harbor, zot
  and Quay.
- At Docker Hub only GET counts against the pull limit. A HEAD digest check costs nothing; a
  manifest GET does.
- The distribution specification says clients can expect manifests under 4 MiB to be handled.

### Pages as a static JSON host

- **GitLab.com limits:** 1 GB site, 200,000 file entries, 150 custom domains. Rate limits exist
  on a separate page that was not read
  ([gitlab_com](https://docs.gitlab.com/user/gitlab_com/),
  [instance_limits](https://docs.gitlab.com/administration/instance_limits/)).
- **Self-managed limits:** default site size 100 MiB, adjustable per group or project on
  Premium and Ultimate; the same 200,000 file limit; configurable per-IP and per-domain rate
  limits. Deployments are zip archives, optionally in object storage, served from an in-memory
  zip cache with a 60 s default expiry
  ([pages admin](https://docs.gitlab.com/administration/pages/)).
- **GitLab deploy semantics:** no source on atomic swap and none on `Cache-Control` headers.
  One issue discusses `ETag` and `Vary` for pre-compressed variants behind a feature flag that
  is off by default. Parallel deployments exist (1,000 per namespace).
- **GitLab auth:** private Pages accepts `Authorization: Bearer <token>` with `read_api` scope
  (personal, project, group or OAuth token), introduced in 17.10. Bad tokens get a 404. Access
  changes take about a minute because of caching
  ([access control](https://docs.gitlab.com/user/project/pages/pages_access_control/)).
- **GitHub Pages limits:** 1 GB published site, soft 100 GB/month bandwidth, soft 10
  builds/hour, 10-minute deploy timeout, 429 on rate limiting. Nothing on API use
  ([limits](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits)).
- **GitHub deploy and headers:** atomicity not stated. `Cache-Control: max-age=600` is fixed
  and custom headers are not possible. This rests on a quoted support answer and community
  threads, not official docs
  ([discussion 54257](https://github.com/orgs/community/discussions/54257)).
- **GitHub private sites:** Enterprise Cloud only, browser access only in the docs. Nothing was
  found on token auth for non-browser clients.
- **Reliability reports** (dates from third-party trackers): 2026-11-11, about 33 min, Pages,
  Actions and Copilot; 2026-11-04, about 1 h, Pages and Actions; smaller Pages deploy-lag
  incidents in July and August 2026 with sites staying reachable. Official source:
  [GitHub availability report, April 2026](https://github.blog/news-insights/company-news/github-availability-report-april-2026).
- **GitLab Pages performance:** no official latency figures found. One 2022 incident (GCS
  slowness) affected Pages apdex on GitLab.com
  ([incident 7570](https://gitlab.com/gitlab-com/gl-infra/production/-/issues/7570)); older
  than 18 months, re-verify.
- **Alternative on self-managed GitLab, the generic package registry:** token headers
  `PRIVATE-TOKEN`, `JOB-TOKEN` or `DEPLOY-TOKEN`, or Basic auth. Download URL
  `/api/v4/projects/:id/packages/generic/<pkg>/<version>/<file>`; needs a redirect-following
  client. Default 5 GB per file. Anonymous download is not stated
  ([generic packages](https://docs.gitlab.com/user/packages/generic_packages/)).
- **Alternative, the container registry on the same instance:** it carries the 256 KB limit
  seen on GitLab.com. Whether self-managed uses the same value was not verified.

## Sources

- https://github.com/distribution/distribution/blob/main/registry/handlers/manifests.go — 4 MiB constant
- https://raw.githubusercontent.com/project-zot/zot/main/pkg/api/constants/consts.go — zot 4 MiB
- https://github.com/goharbor/harbor/issues/23500 — Harbor 4 MiB limit, merged 2026-07-08
- https://learn.microsoft.com/en-us/azure/container-registry/container-registry-skus — ACR limits (updated 2026-10)
- https://runbooks.gitlab.com/registry/manifest-invalid-request-body-too-large/ — GitLab 256 KB limit
- https://docs.gitlab.com/user/packages/container_registry/ — partial Referrers support
- https://gitlab.com/gitlab-org/container-registry/-/issues/1205 — Referrers conformance (2024-02)
- https://docs.gitlab.com/administration/packages/container_registry_metadata_database/ — garbage-collection defaults
- https://docs.aws.amazon.com/AmazonECR/latest/userguide/service-quotas.html — ECR quotas
- https://github.com/aws/containers-roadmap/issues/2783 — ECR 405 on referrer
- https://aws.amazon.com/about-aws/whats-new/2024/06/amazon-ecr-oci-image-distribution-version-1-1 — ECR OCI 1.1
- https://docs.docker.com/docker-hub/usage/pulls/ and https://docs.docker.com/docker-hub/usage/ — Hub limits and HEAD
- https://docs.docker.com/docker-hub/repos/manage/hub-images/oci-artifacts/ — Hub artifacts
- https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry — GHCR limits
- https://docs.cloud.google.com/artifact-registry/quotas — Google Artifact Registry quotas
- https://jfrog.com/help/r/jfrog-artifactory-documentation/use-referrers-rest-api-to-discover-oci-references — Artifactory Referrers
- https://issues.redhat.com/browse/PROJQUAY-7603 — Quay 2,000+ layer crash (title only)
- https://goharbor.io/docs/main/administration/user-defined-oci-artifact/ — Harbor artifacts

## Negative

- No registry documents a layer or descriptor count cap, so the practical ceiling is the
  manifest byte limit.
- Registry caps differ by up to 16x: 256 KB (GitLab.com) against 4 MiB elsewhere.
- Quay's fix for the 2,000-layer crash is unreadable, so Quay's ceiling is unknown.
- ECR's open 405 bug concerns referrer manifests with `subject.platform`, not catalog-style
  manifests.
- GHCR, Google Artifact Registry, Harbor, zot and distribution have no doc pages stating
  Referrers status that could be found.

## Leads

- Read the GitLab.com rate-limits page for Pages and registry values:
  https://docs.gitlab.com/user/gitlab_com/rate_limits/
- Read the Quay release notes and the PROJQUAY-7603 comments for the layer-count fix.
- Live test: push a 20,000-layer artifact manifest to zot, GHCR, ECR and Google Artifact
  Registry and record the errors.
- Check whether self-managed GitLab's `payloadsizelimit` default differs from 256 KB.
- Check the `gitlab-pages` source for atomic deployment and `Cache-Control` behaviour.
