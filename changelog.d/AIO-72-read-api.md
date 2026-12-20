---
section: Added
---
- **API:** `kelva-api` serves an HTTP API that reads: list the points, read one, list the fault events, and
  follow both in a stream of Server-Sent Events that a client can go on with after a break. Only a point
  whose quality is ok has a value. A fault rule says fault, clear or not evaluated, and what it says now is
  apart from what it said last. The API has no sign-in: it serves on a loopback address alone and refuses
  requests of foreign web pages. Every refusal is a problem document with a stable code, and the OpenAPI 3.1
  document is in `crates/kelva-api/openapi.json`. `kelva-node` does not start it yet (AIO-72).
