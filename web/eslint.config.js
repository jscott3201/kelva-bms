// The web workspace's lint rules: ESLint's and typescript-eslint's recommended sets, the React
// hooks rules, and jsx-a11y's strict set, because every v1 screen meets WCAG 2.2 AA. `npm run lint`
// runs this with no warning allowed, then checks the formatting with Prettier.
//
// typescript-eslint reads TypeScript's 6.0 API: TypeScript 7 has none it can use yet. So
// `typescript` in package.json is the 6.0 compatibility package, and `tsc` (the type check) is
// TypeScript 7, installed as `@typescript/native`.
import js from "@eslint/js";
import { defineConfig, globalIgnores } from "eslint/config";
import jsxA11y from "eslint-plugin-jsx-a11y";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";

export default defineConfig([
  globalIgnores(["dist/"]),
  {
    files: ["**/*.{js,ts,tsx}"],
    extends: [
      js.configs.recommended,
      tseslint.configs.recommended,
      reactHooks.configs.flat.recommended,
      jsxA11y.flatConfigs.strict,
    ],
  },
]);
