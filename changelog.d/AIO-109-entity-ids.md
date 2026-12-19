---
section: Added
---
- **CLI:** Add the `kelva` command line tool with one command, `kelva id new <prefix>`, which prints
  a new entity id as JSON and works offline. Ids have one canonical form, a two-letter prefix, `_`
  and a 26-character lower-case ULID, and the register of prefixes is closed (AIO-109).
