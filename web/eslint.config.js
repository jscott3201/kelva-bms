// The web workspace's lint rules: ESLint's and typescript-eslint's recommended sets, the React
// hooks rules, and jsx-a11y's strict set, because every v1 screen meets WCAG 2.2 AA. `npm run lint`
// runs this with no warning allowed, then checks the formatting with Prettier.
//
// typescript-eslint parses with TypeScript 6.0's API. Its support for TypeScript 7 is an
// experimental native backend, which this lint does not turn on. So `typescript` in package.json
// is the 6.0 compatibility package, and `tsc` (the type check) is TypeScript 7, installed as
// `@typescript/native`.
//
// The `overrides` entry for eslint-plugin-jsx-a11y in package.json lets it install beside ESLint
// 10: version 6.10.2 declares ESLint 9 at most, but its rules use only `context.report`,
// `context.options` and `context.settings`, which ESLint 10 keeps. Remove the entry once a
// jsx-a11y release declares ESLint 10.
import js from "@eslint/js";
import { defineConfig, globalIgnores } from "eslint/config";
import jsxA11y from "eslint-plugin-jsx-a11y";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";

export default defineConfig([
  globalIgnores(["dist/"]),
  {
    files: ["**/*.{js,jsx,mjs,cjs,ts,tsx,mts,cts}"],
    extends: [
      js.configs.recommended,
      tseslint.configs.recommended,
      reactHooks.configs.flat.recommended,
      jsxA11y.flatConfigs.strict,
    ],
  },
]);
