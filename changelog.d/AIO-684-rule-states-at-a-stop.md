---
section: Added
---
- An orderly stop stores the last state of each fault rule, for the next start only. No rule goes on from it yet: each
  one still starts fresh after every start. When another version of the engine stored the states, the first start after
  it has one entry in the journal that says so (AIO-684).
