---
section: Changed
---
- Settle in the design notes how the node will serve its API from v0.4: HTTP/2 with HTTP/1.1 as the
  fallback, limits that count for each request, one rule for downloads and one for uploads, a health
  check at `/healthz`, a closed list of the routes that are no operation, and the same operations on the
  console socket.
