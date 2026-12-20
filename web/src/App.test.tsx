import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { App } from "./App";

test("the shell renders the product name as the page heading", () => {
  expect(renderToStaticMarkup(<App />)).toContain("<h1>Kelva</h1>");
});
