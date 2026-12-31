# Files that are never edited

Each file here is a form that an OCX writes or reads across versions. A machine with OCX 0.7.0
installed meets the files of every later version, and cannot be changed after the fact.

So a file here is never edited. When a test fails on one, change the code, not the file.
A new form gets a new file, together with a reader in `../frozen.rs` and its checksum in
`test/lint/frozen_checksums/`.
