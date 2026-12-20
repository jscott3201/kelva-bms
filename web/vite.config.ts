import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The build output in `dist/` is what the node binary will serve.
export default defineConfig({
  plugins: [react()],
  test: { environment: "node" },
});
