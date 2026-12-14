import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { parseArgumentsText, renderArgumentsTextarea, renderSourceFields } from "../src/bot-fields.ts";

describe("script arguments field (P0 / 01)", () => {
  it("renders script_args as a multiline textarea rather than falling back to input[type=text]", () => {
    const html = renderSourceFields(
      "cli",
      0,
      { script_command: "/usr/local/bin/backup.sh", script_args: ["--target", "/Volumes/backup/"] },
      [],
    );
    assert.ok(html);
    assert.match(html, /<textarea[^>]*data-param="script_args"[^>]*data-format="arguments"/);
    assert.doesNotMatch(html, /<input[^>]*data-param="script_args"/);
    assert.ok(html.includes("\n--target\n/Volumes/backup/</textarea>"));
  });

  it("preserves exact argument array, order, spaces, and empty arguments when untouched", () => {
    assert.deepEqual(
      parseArgumentsText("--target\n/Volumes/backup/", ["--target", "/Volumes/backup/"], "--target\n/Volumes/backup/"),
      ["--target", "/Volumes/backup/"],
    );
    assert.deepEqual(parseArgumentsText("", [""], ""), [""]);
    assert.deepEqual(parseArgumentsText("\n foo ", ["", " foo "], "\n foo "), ["", " foo "]);
  });

  it("splits edited multiline arguments while preserving spaces and intentional empty lines", () => {
    assert.deepEqual(parseArgumentsText("--flag\n  spaced  \n\nlast"), ["--flag", "  spaced  ", "", "last"]);
    assert.deepEqual(parseArgumentsText(""), []);
  });

  it("prepends a leading newline in textarea markup so HTML parsers never strip an empty first argument", () => {
    const markup = renderArgumentsTextarea("args", ["", "--flag"]);
    assert.ok(markup.includes(">\n\n--flag</textarea>"));
  });
});
