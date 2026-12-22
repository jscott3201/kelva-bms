import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The build output in `dist/` is what the node binary will serve.
export default defineConfig({
  plugins: [react()],
  // A test sees an empty style sheet unless it is named here.
  test: { environment: "node", css: { include: [/Logo\.css/] } },
});
