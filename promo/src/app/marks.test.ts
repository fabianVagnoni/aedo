import { expect, test } from "bun:test";
import { restOf, sentenceIn } from "./marks";

const marked = (text: string, answer: string) => {
  const { from, to } = sentenceIn(text, answer)!;
  return text.slice(from, to);
};

test("the answer is marked, not whatever follows the last full stop", () => {
  expect(
    marked("Hola. La cena es a las 21.00.", "La cena es a las 21.00."),
  ).toBe("La cena es a las 21.00.");
  expect(
    marked("La cena es a las nueve. Un beso.", "La cena es a las nueve."),
  ).toBe("La cena es a las nueve.");
});

test("said twice, the last one is the answer", () => {
  expect(sentenceIn("A las nueve. Sí. A las nueve.", "A las nueve.")).toEqual({
    from: 17,
    to: 29,
  });
});

test("nothing is marked when the answer isn't there", () => {
  expect(sentenceIn("Hola.", "Adiós.")).toBeNull();
  expect(sentenceIn("Hola.", "")).toBeNull();
});

test("the rest is what comes before and after, never the answer", () => {
  const text = { x: 10, y: 0, width: 300, height: 100 };
  const lines = [
    { x: 150, y: 60, width: 160, top: 40 },
    { x: 10, y: 80, width: 50, top: 60 },
  ];
  expect(restOf(text, lines)).toEqual([
    { x: 10, y: 0, width: 300, height: 40 },
    { x: 10, y: 40, width: 139, height: 20 },
    { x: 61, y: 60, width: 249, height: 20 },
    { x: 10, y: 80, width: 300, height: 20 },
  ]);
});

test("an answer that ends the message has nothing below it", () => {
  const text = { x: 10, y: 0, width: 300, height: 80 };
  const boxes = restOf(text, [{ x: 10, y: 80, width: 300, top: 60 }]);
  expect(boxes).toEqual([{ x: 10, y: 0, width: 300, height: 60 }]);
});
