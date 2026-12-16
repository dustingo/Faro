import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { parseArgumentsText, parseEnvText, renderArgumentsTextarea, renderSourceFields } from "../src/bot-fields.ts";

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

  it("keeps shell -c multiline scripts as a two-element argv when edited", () => {
    assert.deepEqual(
      parseArgumentsText("-c\nset -eu\necho hi\ncargo sweep --all", ["-c", "set -eu\necho hi"], "-c\nset -eu\necho hi", "/bin/sh"),
      ["-c", "set -eu\necho hi\ncargo sweep --all"],
    );
    assert.deepEqual(
      parseArgumentsText("-c\necho a\necho b", undefined, undefined, "/bin/bash"),
      ["-c", "echo a\necho b"],
    );
    assert.deepEqual(
      parseArgumentsText("-c\nfoo\nbar", undefined, undefined, "/usr/bin/mytool"),
      ["-c", "foo", "bar"],
    );
  });
});

describe("environment variable parser", () => {
  it("splits single-line shell proxy commands and export statements cleanly", () => {
    assert.deepEqual(
      { ...parseEnvText("HTTPS_PROXY=http://127.0.0.1:10808 HTTP_PROXY=http://127.0.0.1:10808 NO_PROXY=localhost,127.0.0.1,::1", true) },
      {
        HTTPS_PROXY: "http://127.0.0.1:10808",
        HTTP_PROXY: "http://127.0.0.1:10808",
        NO_PROXY: "localhost,127.0.0.1,::1",
      },
    );
    assert.deepEqual(
      { ...parseEnvText("export https_proxy=http://127.0.0.1:7890; export http_proxy=http://127.0.0.1:7890", true) },
      {
        https_proxy: "http://127.0.0.1:7890",
        http_proxy: "http://127.0.0.1:7890",
      },
    );
  });

  it("preserves spaces inside values, URL query params, and quoted assignments", () => {
    assert.deepEqual(
      { ...parseEnvText('GREETING=hello world\nAPI_URL=https://example.com?a=1&b=2\nQUOTED="x=1 y=2"', true) },
      {
        GREETING: "hello world",
        API_URL: "https://example.com?a=1&b=2",
        QUOTED: "x=1 y=2",
      },
    );
  });

  it("does not split GIT_SSH_COMMAND values containing -o Key=Value options", () => {
    const cmd = "ssh -o Hostname=ssh.github.com -o Port=443 -o StrictHostKeyChecking=accept-new -o ConnectTimeout=10";
    assert.deepEqual(
      { ...parseEnvText(`GIT_SSH_COMMAND=${cmd}`, true) },
      { GIT_SSH_COMMAND: cmd },
    );
  });
});
