import { expect, open, test } from "nsh/test";

type App = Awaited<ReturnType<typeof open>>;

async function lineSettles(app: App, index: number, initial: string): Promise<string> {
  let text = initial;
  for (let tries = 0; tries < 250 && text === initial; tries++) {
    await new Promise((done) => setTimeout(done, 200));
    text = app.texts()[index] ?? initial;
  }
  return text;
}

test("the languages answer, and the model files settle", async () => {
  const app = await open("../App.tsx", { width: 480, height: 800 });
  const languages = await lineSettles(app, 0, "Checking languages");
  expect(languages).not.toBe("Checking languages");
  const models = await lineSettles(app, 1, "Loading models");
  expect(["Models loaded", "Models not needed"]).toContain(models);
}, 180000);

test("Recognize settles the result line", async () => {
  const app = await open("../App.tsx", { width: 480, height: 800 });
  const models = await lineSettles(app, 1, "Loading models");
  expect(["Models loaded", "Models not needed"]).toContain(models);
  await app.press("id:recognize");
  const result = await lineSettles(app, 2, "Recognizing");
  expect(result).not.toBe("Recognizing");
  expect(result).not.toContain("ERR_OCR_");
  expect(result).not.toBe("unknown error");
}, 180000);
