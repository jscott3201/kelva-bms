---
section: Changed
---
- One Node release, 22.24.0, is pinned in `.node-version` at the repository root, and CI installs
  it for the web workspace and the guide. Both workspaces' `engines` floor is that release, and
  each workspace's `.npmrc` sets `engine-strict`, so npm refuses to install under an older one. The
  gate names a different running release and carries on (AIO-606).
