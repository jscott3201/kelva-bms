import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { App } from "./App";

const markup = renderToStaticMarkup(<App />);

test("the header names the product to a reader who cannot see the logo", () => {
  expect(markup).toMatch(/<header><svg[^>]*role="img"[^>]*aria-label="Kelva"/);
});

test("the page has one heading, and the logo is not in it", () => {
  expect(markup.match(/<h1>[^<]*<\/h1>/g)).toEqual([
    "<h1>Site node workspace</h1>",
  ]);
});

test("the logo needs nothing that the workspace's security policy refuses", () => {
  expect(markup).not.toMatch(/<img|<style|style=|data:|url\(/);
});
