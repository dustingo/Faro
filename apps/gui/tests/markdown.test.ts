import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { renderMarkdown, stripMarkdownExcerpt } from "../src/markdown.ts";

describe("renderMarkdown", () => {
  it("returns empty string for empty or whitespace input", () => {
    assert.equal(renderMarkdown(""), "");
    assert.equal(renderMarkdown("   \n\n\t "), "");
  });

  it("renders headings and paragraphs with line breaks", () => {
    const html = renderMarkdown("# 一级标题\n## 二级标题 ##\n\n第一行\n第二行\n\n下一段");
    assert.equal(
      html,
      "<h1>一级标题</h1><h2>二级标题</h2><p>第一行<br />第二行</p><p>下一段</p>"
    );
  });

  it("renders inline styles without mangling snake_case or inline code", () => {
    const html = renderMarkdown(
      "bot `vuln_daily_radar` 与 vuln_daily_radar，**加粗**、*斜体*、***粗斜***、~~删除~~、`__keep__` 与 `**not_bold**`。"
    );
    assert.equal(
      html,
      "<p>bot <code>vuln_daily_radar</code> 与 vuln_daily_radar，<strong>加粗</strong>、<em>斜体</em>、<strong><em>粗斜</em></strong>、<del>删除</del>、<code>__keep__</code> 与 <code>**not_bold**</code>。</p>"
    );
  });

  it("renders fenced code blocks and escapes HTML inside", () => {
    const html = renderMarkdown("```ts\nconst x = '<script>alert(1)</script>';\n// **not bold**\n```\n\n~~~sh\necho hi\n~~~");
    assert.equal(
      html,
      '<pre><code class="lang-ts">const x = &#39;&lt;script&gt;alert(1)&lt;/script&gt;&#39;;\n// **not bold**</code></pre>' +
        '<pre><code class="lang-sh">echo hi</code></pre>'
    );
  });

  it("renders unordered, ordered, nested, and task lists", () => {
    const html = renderMarkdown(
      "- 第一项\n  - 子项 A\n  - 子项 B\n- [x] 已完成\n- [ ] 待处理\n\n3. 第三条\n4. 第四条"
    );
    assert.equal(
      html,
      '<ul><li>第一项<ul><li>子项 A</li><li>子项 B</li></ul></li>' +
        '<li><input class="md-task-box" type="checkbox" disabled checked />已完成</li>' +
        '<li><input class="md-task-box" type="checkbox" disabled />待处理</li></ul>' +
        '<ol start="3"><li>第三条</li><li>第四条</li></ol>'
    );
  });

  it("renders blockquotes recursively", () => {
    const html = renderMarkdown("> **注意**\n> - 条目一\n> - 条目二");
    assert.equal(
      html,
      "<blockquote><p><strong>注意</strong></p><ul><li>条目一</li><li>条目二</li></ul></blockquote>"
    );
  });

  it("renders GFM tables with alignment and escaped pipes", () => {
    const html = renderMarkdown(
      "| 名称 | 状态 | 耗时 |\n| :--- | :---: | ---: |\n| `a\\|b` | **OK** | 12ms |"
    );
    assert.equal(
      html,
      '<div class="md-table-wrap"><table>' +
        '<thead><tr><th style="text-align:left">名称</th><th style="text-align:center">状态</th><th style="text-align:right">耗时</th></tr></thead>' +
        '<tbody><tr><td style="text-align:left"><code>a|b</code></td><td style="text-align:center"><strong>OK</strong></td><td style="text-align:right">12ms</td></tr></tbody>' +
        "</table></div>"
    );
  });

  it("renders safe links and autolinks while neutralizing XSS payloads", () => {
    const html = renderMarkdown(
      '<script>alert(1)</script> [维基](https://en.wikipedia.org/wiki/Foo_(bar)) [邮件](mailto:a@b.com) ' +
        '[坏1](javascript:alert(1)) [坏2](data:text/html;base64,PHNjcmlwdD4=) 见 https://example.com/a?x=1&y=2。'
    );
    assert.ok(!html.includes("<script>"));
    assert.ok(!html.includes("javascript:"));
    assert.ok(!html.includes("data:text/html"));
    assert.ok(html.includes('&lt;script&gt;alert(1)&lt;/script&gt;'));
    assert.ok(
      html.includes(
        '<a class="ext-link" href="https://en.wikipedia.org/wiki/Foo_(bar)" target="_blank" rel="noreferrer noopener">维基</a>'
      )
    );
    assert.ok(
      html.includes(
        '<a class="ext-link" href="mailto:a@b.com" target="_blank" rel="noreferrer noopener">邮件</a>'
      )
    );
    assert.ok(
      html.includes(
        '<a class="ext-link" href="https://example.com/a?x=1&amp;y=2" target="_blank" rel="noreferrer noopener">https://example.com/a?x=1&amp;y=2</a>。'
      )
    );
  });

  it("renders horizontal rules", () => {
    assert.equal(renderMarkdown("上文\n\n---\n\n下文"), "<p>上文</p><hr /><p>下文</p>");
  });

  it("renders declarative visual metrics, charts, and flow fences safely", () => {
    const metricsMd = "```metrics\n可用率: 99.95% | +0.02% | ok\nP95 延迟: 184 ms | +42 ms | warn\n```\n\n```chart\nCPU: 72%\n内存: 48%\n```\n\n```flow\n哨兵采集 -> AI 研判 : 发现变化\nAI 研判 -> 自动归档\n```";
    const html = renderMarkdown(metricsMd);
    assert.ok(html.includes('class="md-metrics-grid"'));
    assert.ok(html.includes('class="md-metric-card is-ok"'));
    assert.ok(html.includes("99.95%"));
    assert.ok(html.includes('class="md-bar-chart"'));
    assert.ok(html.includes('style="width:72%"'));
    assert.ok(html.includes('class="md-flow"'));
    assert.ok(html.includes("发现变化"));

    // XSS & malformed fallback
    const unsafe = renderMarkdown("```metrics\n<img src=x onerror=alert(1)>: 100 | <b>bad</b> | ok\n```\n\n```chart\nnot a number\n```");
    assert.ok(!unsafe.includes("<img"));
    assert.ok(!unsafe.includes("<b>bad</b>"));
    assert.ok(unsafe.includes("&lt;img"));
    assert.ok(unsafe.includes('<pre><code class="lang-chart">not a number</code></pre>'));
  });
});

describe("stripMarkdownExcerpt", () => {
  it("strips headings, inline markdown, links, and fenced delimiters to a clean first line", () => {
    assert.equal(stripMarkdownExcerpt("## 研发动态\n- 第二行"), "研发动态");
    assert.equal(stripMarkdownExcerpt("> **高危告警** 查看 [详情](https://example.com) `err`"), "高危告警 查看 详情 err");
    assert.equal(stripMarkdownExcerpt("```sh\n# ignored heading\nactual line\n```"), "ignored heading");
    assert.equal(stripMarkdownExcerpt("---\n\n- [x] 已完成备份"), "已完成备份");
    assert.equal(stripMarkdownExcerpt("   "), "");
  });
});
