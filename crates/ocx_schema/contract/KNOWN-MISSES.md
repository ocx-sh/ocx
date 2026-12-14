# Known misses

What neither the compat gate nor the schema lint models. A change in one of these
areas passes both lanes; a reviewer has to catch it.

- **Index wire.** The index wire is a golden (`index.json`) the tag baselines, but no
  gate reads it. A break of its keys, a changed meaning under an unchanged key, or the
  dispatch object (a raw OCI image index, not modelled) goes unguarded.
- **OCI manifests and annotations.** Manifest shape and annotation keys are
  published wire formats with no golden.
- **State files under `OCX_HOME`.** Not an interface and not classed in
  `contract.toml`; a change there is not gated.
- **Environment meaning.** The gate sees an `OCX_*` variable's name, not what its
  value means. A changed meaning at the same name is invisible.
- **Behaviour at an unchanged spelling.** A command, flag or field that keeps its
  spelling but changes what it does is not detected.
- **Persisted TOML documents in the Rust gate.** The Rust contract lint reads six
  documents (`reports`, `errors`, `cli`, `vendor-manifest`, `metadata`, `patch`).
  `config`, `config-v2`, `patch-v2`, `project`, `project-lock` and `execution-record`
  are classed in `contract.toml`, but the Rust gate does not lint them.
