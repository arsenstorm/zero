import { expect, test } from "bun:test";
import { MATH, withMath } from "./math";

const inline = (tex: string) => `\`${MATH}${tex}\``;
const display = (tex: string) => `\n\`\`\`math\n${tex}\n\`\`\`\n`;

test("the reply in the screenshot: \\( \\) and \\[ \\] before markdown eats their backslashes", () => {
  expect(withMath("for \\(k\\ge1\\) and \\(q=p^r\\):")).toBe(
    `for ${inline("k\\ge1")} and ${inline("q=p^r")}:`
  );
  expect(withMath("so\n\\[ a=q+1-\\#E(\\mathbb F_q). \\]\nthen")).toBe(
    `so\n${display("a=q+1-\\#E(\\mathbb F_q).")}\nthen`
  );
});

test("dollars: $…$ inline and $$…$$ shown apart; a price is a price", () => {
  expect(withMath("where $x_1 * y_2$ holds")).toBe(
    `where ${inline("x_1 * y_2")} holds`
  );
  expect(withMath("$$\n\\sum_i a_i\n$$")).toBe(display("\\sum_i a_i"));
  expect(withMath("inline $$e^x$$ too")).toBe(`inline ${inline("e^x")} too`);
  // Prices: a digit before the $, a space after it, or a digit after the closing one.
  expect(withMath("It costs $5 and $10.")).toBe("It costs $5 and $10.");
  expect(withMath("from $ 5 to $ 9")).toBe("from $ 5 to $ 9");
  expect(withMath("pay 3$ or 4$")).toBe("pay 3$ or 4$");
  expect(withMath("a \\$ sign and $y$")).toBe(`a \\$ sign and ${inline("y")}`);
});

test("never inside code", () => {
  const fenced = "```sh\necho $HOME $PATH \\(x\\)\n```";
  expect(withMath(fenced)).toBe(fenced);
  expect(withMath("run `echo $a $b` then $c$")).toBe(
    `run \`echo $a $b\` then ${inline("c")}`
  );
  const tilde = "~~~\n$a$\n~~~";
  expect(withMath(tilde)).toBe(tilde);
});

test("a backtick in the TeX takes a longer fence", () => {
  expect(withMath("\\(a`b\\)")).toBe(`\`\` ${MATH}a\`b \`\``);
});

test("text with no math is left as it is", () => {
  const plain = "Plain words, a (parenthesis) and [brackets].";
  expect(withMath(plain)).toBe(plain);
});
