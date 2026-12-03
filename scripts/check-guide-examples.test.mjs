// Tests for scripts/check-guide-examples.mjs on documents built in memory, and on the tree.
// Run: node --test scripts/check-guide-examples.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { check, consumerLines, EXAMPLES, fromFirstUse, quotes, rewrite } from "./check-guide-examples.mjs";

const FILE = "//! A crate doc.\n\nuse a::b;\nuse c::d;\n\nfn main() {\n    // a comment\n    b(d);\n}\n";
const read = (files) => (p) => files[p] ?? null;
const marker = (p) => `<!-- quoted from ${p}, from its first use line -->`;
const doc = (body) => `# Guide\n\n${marker("ex.rs")}\n\`\`\`rust\n${body}\`\`\`\n\nAfter.\n`;

test("an_equal_quote_passes_and_a_drifted_one_is_named", () => {
  const files = { "ex.rs": FILE };
  assert.deepEqual(check("g.md", doc(fromFirstUse(FILE)), read(files), ["ex.rs"]), []);
  const drifted = doc(fromFirstUse(FILE).replace("b(d)", "b(d, 1)"));
  const found = check("g.md", drifted, read(files), ["ex.rs"]);
  assert.equal(found.length, 1);
  assert.match(found[0], /^g\.md:3 -> the fence differs from ex\.rs/);
});

test("a_missing_quote_a_missing_file_and_an_unclosed_fence_are_findings", () => {
  assert.deepEqual(check("g.md", "# Guide\n", read({ "ex.rs": FILE }), ["ex.rs"]), ["g.md -> does not quote ex.rs"]);
  assert.match(check("g.md", doc("x\n"), read({}))[0], /quotes ex\.rs, which does not exist/);
  const open = `${marker("ex.rs")}\n\`\`\`rust\nuse a::b;\n`;
  assert.match(check("g.md", open, read({ "ex.rs": FILE }))[0], /has no closed rust fence/);
});

test("the_consumer_count_skips_the_use_block_blanks_and_comments", () => {
  assert.equal(consumerLines(FILE), 3);
  const long = `use a::b;\nfn main() {\n${"    b();\n".repeat(58)}}\n`;
  assert.equal(consumerLines(long), 60);
  assert.match(check("g.md", doc(fromFirstUse(long)), read({ "ex.rs": long }), ["ex.rs"])[0], /60 lines of consumer code, not under 60/);
});

test("write_replaces_every_quoted_fence_and_nothing_else", () => {
  const before = doc("stale\n") + doc("older\n");
  const after = rewrite(before, read({ "ex.rs": FILE }));
  assert.equal(after, doc(fromFirstUse(FILE)) + doc(fromFirstUse(FILE)));
  assert.equal(quotes(after).length, 2);
});

test("the_guide_quotes_every_example_as_it_is", () => {
  const guide = readFileSync("docs/consumer-guide.md", "utf8");
  const files = (p) => {
    try {
      return readFileSync(p, "utf8");
    } catch {
      return null;
    }
  };
  assert.deepEqual(check("docs/consumer-guide.md", guide, files, EXAMPLES), []);
  assert.equal(quotes(guide).length, EXAMPLES.length);
});
