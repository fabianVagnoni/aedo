import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { WIDE_A } from "../films/a/layout";
import { ChatWindow } from "./ChatWindow";

const drawn = (lengthSecs: number) =>
  renderToStaticMarkup(
    <ChatWindow
      at={WIDE_A.chat}
      width={1920}
      lengthSecs={lengthSecs}
      sent="A las nueve, perfecto."
    />,
  );

test("the message is as long as the one that was recorded", () => {
  expect(drawn(124)).toContain(">2:04<");
  expect(drawn(97)).toContain(">1:37<");
});

test("your two messages are the same size", () => {
  const sizeOf = (text: string) =>
    drawn(124)
      .split(text)[0]
      .match(/font-size:(\d+)px/g)
      ?.at(-1);
  expect(sizeOf("A las nueve, perfecto.")).toBe(
    sizeOf("¿A qué hora era la cena?"),
  );
});
