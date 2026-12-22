---
section: Security
---
- Settle in the design notes which content security policy the user guide gets when the node serves it: one of
  its own under `/help/`, so that its search works, while the workspace keeps its stricter one. No page of the
  guide may show site data, and no script of it calls the API (AIO-362).
