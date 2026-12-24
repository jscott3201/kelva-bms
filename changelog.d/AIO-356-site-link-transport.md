---
section: Changed
---
- Settle the transport of the site link after its trial: quinn with Kelva's own relay, and the same QUIC packets over one
  WebSocket where UDP is blocked. Sessions stay open when the network path changes, and nodes come back
  sooner after a relay was away (AIO-356).
