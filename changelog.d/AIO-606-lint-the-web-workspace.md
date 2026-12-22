---
section: Added
---
- The gate's web part lints the web workspace and checks its formatting: `npm run lint` in `web/`
  runs ESLint with the TypeScript, React hooks and strict jsx-a11y rule sets, with no warning
  allowed, then `prettier --check`. `npm run format` rewrites the files (AIO-606).
