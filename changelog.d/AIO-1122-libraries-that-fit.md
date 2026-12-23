---
section: Changed
---
- Name in the design notes the libraries that v0.4 builds on: `clap` for the `kelva` tool, one outbound HTTP client on `hyper`,
  `seccompiler` for the child that reads imported files, and `bolero` for fuzz targets. Say where a library named in the notes fails
  the licence or advisory check of today, and what takes its place where something does. The service manager seals the data key
  to the TPM, and no TPM library goes into the node (AIO-1122).
