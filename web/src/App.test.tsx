import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { App } from "./App";
import { Logo } from "./Logo";
import logoStyle from "./Logo.css?raw";

const markup = renderToStaticMarkup(<App />);
const logo = renderToStaticMarkup(<Logo />);

test("the header names the product to a reader who cannot see the logo", () => {
  expect(/<header[\s>].*<\/header>/s.exec(markup)?.[0]).toContain(logo);
  expect(logo).toMatch(/<svg[^>]*role="img"[^>]*aria-label="Kelva"/);
  expect(logo).not.toContain("aria-hidden");
});

test("the page has one heading, and the logo is not in it", () => {
  expect(markup.match(/<h1[\s>]/g)).toHaveLength(1);
  expect(/<h1[\s>].*<\/h1>/s.exec(markup)?.[0]).not.toContain("<svg");
});

test("the logo needs nothing that the workspace's security policy refuses", () => {
  expect(logo).not.toMatch(/<img|<image|<style|style=|href|data:|url\(/);
  expect(logoStyle).toContain(".kelva-logo");
  expect(logoStyle).not.toMatch(/url\(|@import/);
});

test("the logo keeps its height in a row that is full", () => {
  expect(logoStyle).toMatch(/\.kelva-logo \{[^}]*flex: none;/);
});
